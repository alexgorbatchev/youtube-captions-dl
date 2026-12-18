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
}

/// Selects the first manual track, or else the first track, in default audio
/// track caption order (falling back to player order).
pub fn select_track(player: &serde_json::Value) -> Result<CaptionTrack> {
    let text = |track: &serde_json::Value, field: &str| {
        track
            .get(field)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let renderer = player.pointer("/captions/playerCaptionsTracklistRenderer");
    let raw_tracks = renderer
        .and_then(|value| value.get("captionTracks"))
        .and_then(serde_json::Value::as_array)
        .filter(|tracks| !tracks.is_empty())
        .context("captions are not available for this video")?;
    let order = preferred_track_order(renderer, raw_tracks.len());
    let mut tracks: Vec<_> = order
        .into_iter()
        .filter_map(|index| {
            let track = &raw_tracks[index];
            let url = Url::parse(&text(track, "baseUrl")).ok()?;
            matches!(url.scheme(), "http" | "https").then(|| CaptionTrack {
                url: transcript_url(url),
                language: text(track, "languageCode"),
                generated: !text(track, "kind").is_empty(),
            })
        })
        .collect();
    tracks.sort_by_key(|track| track.generated);
    tracks
        .into_iter()
        .next()
        .context("no usable caption tracks found")
}

/// Orders caption track indices using the default audio track's caption list
/// first so auto-dubbed videos do not fall back to alphabetical track order.
fn preferred_track_order(renderer: Option<&serde_json::Value>, count: usize) -> Vec<usize> {
    let mut order = Vec::with_capacity(count);
    let mut seen = vec![false; count];
    let mut push = |index: usize| {
        if index < count && !seen[index] {
            seen[index] = true;
            order.push(index);
        }
    };
    let default_audio = renderer.and_then(|value| {
        let index = value.get("defaultAudioTrackIndex")?.as_u64()?;
        let index = usize::try_from(index).ok()?;
        value.get("audioTracks")?.as_array()?.get(index)
    });
    if let Some(audio) = default_audio {
        if let Some(index) = audio
            .get("defaultCaptionTrackIndex")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
        {
            push(index);
        }
        if let Some(indices) = audio
            .get("captionTrackIndices")
            .and_then(serde_json::Value::as_array)
        {
            for value in indices {
                if let Some(index) = value.as_u64().and_then(|raw| usize::try_from(raw).ok()) {
                    push(index);
                }
            }
        }
    }
    for index in 0..count {
        push(index);
    }
    order
}

/// Asks for the default transcript format instead of the one the player requested.
fn transcript_url(mut url: Url) -> Url {
    let mut parameters: Vec<_> = url
        .query_pairs()
        .filter(|(name, _)| name != "fmt")
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    parameters.sort_by(|(left, _), (right, _)| left.cmp(right));
    url.set_query(None);
    if !parameters.is_empty() {
        url.query_pairs_mut().extend_pairs(parameters);
    }
    url
}

/// Decodes character references without interpreting markup.
pub(crate) fn decode_references(text: &str) -> String {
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
