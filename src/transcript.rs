use anyhow::{Context, Result, bail};
use regex::Regex;
use std::sync::LazyLock;
use url::Url;

fn valid_id(value: &str) -> bool {
    value.len() == 11
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub fn parse_video_id(input: &str) -> Result<String> {
    let input = input.trim();
    if valid_id(input) {
        return Ok(input.into());
    }
    let url = if input.starts_with("//") {
        Url::parse(&format!("https:{input}"))
    } else {
        Url::parse(input)
    }
    .context("expected a YouTube URL or 11-character video ID")?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("expected an HTTP or HTTPS YouTube URL");
    }
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let parts: Vec<_> = url.path().trim_matches('/').split('/').collect();
    let id = match host {
        "youtu.be" => parts.first().copied().map(str::to_owned),
        "youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            if url.path() == "/watch" {
                url.query_pairs()
                    .find(|(key, _)| key == "v")
                    .map(|(_, value)| value.into_owned())
            } else if parts
                .first()
                .is_some_and(|part| matches!(*part, "shorts" | "live" | "embed"))
            {
                parts.get(1).copied().map(str::to_owned)
            } else {
                None
            }
        }
        _ => None,
    };
    id.filter(|id| valid_id(id))
        .context("could not extract a valid YouTube video ID")
}

pub struct CaptionTrack {
    pub url: Url,
    pub language: String,
    pub generated: bool,
    pub headers: reqwest::header::HeaderMap,
}

const ORIGINAL: &str = "-orig";

fn is_translation(formats: &serde_json::Value) -> bool {
    formats
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|format| format.get("url").and_then(serde_json::Value::as_str))
        .filter_map(|url| Url::parse(url).ok())
        .any(|url| url.query_pairs().any(|(key, _)| key == "tlang"))
}

pub fn select_track(metadata: &serde_json::Value) -> Result<CaptionTrack> {
    for (field, generated) in [("subtitles", false), ("automatic_captions", true)] {
        if let Some(languages) = metadata.get(field).and_then(serde_json::Value::as_object) {
            let mut languages: Vec<_> = languages.iter().collect();
            if generated {
                // yt-dlp lists machine translations of the spoken language beside
                // it, and marks the untranslated track with an "-orig" suffix.
                languages.sort_by_key(|(language, formats)| {
                    (!language.ends_with(ORIGINAL), is_translation(formats))
                });
            }
            for (language, formats) in languages {
                for format in formats.as_array().into_iter().flatten() {
                    if format.get("ext").and_then(serde_json::Value::as_str) != Some("srv1") {
                        continue;
                    }
                    if let Some(url) = format
                        .get("url")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|value| Url::parse(value).ok())
                        && matches!(url.scheme(), "http" | "https")
                    {
                        return Ok(CaptionTrack {
                            url,
                            language: if generated {
                                language.strip_suffix(ORIGINAL).unwrap_or(language).into()
                            } else {
                                language.into()
                            },
                            generated,
                            headers: format
                                .get("http_headers")
                                .or_else(|| metadata.get("http_headers"))
                                .map(|headers| -> Result<_> {
                                    let fields: std::collections::HashMap<String, String> =
                                        serde_json::from_value(headers.clone())?;
                                    Ok(reqwest::header::HeaderMap::try_from(&fields)?)
                                })
                                .transpose()
                                .context("decoding caption request headers")?
                                .unwrap_or_default(),
                        });
                    }
                }
            }
        }
    }
    bail!("no usable XML caption track is available")
}

/// Decodes character references without interpreting markup.
fn decode_references(text: &str) -> String {
    scraper::Html::parse_fragment(&text.replace('<', "&lt;"))
        .root_element()
        .text()
        .collect()
}

/// Caption text is escaped once more inside its XML, and literal markup in it once
/// again. Only complete tags are removed: an HTML parser would also drop the text
/// after a stray `<`, such as `x <y`.
fn clean_cue(text: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("<[^>]*>").unwrap());
    let decoded = decode_references(text);
    decode_references(&TAG.replace_all(&decoded, ""))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_transcript(body: &str) -> Result<Vec<String>> {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_str(body);
    let mut entries: Vec<String> = Vec::new();
    let mut finished = false;
    // Open elements below the root, and whether the outermost one is a cue.
    let mut depth = 0;
    let mut cue = false;
    let mut opened = false;
    loop {
        let event = reader.read_event().context("reading caption XML")?;
        match event {
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            Event::DocType(_) if !opened => {}
            Event::Eof if finished => break,
            Event::Eof => bail!("caption XML is incomplete"),
            event if !opened || finished => match event {
                Event::Text(text) if text.as_ref().trim().is_empty() => {}
                Event::Start(root) if !opened && root.name().as_ref() == "transcript" => {
                    opened = true;
                }
                Event::Empty(root) if !opened && root.name().as_ref() == "transcript" => {
                    opened = true;
                    finished = true;
                }
                _ => bail!("expected one transcript XML document"),
            },
            Event::Start(element) => {
                if depth == 0 {
                    cue = element.name().as_ref() == "text";
                    if cue {
                        entries.push(String::new());
                    }
                }
                depth += 1;
            }
            Event::End(_) if depth == 0 => finished = true,
            Event::End(_) => depth -= 1,
            event if cue && depth == 1 => {
                let entry = entries.last_mut().expect("an open cue has an entry");
                match event {
                    Event::Text(text) => entry.push_str(text.as_ref()),
                    Event::CData(text) => entry.push_str(text.as_ref()),
                    Event::GeneralRef(reference) => {
                        if let Some(character) = reference.resolve_char_ref()? {
                            entry.push(character);
                        } else {
                            entry.push_str(
                                quick_xml::escape::resolve_predefined_entity(reference.as_ref())
                                    .context("caption XML contains an unknown entity")?,
                            );
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let cues: Vec<_> = entries
        .iter()
        .map(|entry| clean_cue(entry))
        .filter(|value| !value.is_empty())
        .collect();
    if cues.is_empty() {
        bail!("caption transcript is empty");
    }
    Ok(cues)
}

pub fn format_cues(cues: &[String], width: Option<usize>) -> String {
    let mut segments: Vec<String> = Vec::new();
    let mut sound = false;
    for cue in cues {
        let bracket = cue.starts_with('[') && cue.ends_with(']');
        if segments.is_empty() || bracket || cue.starts_with(">>") || sound {
            segments.push(cue.clone());
        } else {
            let last = segments.last_mut().unwrap();
            last.push(' ');
            last.push_str(cue);
        }
        sound = bracket;
    }
    segments
        .into_iter()
        .map(|segment| match width {
            Some(width) => textwrap::fill(
                &segment,
                textwrap::Options::new(width.max(1))
                    .break_words(false)
                    .word_separator(textwrap::WordSeparator::AsciiSpace)
                    .word_splitter(textwrap::WordSplitter::NoHyphenation)
                    .wrap_algorithm(textwrap::WrapAlgorithm::FirstFit),
            ),
            None => segment,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
