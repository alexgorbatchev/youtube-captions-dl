#![cfg(unix)]

mod support;

use axum::http::Method;
use cli_command_kit::Mode;
use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    time::Duration,
};
use support::{CliGuard, Fixture, PAGE, player, route};
use tokio_util::sync::CancellationToken;
use youtube_captions_dl::{Cache, Captions, FetchError};

const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\n");

async fn run(
    args: &[&str],
    mode: Mode,
    token: &CancellationToken,
    fixture: Option<&Fixture>,
) -> (u8, String, String) {
    let mut output = Vec::new();
    let mut errors = Vec::new();
    let status = youtube_captions_dl::entry(
        args.iter().map(OsString::from),
        &mut output,
        &mut errors,
        mode,
        token,
        fixture.map(|fixture| &fixture.runtime),
    )
    .await;
    (
        status,
        String::from_utf8(output).unwrap(),
        String::from_utf8(errors).unwrap(),
    )
}

#[tokio::test]
async fn watch_player_and_transcript_feed_cache_and_dual_mode_output() {
    for mode in [Mode::Human, Mode::Agent] {
        let fixture = Fixture::transcript(
            "<transcript><text>Hello</text><text>world.</text><text>[Music]</text></transcript>",
        )
        .await;
        let token = CancellationToken::new();
        let args = [
            "youtube-captions-dl",
            "caption",
            "get",
            "https://youtu.be/tG1CSRaJhKQ",
        ];
        let (status, output, errors) = run(&args, mode, &token, Some(&fixture)).await;
        assert_eq!(status, 0, "{errors}");
        assert!(errors.is_empty());
        if mode == Mode::Agent {
            let value: serde_json::Value = serde_json::from_str(&output).unwrap();
            assert_eq!(value["text"], "Hello world.\n[Music]");
            assert_eq!(value["title"], "Caption & talk");
            assert_eq!(value["language"], "en");
            assert_eq!(value["generated"], false);
            assert_eq!(output.lines().count(), 1);
        } else {
            assert_eq!(output, "Caption & talk\n---\nHello world.\n[Music]\n");
        }
        let requests = fixture.requests();
        assert_eq!(requests.len(), 3);
        for request in &requests {
            assert!(request.header("user-agent").starts_with("Mozilla/5.0"));
            assert_eq!(request.header("accept-language"), "en-US,en;q=0.9");
            assert_eq!(request.header("cookie"), "");
        }
        assert_eq!(requests[0].method, Method::GET);
        assert_eq!(requests[0].uri, "/watch?v=tG1CSRaJhKQ");
        assert_eq!(requests[1].method, Method::POST);
        assert_eq!(requests[1].uri, "/youtubei/v1/player?key=test-Key_1");
        assert_eq!(requests[1].header("content-type"), "application/json");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&requests[1].body).unwrap(),
            serde_json::json!({
                "context": {"client": {"clientName": "ANDROID", "clientVersion": "20.10.38"}},
                "videoId": "tG1CSRaJhKQ",
            })
        );
        assert_eq!(requests[2].method, Method::GET);
        assert_eq!(requests[2].uri, "/captions?a=1&lang=en");
        assert_eq!(
            run(&args, mode, &token, Some(&fixture)).await,
            (0, output, String::new())
        );
        assert_eq!(fixture.requests().len(), 3, "the cache needs no requests");
    }
}

