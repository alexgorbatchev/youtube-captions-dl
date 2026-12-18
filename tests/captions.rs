use youtube_captions_dl::{
    api_key, consent_cookie, format_cues, parse_transcript, parse_video_id, select_track,
    video_title,
};

#[test]
fn video_identifiers_accept_supported_urls_and_reject_lookalikes() {
    for input in [
        " tG1CSRaJhKQ ",
        "https://WWW.YOUTUBE.COM/watch?v=tG1CSRaJhKQ&list=WL",
        "https://youtu.be/tG1CSRaJhKQ?t=2",
        "https://music.youtube.com/watch?v=tG1CSRaJhKQ",
        "https://m.youtube.com/live/tG1CSRaJhKQ",
        "https://youtube.com/shorts/tG1CSRaJhKQ",
        "https://youtube.com/embed/tG1CSRaJhKQ",
        "https://www.youtu.be/tG1CSRaJhKQ",
        "https://www.m.youtube.com/live/tG1CSRaJhKQ",
        "https://youtube.com//shorts/tG1CSRaJhKQ/",
        "//youtu.be/tG1CSRaJhKQ",
    ] {
        assert_eq!(parse_video_id(input).unwrap(), "tG1CSRaJhKQ");
    }
    for input in [
        "",
        "https://evil.youtube.com/watch?v=tG1CSRaJhKQ",
        "https://youtube.com.evil.test/watch?v=tG1CSRaJhKQ",
        "ftp://youtube.com/watch?v=tG1CSRaJhKQ",
        "https://youtube.com/watch?v=!!!!!!!!!!!",
        "https://youtu.be/!!!!!!!!!!!",
        "https://youtube.com/?v=tG1CSRaJhKQ",
        "https://youtube.com/watch",
        "https://youtube.com/watch?v=short",
    ] {
        assert!(parse_video_id(input).is_err(), "{input}");
    }
}

#[test]
fn track_selection_prefers_the_first_manual_track_in_player_order() {
    let select = |tracks: serde_json::Value| {
        select_track(&serde_json::json!({
            "captions": {"playerCaptionsTracklistRenderer": {"captionTracks": tracks}}
        }))
    };
    let selected = select(serde_json::json!([
        {"baseUrl": "https://captions.test/asr", "languageCode": "en", "kind": "asr"},
        {"baseUrl": "", "languageCode": "de"},
        {"baseUrl": "https://captions.test/api?lang=en&fmt=srv3&foo=b%20r", "languageCode": "fr"},
        {"baseUrl": "https://captions.test/later", "languageCode": "es"},
    ]))
    .unwrap();
    assert_eq!(selected.language, "fr");
    assert!(!selected.generated);
    assert_eq!(
        selected.url.as_str(),
        "https://captions.test/api?foo=b+r&lang=en"
    );
    let selected = select(serde_json::json!([
        {"baseUrl": "https://captions.test/asr?fmt=srv3", "languageCode": "en", "kind": "asr"},
        {"baseUrl": "https://captions.test/later", "languageCode": "fr", "kind": "asr"},
    ]))
    .unwrap();
    assert!(selected.generated);
    assert_eq!(selected.language, "en");
    assert_eq!(selected.url.as_str(), "https://captions.test/asr");
    for tracks in [
        serde_json::Value::Null,
        serde_json::json!([]),
        serde_json::json!([{"languageCode": "en"}]),
        serde_json::json!([{"baseUrl": "file:///secret"}]),
    ] {
        assert!(select(tracks).is_err());
    }
    assert!(select_track(&serde_json::json!({"captions": null})).is_err());
}

#[test]
fn track_selection_follows_default_audio_track_caption_order() {
    // Reproduces auto-dubbed videos where captionTracks are sorted alphabetically
    // (e.g. ar before en) while audioTracks[defaultAudioTrackIndex] puts the
    // original language track first in captionTrackIndices.
    let selected = select_track(&serde_json::json!({
        "captions": {
            "playerCaptionsTracklistRenderer": {
                "defaultAudioTrackIndex": 1,
                "audioTracks": [
                    {"captionTrackIndices": [0, 1, 2], "audioTrackId": "ar.10"},
                    {"captionTrackIndices": [2, 0, 1, 2, 99], "audioTrackId": "en-US.4"}
                ],
                "captionTracks": [
                    {"baseUrl": "https://captions.test/ar", "languageCode": "ar", "kind": "asr"},
                    {"baseUrl": "https://captions.test/de", "languageCode": "de", "kind": "asr"},
                    {"baseUrl": "https://captions.test/en", "languageCode": "en", "kind": "asr"}
                ]
            }
        }
    }))
    .unwrap();
    assert_eq!(selected.language, "en");
    assert!(selected.generated);
    assert_eq!(selected.url.as_str(), "https://captions.test/en");

    // defaultCaptionTrackIndex takes precedence within the default audio track,
    // while manual tracks still win over auto-generated tracks.
    let selected = select_track(&serde_json::json!({
        "captions": {
            "playerCaptionsTracklistRenderer": {
                "defaultAudioTrackIndex": 0,
                "audioTracks": [
                    {"defaultCaptionTrackIndex": 2, "captionTrackIndices": [1, 0, 2]}
                ],
                "captionTracks": [
                    {"baseUrl": "https://captions.test/ar", "languageCode": "ar"},
                    {"baseUrl": "https://captions.test/en-asr", "languageCode": "en", "kind": "asr"},
                    {"baseUrl": "https://captions.test/en-manual", "languageCode": "en"}
                ]
            }
        }
    }))
    .unwrap();
    assert_eq!(selected.language, "en");
    assert!(!selected.generated);
    assert_eq!(selected.url.as_str(), "https://captions.test/en-manual");
}

