use crate::transcript::decode_references;
use anyhow::{Context, Result};
use regex::Regex;
use std::sync::LazyLock;

pub fn video_title(page: &str) -> Result<String> {
    static TITLES: LazyLock<[Regex; 2]> = LazyLock::new(|| {
        [
            r#"(?i)<meta[^>]+property=["']og:title["'][^>]+content=(?:"([^"]+)"|'([^']+)')"#,
            "(?is)<title>(.*?)</title>",
        ]
        .map(|pattern| Regex::new(pattern).unwrap())
    });
    TITLES
        .iter()
        .filter_map(|pattern| pattern.captures(page))
        .filter_map(|found| found.get(1).or_else(|| found.get(2)))
        .map(|title| {
            let title = decode_references(title.as_str());
            let title = title.trim_end();
            let title = title.strip_suffix(" - YouTube").unwrap_or(title);
            title.trim().to_owned()
        })
        .find(|title| !title.is_empty())
        .context("video title was not present in the watch page")
}

pub fn api_key(page: &str) -> Result<&str> {
    static KEY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""INNERTUBE_API_KEY":\s*"([A-Za-z0-9_-]+)""#).unwrap());
    KEY.captures(page)
        .and_then(|found| found.get(1))
        .map(|key| key.as_str())
        .context("INNERTUBE_API_KEY was not present in the watch page")
}

/// Returns the cookie that accepts a consent page, or nothing for a watch page.
pub fn consent_cookie(page: &str) -> Result<Option<String>> {
    static TOKEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"name="v" value="(.*?)""#).unwrap());
    if !page.contains("https://consent.youtube.com/s") {
        return Ok(None);
    }
    let token = TOKEN
        .captures(page)
        .and_then(|found| found.get(1))
        .context("could not find consent token in response")?;
    Ok(Some(format!("CONSENT=YES+{}", token.as_str())))
}
