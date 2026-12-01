use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, Method, StatusCode, Uri},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use youtube_captions_dl::{Cache, Client, Runtime};

pub(super) const PAGE: &str = concat!(
    r#"<html><head><meta property="og:title" content="Caption &amp; talk"></head>"#,
    r#"<script>{"INNERTUBE_API_KEY": "test-Key_1"}</script></html>"#
);

#[derive(Debug, Clone)]
pub(super) struct Request {
    pub(super) method: Method,
    pub(super) uri: String,
    pub(super) headers: HeaderMap,
    pub(super) body: String,
}

impl Request {
    pub(super) fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .map(|value| value.to_str().unwrap())
            .unwrap_or_default()
    }
}

/// A site whose `reply` receives the request and the server's origin.
pub(super) struct Fixture {
    _dir: tempfile::TempDir,
    pub(super) runtime: Runtime,
    requests: Arc<Mutex<Vec<Request>>>,
    server: tokio::task::JoinHandle<()>,
}

impl Fixture {
    pub(super) async fn new(
        reply: impl Fn(&Request, &str) -> (u16, String) + Send + Sync + 'static,
    ) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let reply = Arc::new(reply);
        let handler = {
            let (origin, requests) = (origin.clone(), requests.clone());
            move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
                let request = Request {
                    method,
                    uri: uri.to_string(),
                    headers,
                    body: String::from_utf8(body.to_vec()).unwrap(),
                };
                let (status, body) = reply(&request, &origin);
                requests.lock().unwrap().push(request);
                async move {
                    if status == 0 {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                    (StatusCode::from_u16(status).unwrap(), body)
                }
            }
        };
        let server = tokio::spawn(async move {
            axum::serve(listener, Router::new().fallback(handler))
                .await
                .unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let mut client = Client::new().unwrap();
        client.http = client_without_proxy();
        client.origin = origin.parse().unwrap();
        Self {
            runtime: Runtime {
                cache: Cache {
                    directory: dir.path().join("cache"),
                },
                client,
            },
            _dir: dir,
            requests,
            server,
        }
    }

    /// Serves one manual track whose transcript is `transcript`.
    pub(super) async fn transcript(transcript: &str) -> Self {
        let transcript = transcript.to_owned();
        Self::new(move |request, origin| (200, route(request, origin, &transcript))).await
    }

    pub(super) fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    pub(super) fn cache_file(&self) -> PathBuf {
        self.runtime.cache.directory.join("tG1CSRaJhKQ.v9.json")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// Keeps the default headers while ignoring the machine's proxy settings.
fn client_without_proxy() -> reqwest::Client {
    Client::builder().no_proxy().build().unwrap()
}

pub(super) fn route(request: &Request, origin: &str, transcript: &str) -> String {
    if request.uri.starts_with("/watch?") {
        PAGE.into()
    } else if request.uri.starts_with("/youtubei/") {
        player(&format!("{origin}/captions?lang=en&fmt=srv3&a=1"))
    } else {
        transcript.into()
    }
}

pub(super) fn player(url: &str) -> String {
    serde_json::json!({"captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [
        {"baseUrl": "https://unused.test/asr", "languageCode": "fr", "kind": "asr"},
        {"baseUrl": url, "languageCode": "en"},
    ]}}})
    .to_string()
}

/// Stops and reaps the CLI if a test fails before it exits.
pub(super) struct CliGuard(pub(super) Option<std::process::Child>);

impl CliGuard {
    pub(super) fn wait(mut self) -> std::process::Output {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while self.0.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(
                std::time::Instant::now() < deadline,
                "the CLI did not exit after the signal"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        self.0.take().unwrap().wait_with_output().unwrap()
    }
}

impl Drop for CliGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