#[test]
fn watch_pages_supply_the_title_key_and_consent() {
    for (page, expected) in [
        (
            r#"<meta property="og:title" content="Talk &amp; Demo"><title>Other</title>"#,
            "Talk & Demo",
        ),
        (
            r#"<META name="a" property='og:title' content='Say "hi"'>"#,
            r#"Say "hi""#,
        ),
        (r#"<meta property="og:title" content="It's on">"#, "It's on"),
        (
            "<meta property=\"og:title\" content=\" \"><TITLE>\nMy &#39;Video&#39; - YouTube\n</TITLE>",
            "My 'Video'",
        ),
    ] {
        assert_eq!(video_title(page).unwrap(), expected);
    }
    assert!(video_title("<title> - YouTube</title>").is_err());
    assert_eq!(
        api_key(r#"{"INNERTUBE_API_KEY":"AIza_-9"}"#).unwrap(),
        "AIza_-9"
    );
    assert!(api_key(r#"{"INNERTUBE_API_KEY":""}"#).is_err());
    assert_eq!(consent_cookie("<html></html>").unwrap(), None);
    let form = r#"<form action="https://consent.youtube.com/s">"#;
    assert_eq!(
        consent_cookie(&format!(r#"{form}<input name="v" value="cb.1">"#)).unwrap(),
        Some("CONSENT=YES+cb.1".into())
    );
    assert!(consent_cookie(form).is_err());
}

#[test]
fn cue_text_keeps_stray_angle_brackets_and_direct_character_data() {
    let cues = parse_transcript(concat!(
        "<?xml version=\"1.0\"?><!DOCTYPE transcript><transcript>between",
        "<text>if x &amp;lt;y then</text>",
        "<text>&lt;b&gt;I&lt;/b&gt; &amp;amp;lt;3 you &amp;amp;lt;tag&amp;amp;gt;</text>",
        "<text>AT&amp;amp &amp;copy &#233;</text>",
        "<text>Hi <b>nested</b> there<!-- note --></text>",
        "<other><text>ignored</text></other>",
        "<text><![CDATA[raw <i>data</i>]]></text><text/>",
        "</transcript><!-- end -->\n"
    ))
    .unwrap();
    assert_eq!(
        cues,
        [
            "if x <y then",
            "I <3 you <tag>",
            "AT& © é",
            "Hi there",
            "raw data"
        ]
    );
    for body in [
        "",
        "<transcript><text>open</text>",
        "<transcript><text>&unknown;</text></transcript>",
        "<transcript><text>a</text></transcript>tail",
    ] {
        assert!(parse_transcript(body).is_err(), "{body}");
    }
}

#[test]
fn wrapping_fills_each_line_and_breaks_only_at_spaces() {
    let text = "aaaa bb cc ddddd well-known/http://a.test/b-c e\u{2014}f";
    assert_eq!(
        format_cues(&[text.into()], Some(10)),
        "aaaa bb cc\nddddd\nwell-known/http://a.test/b-c\ne\u{2014}f"
    );
    assert_eq!(
        format_cues(&["aaa bb cc ddddd".into()], Some(6)),
        "aaa bb\ncc\nddddd"
    );
}

#[test]
fn captions_decode_markup_and_preserve_speaker_and_sound_cues() {
    let cues = parse_transcript(r#"<transcript><text>Hello &amp; welcome</text><text>This is &lt;i&gt;formatted&lt;/i&gt; text</text><text>&amp;gt;&amp;gt; Speaker line one.</text><text>Still the same speaker.</text><text>[applause]</text><text>[cheering]</text><text>Back to normal text.</text><text>   </text></transcript>"#).unwrap();
    assert_eq!(
        format_cues(&cues, Some(80)),
        "Hello & welcome This is formatted text\n>> Speaker line one. Still the same speaker.\n[applause]\n[cheering]\nBack to normal text."
    );
    assert!(parse_transcript("<transcript><text>broken</transcript>").is_err());
    assert!(parse_transcript("<wrong>empty</wrong>").is_err());
    assert!(parse_transcript("<wrong><text>wrong root</text></wrong>").is_err());
    assert!(
        parse_transcript(
            "<transcript><text>ok</text></transcript><transcript><text>extra</text></transcript>"
        )
        .is_err()
    );
    assert!(parse_transcript("<transcript/>").is_err());
    let text = format_cues(&["éé éé éé".into()], Some(5));
    assert_eq!(text, "éé éé\néé");
    assert_eq!(
        format_cues(&["A very long caption remains on one line".into()], None),
        "A very long caption remains on one line"
    );
}