#[tokio::test]
async fn consent_pages_are_accepted_for_every_later_request() {
    const CONSENT: &str = concat!(
        r#"<form action="https://consent.youtube.com/s">"#,
        r#"<input name="v" value="cb.2024"></form>"#
    );
    let fixture = Fixture::new(|request, origin| {
        if request.header("cookie").is_empty() {
            return (200, CONSENT.into());
        }
        let transcript = "<transcript><text>Agreed</text></transcript>";
        (200, route(request, origin, transcript))
    })
    .await;
    let captions = fixture
        .runtime
        .client
        .fetch("tG1CSRaJhKQ", &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(captions.cues, ["Agreed"]);
    let cookies: Vec<_> = fixture
        .requests()
        .iter()
        .map(|request| request.header("cookie").to_owned())
        .collect();
    let accepted = "CONSENT=YES+cb.2024";
    assert_eq!(cookies, ["", accepted, accepted, accepted]);
}

#[tokio::test]
async fn root_argument_prints_the_same_text_in_every_mode() {
    for mode in [Mode::Human, Mode::Agent] {
        let fixture =
            Fixture::transcript("<transcript><text>Hello</text><text>[Music]</text></transcript>")
                .await;
        for pass in 0..2 {
            assert_eq!(
                run(
                    &["youtube-captions-dl", "https://youtu.be/tG1CSRaJhKQ"],
                    mode,
                    &CancellationToken::new(),
                    Some(&fixture)
                )
                .await,
                (
                    0,
                    "Caption & talk\n---\nHello\n[Music]\n".into(),
                    String::new()
                ),
                "pass {pass}"
            );
        }
        assert_eq!(fixture.requests().len(), 3);
    }
}

#[tokio::test]
async fn transcripts_cached_by_go_releases_are_read_offline_as_text() {
    let fixture = Fixture::new(|_, _| (500, String::new())).await;
    let token = CancellationToken::new();
    let directory = &fixture.runtime.cache.directory;
    fs::create_dir_all(directory).unwrap();
    let cached = directory.join("-bcdefghijk.v8.txt");
    fs::write(&cached, "Old title\n---\nOld text").unwrap();
    for (args, mode) in [
        (
            vec!["youtube-captions-dl", "--", "-bcdefghijk"],
            Mode::Human,
        ),
        (
            vec!["youtube-captions-dl", "--", "-bcdefghijk"],
            Mode::Agent,
        ),
        (
            vec!["youtube-captions-dl", "caption", "get", "--", "-bcdefghijk"],
            Mode::Human,
        ),
    ] {
        assert_eq!(
            run(&args, mode, &token, Some(&fixture)).await,
            (0, "Old title\n---\nOld text\n".into(), String::new())
        );
    }
    let json = ["youtube-captions-dl", "caption", "get", "--", "-bcdefghijk"];
    assert_eq!(run(&json, Mode::Agent, &token, Some(&fixture)).await.0, 1);
    fs::write(&cached, "").unwrap();
    let text = ["youtube-captions-dl", "--", "-bcdefghijk"];
    assert_eq!(run(&text, Mode::Human, &token, Some(&fixture)).await.0, 1);
    fs::remove_file(&cached).unwrap();
    fs::create_dir(&cached).unwrap();
    let (status, _, errors) = run(&text, Mode::Human, &token, Some(&fixture)).await;
    assert_eq!(status, 1);
    assert!(
        errors.starts_with("[WARN] reading cache failed"),
        "{errors}"
    );
}

#[tokio::test]
async fn cache_failures_are_nonfatal_warnings_and_do_not_replace_blockers() {
    for mode in [Mode::Agent, Mode::Human] {
        let fixture = Fixture::transcript("<transcript><text>Recovered</text></transcript>").await;
        let path = fixture.cache_file();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::create_dir(&path).unwrap();
        let (status, output, errors) = run(
            &["youtube-captions-dl", "caption", "get", "tG1CSRaJhKQ"],
            mode,
            &CancellationToken::new(),
            Some(&fixture),
        )
        .await;
        assert_eq!(status, 0);
        assert!(output.contains("Recovered"));
        assert_eq!(errors.lines().count(), 2);
        assert!(errors.contains("reading cache failed"));
        assert!(errors.contains("writing cache failed"));
        assert!(path.is_dir());
    }
}

#[tokio::test]
async fn retrieval_failures_name_the_step_once_and_write_no_cache() {
    let reply = |path: &'static str, status: u16, body: String| {
        move |request: &support::Request, origin: &str| {
            if request.uri.starts_with(path) {
                (status, body.clone())
            } else {
                (200, route(request, origin, "<transcript/>"))
            }
        }
    };
    let untitled = PAGE.replace("og:title", "og:other");
    let keyless = PAGE.replace("INNERTUBE_API_KEY", "OTHER_KEY");
    let consent = r#"<form action="https://consent.youtube.com/s"></form>"#;
    let bad_token = format!("{consent}<input name=\"v\" value=\"a\u{1}\">");
    for (path, status, body, expected) in [
        (
            "/watch",
            429,
            String::new(),
            "fetching watch page for tG1CSRaJhKQ: unexpected HTTP status 429 from 127.0.0.1",
        ),
        ("/watch", 204, String::new(), "unexpected HTTP status 204"),
        ("/watch", 200, untitled, "video title was not present"),
        ("/watch", 200, keyless, "INNERTUBE_API_KEY was not present"),
        (
            "/watch",
            200,
            consent.into(),
            "could not find consent token",
        ),
        ("/watch", 200, bad_token, "fetching watch page"),
        ("/youtubei", 403, "{}".into(), "unexpected HTTP status 403"),
        (
            "/youtubei",
            200,
            "<html>".into(),
            "decoding player response",
        ),
        (
            "/youtubei",
            200,
            "{}".into(),
            "captions are not available for this video",
        ),
        (
            "/youtubei",
            200,
            player("file:///secret").replace("https://unused.test/asr", ""),
            "no usable caption tracks found",
        ),
        ("/captions", 404, String::new(), "fetching transcript for"),
        (
            "/captions",
            200,
            "<html>bad</html>".into(),
            "parsing transcript for",
        ),
        (
            "/captions",
            200,
            "<transcript/>".into(),
            "caption transcript is empty",
        ),
    ] {
        let fixture = Fixture::new(reply(path, status, body)).await;
        let (status, output, errors) = run(
            &["youtube-captions-dl", "caption", "get", "tG1CSRaJhKQ"],
            Mode::Agent,
            &CancellationToken::new(),
            Some(&fixture),
        )
        .await;
        assert_eq!(status, 1);
        assert!(output.is_empty());
        assert_eq!(errors.lines().count(), 1, "{errors}");
        assert!(errors.starts_with("ERR:"), "{errors}");
        assert!(errors.contains(expected), "{expected}: {errors}");
        assert!(!fixture.runtime.cache.directory.exists());
    }
    let mut fixture = Fixture::transcript("<transcript/>").await;
    fixture.runtime.client.origin = "http://127.0.0.1:1".parse().unwrap();
    let error = fixture
        .runtime
        .client
        .fetch("tG1CSRaJhKQ", &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("performing HTTP request"));
}

