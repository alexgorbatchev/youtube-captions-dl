mod cache;
mod cli;
mod transcript;
mod watch;

pub use cache::{Cache, cache_directory};
pub use cli::{Runtime, command, entry, help_options};
pub use transcript::{CaptionTrack, format_cues, parse_transcript, parse_video_id, select_track};
pub use watch::{api_key, consent_cookie, video_title};

use anyhow::{Context, Result, bail};
use reqwest::header::{ACCEPT_LANGUAGE, COOKIE, HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use url::Url;

const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("operation cancelled")]
    Cancelled,
    #[error("caption retrieval exceeded its deadline")]
    Timeout,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Captions {
    pub video_id: String,
    pub title: String,
    pub language: String,
    pub generated: bool,
    pub cues: Vec<String>,
}

pub struct Client {
    pub http: reqwest::Client,
    /// Site serving the watch page and the player endpoint.
    pub origin: Url,
    pub deadline: Duration,
}

impl Client {
    pub fn new() -> Result<Self> {
        Ok(Self {
            http: Self::builder().build()?,
            origin: Url::parse("https://www.youtube.com")?,
            deadline: Duration::from_secs(30),
        })
    }

    /// Configures the requests YouTube expects from this client.
    pub fn builder() -> reqwest::ClientBuilder {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .default_headers(HeaderMap::from_iter([(
                ACCEPT_LANGUAGE,
                HeaderValue::from_static("en-US,en;q=0.9"),
            )]))
            .timeout(Duration::from_secs(30))
    }

    /// Retrieves captions, stopping at cancellation or after `deadline`.
    pub async fn fetch(&self, video_id: &str, cancel: &CancellationToken) -> Result<Captions> {
        let video_id = parse_video_id(video_id)?;
        tokio::select! {
            biased;
            () = cancel.cancelled() => Err(FetchError::Cancelled.into()),
            () = tokio::time::sleep(self.deadline) => Err(FetchError::Timeout.into()),
            result = self.fetch_inner(&video_id) => result,
        }
    }

    async fn fetch_inner(&self, video_id: &str) -> Result<Captions> {
        let (page, cookies) = self
            .watch_page(video_id)
            .await
            .with_context(|| format!("fetching watch page for {video_id}"))?;
        let title =
            video_title(&page).with_context(|| format!("extracting video title for {video_id}"))?;
        let key = api_key(&page)
            .with_context(|| format!("extracting Innertube API key for {video_id}"))?;
        let player = self
            .player(video_id, key, &cookies)
            .await
            .with_context(|| format!("fetching caption tracks for {video_id}"))?;
        let track = select_track(&player)
            .with_context(|| format!("selecting caption track for {video_id}"))?;
        let body = self
            .read(self.http.get(track.url).headers(cookies))
            .await
            .with_context(|| format!("fetching transcript for {video_id}"))?;
        let cues = parse_transcript(&body)
            .with_context(|| format!("parsing transcript for {video_id}"))?;
        Ok(Captions {
            video_id: video_id.into(),
            title,
            language: track.language,
            generated: track.generated,
            cues,
        })
    }

    /// Returns the watch page and the cookies its other requests need.
    async fn watch_page(&self, video_id: &str) -> Result<(String, HeaderMap)> {
        let mut url = self.origin.join("/watch")?;
        url.query_pairs_mut().append_pair("v", video_id);
        let page = self.read(self.http.get(url.clone())).await?;
        let Some(cookie) = consent_cookie(&page)? else {
            return Ok((page, HeaderMap::new()));
        };
        let cookies = HeaderMap::from_iter([(COOKIE, HeaderValue::from_str(&cookie)?)]);
        let page = self
            .read(self.http.get(url).headers(cookies.clone()))
            .await?;
        Ok((page, cookies))
    }

    async fn player(
        &self,
        video_id: &str,
        key: &str,
        cookies: &HeaderMap,
    ) -> Result<serde_json::Value> {
        let mut url = self.origin.join("/youtubei/v1/player")?;
        url.query_pairs_mut().append_pair("key", key);
        let payload = serde_json::json!({
            "context": {"client": {"clientName": "ANDROID", "clientVersion": "20.10.38"}},
            "videoId": video_id,
        });
        let body = self
            .read(self.http.post(url).headers(cookies.clone()).json(&payload))
            .await?;
        serde_json::from_str(&body).context("decoding player response")
    }

    async fn read(&self, request: reqwest::RequestBuilder) -> Result<String> {
        let response = request.send().await.context("performing HTTP request")?;
        if response.status() != reqwest::StatusCode::OK {
            bail!(
                "unexpected HTTP status {} from {}",
                response.status().as_u16(),
                response.url().host_str().unwrap_or_default()
            );
        }
        let body = response
            .bytes()
            .await
            .context("reading HTTP response body")?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}