#[tokio::test]
async fn deadline_and_cancellation_end_a_stalled_retrieval() {
    let mut fixture = Fixture::new(|_, _| (0, String::new())).await;
    fixture.runtime.client.deadline = Duration::from_millis(30);
    let token = CancellationToken::new();
    let error = fixture
        .runtime
        .client
        .fetch("tG1CSRaJhKQ", &token)
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<FetchError>(),
        Some(FetchError::Timeout)
    ));
    fixture.runtime.client.deadline = Duration::from_secs(30);
    let trigger = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        trigger.cancel();
    });
    for _ in 0..2 {
        // The second run starts with the token already cancelled.
        assert_eq!(
            run(
                &["youtube-captions-dl", "caption", "get", "tG1CSRaJhKQ"],
                Mode::Agent,
                &token,
                Some(&fixture),
            )
            .await,
            (130, String::new(), "ERR: operation cancelled\n".into())
        );
    }
    assert!(!fixture.runtime.cache.directory.exists());
}

struct Broken;
impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("writer unavailable"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn metadata_and_validation_are_offline_and_handle_output_failures() {
    for mode in [Mode::Human, Mode::Agent] {
        let token = CancellationToken::new();
        assert_eq!(
            run(&["youtube-captions-dl", "--version"], mode, &token, None).await,
            (0, VERSION.into(), String::new())
        );
        for args in [
            vec!["youtube-captions-dl", "--help"],
            vec!["youtube-captions-dl", "caption", "--help"],
            vec!["youtube-captions-dl", "caption", "get", "--help"],
            vec!["youtube-captions-dl", "help", "caption", "get"],
            vec!["youtube-captions-dl", "skill", "--help"],
        ] {
            let (status, output, errors) = run(&args, mode, &token, None).await;
            assert_eq!(status, 0, "{errors}");
            assert!(errors.is_empty());
            assert_eq!(output.starts_with("ALERT: Agents must read `AGENT=1 youtube-captions-dl skill` before using this tool.\n"), mode == Mode::Agent);
            if args.contains(&"get") {
                let words = output.split_whitespace().collect::<Vec<_>>().join(" ");
                assert!(words.contains("YouTube URL or 11-character video ID"));
            }
        }
        for args in [
            vec!["youtube-captions-dl", "skill", "extra"],
            vec!["youtube-captions-dl", "tG1CSRaJhKQ", "extra"],
            vec!["youtube-captions-dl", "--bad"],
        ] {
            let (status, output, errors) = run(&args, mode, &token, None).await;
            assert_eq!(status, 2);
            assert!(output.is_empty());
            assert!(errors.contains("error:"));
        }
        let (status, output, errors) = run(&["youtube-captions-dl"], mode, &token, None).await;
        assert_eq!(status, 2);
        assert!(output.is_empty());
        assert!(errors.contains("VIDEO"));
        for args in [
            vec!["youtube-captions-dl", "caption", "get", "invalid"],
            vec!["youtube-captions-dl", "invalid"],
            vec!["youtube-captions-dl", ""],
        ] {
            let (status, output, errors) = run(&args, mode, &token, None).await;
            assert_eq!(status, 1);
            assert!(output.is_empty());
            assert_eq!(errors.lines().count(), 1);
            assert!(errors.contains("parsing video URL"), "{errors}");
        }
        assert_eq!(
            run(
                &["youtube-captions-dl", "--version", "tG1CSRaJhKQ"],
                mode,
                &token,
                None
            )
            .await,
            (0, VERSION.into(), String::new())
        );
        let fixture = Fixture::new(|_, _| (500, String::new())).await;
        fixture
            .runtime
            .cache
            .save(&Captions {
                video_id: "tG1CSRaJhKQ".into(),
                title: "Cached".into(),
                language: "en".into(),
                generated: false,
                cues: vec!["Hello".into()],
            })
            .unwrap();
        for args in [
            vec!["youtube-captions-dl", "skill"],
            vec!["youtube-captions-dl", "--version"],
            vec!["youtube-captions-dl", "--help"],
            vec!["youtube-captions-dl", "caption", "get", "tG1CSRaJhKQ"],
        ] {
            let mut errors = Vec::new();
            assert_eq!(
                youtube_captions_dl::entry(
                    args.iter().map(OsString::from),
                    &mut Broken,
                    &mut errors,
                    mode,
                    &token,
                    Some(&fixture.runtime)
                )
                .await,
                1
            );
            assert_eq!(String::from_utf8(errors).unwrap().lines().count(), 1);
        }
    }
    let human = run(
        &["youtube-captions-dl", "skill"],
        Mode::Human,
        &CancellationToken::new(),
        None,
    )
    .await;
    let agent = run(
        &["youtube-captions-dl", "skill"],
        Mode::Agent,
        &CancellationToken::new(),
        None,
    )
    .await;
    assert_eq!(human, agent);
    assert!(human.1.contains(
        "npx skills add alexgorbatchev/youtube-captions-dl --skill youtube-captions-dl\n"
    ));
}

#[test]
fn native_binary_respects_environment_and_reads_cache_offline() {
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("xdg");
    let cache = Cache {
        directory: xdg.join("youtube-captions-dl"),
    };
    cache
        .save(&Captions {
            video_id: "tG1CSRaJhKQ".into(),
            title: "Offline title".into(),
            language: "en".into(),
            generated: true,
            cues: vec!["Offline caption.".into()],
        })
        .unwrap();
    for agent in ["0", "true"] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_youtube-captions-dl"))
            .args(["caption", "get", "tG1CSRaJhKQ"])
            .env("AGENT", agent)
            .env("XDG_CACHE_HOME", &xdg)
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(result.stderr.is_empty());
        let output = String::from_utf8(result.stdout).unwrap();
        if agent == "true" {
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&output).unwrap()["text"],
                "Offline caption."
            );
        } else {
            assert!(output.starts_with("Offline title\n"));
        }
    }
    let version = std::process::Command::new(env!("CARGO_BIN_EXE_youtube-captions-dl"))
        .arg("-v")
        .env("XDG_CACHE_HOME", "relative")
        .output()
        .unwrap();
    assert!(version.status.success());
    assert_eq!(version.stdout, VERSION.as_bytes());
    let invalid = std::process::Command::new(env!("CARGO_BIN_EXE_youtube-captions-dl"))
        .args(["caption", "get", "tG1CSRaJhKQ"])
        .env("XDG_CACHE_HOME", "relative")
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert!(
        String::from_utf8(invalid.stderr)
            .unwrap()
            .contains("XDG_CACHE_HOME must be absolute")
    );
}

#[test]
fn skill_covers_live_interface_and_its_exact_repository_destination() {
    let guide = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/skills/youtube-captions-dl/SKILL.md"
    ))
    .unwrap();
    let missing = cli_command_kit::skill_omissions(
        &youtube_captions_dl::command(),
        &youtube_captions_dl::help_options(),
        &guide,
    );
    assert!(missing.is_empty(), "{missing:?}");
    assert!(
        guide
            .lines()
            .any(|line| line == "name: youtube-captions-dl")
    );
}

#[test]
fn interrupt_and_termination_signals_cancel_the_cli() {
    for signal in [rustix::process::Signal::INT, rustix::process::Signal::TERM] {
        let dir = tempfile::tempdir().unwrap();
        // A proxy that accepts the connection and never answers it.
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let child = std::process::Command::new(env!("CARGO_BIN_EXE_youtube-captions-dl"))
            .args(["caption", "get", "tG1CSRaJhKQ"])
            .env("AGENT", "1")
            .env("XDG_CACHE_HOME", dir.path().join("xdg"))
            .env(
                "HTTPS_PROXY",
                format!("http://{}", proxy.local_addr().unwrap()),
            )
            .env_remove("https_proxy")
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let cli = CliGuard(Some(child));
        let connection = proxy.accept().unwrap();
        let pid = rustix::process::Pid::from_child(cli.0.as_ref().unwrap());
        rustix::process::kill_process(pid, signal).unwrap();
        let output = cli.wait();
        drop(connection);
        assert_eq!(output.status.code(), Some(130), "{signal:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr, b"ERR: operation cancelled\n");
        assert!(
            !dir.path().join("xdg").exists(),
            "a cancelled run writes no cache"
        );
    }
}

#[test]
fn shared_cli_commands_expose_completion_and_skill_install() {
    let invoke = |agent: &str, args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_youtube-captions-dl"))
            .env("AGENT", agent)
            .args(args)
            .output()
            .unwrap()
    };
    let bash = invoke("0", &["completion", "bash"]);
    assert!(
        bash.status.success(),
        "{}",
        String::from_utf8_lossy(&bash.stderr)
    );
    assert!(bash.stderr.is_empty());
    let script = String::from_utf8(bash.stdout).unwrap();
    assert!(script.contains("complete "));
    assert!(script.contains("skill"));
    assert!(script.contains("install"));
    let agent = invoke("1", &["completion", "bash"]);
    assert!(agent.status.success());
    assert_eq!(agent.stdout, script.as_bytes());

    let install = invoke("0", &["help", "skill", "install"]);
    assert!(install.status.success());
    assert!(String::from_utf8(install.stdout).unwrap().contains("<dir>"));
}
