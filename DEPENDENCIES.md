---
created_on: 2026-10-14 16:47
last_modified: 2026-11-30 12:00
status: current
---

# Dependencies and source behavior

The Go implementation on the `go-legacy` branch (MIT, Alex Gorbatchev) reads the watch page for the title and InnerTube key, requests an Android player response, selects a caption track, decodes XML, and caches a formatted transcript. The Rust project makes the same requests with native Rust libraries and preserves URL forms, manual-caption preference, cue grouping, offline caching, and failure visibility.

| Requirement | Native replacement | Grounding |
| :--- | :--- | :--- |
| YouTube requests and deadline | reqwest 0.13.5, serde_json 1, regex 1, Tokio 1, tokio-util 0.7 | The Go client's requests and patterns; local axum servers exercise the contract. |
| XML/plain text | quick-xml 0.42, scraper 0.29, regex 1 | Native Reader enforces document structure and collects cues, a regular expression strips complete tags, and the HTML parser decodes character references. |
| Wrapping | textwrap 0.16 | Native Unicode display widths with first-fit wrapping at ASCII spaces. |
| Cache | dirs 7, tempfile 3, serde/serde_json 1 | XDG/home lookup, atomic private same-directory files. |
| CLI | cli-command-kit, Clap via its re-export, anyhow/thiserror | Shared help, skill pointer, path formatting, native typed failures. |

The researched MIT crates `yt-transcript-rs 0.1.8`, `ytsrt 0.1.2`, and `ytt 1.1.0` do not satisfy this tool's selection/title/URL/client contract directly. Inspected sources show language-only re-selection and unordered track maps, first-track-only retrieval, or broad CLI/ChatGPT dependencies. yt-dlp would make a separately installed program a prerequisite, which the Go tool never had.

[YouTube's official captions download API](https://developers.google.com/youtube/v3/docs/captions/download) requires authorized editing access and does not provide anonymous public-video transcript retrieval. The undocumented endpoints remain subject to YouTube access restrictions and changes. Live retrieval is separate from local verification.

## Observable corrections and differences

- URL host normalization accepts uppercase `WWW` and rejects lookalike hosts and non-HTTP schemes.
- Human wrapping uses Unicode display columns, and malformed/multiple-root XML is rejected rather than partially accepted.
- Both output modes propagate write failures; cache warnings remain nonfatal when they can be reported.
- `caption get <VIDEO>` is an additional subject-first command that emits JSON in agent mode. The root `<VIDEO>` form keeps the Go text output.
- Usage errors print Clap diagnostics, runtime errors use the `ERR:`/`[ERROR]` prefixes, and `--version` prints the raw version.
- `.v9.json` stores validated cue objects; Go `.v8.txt` entries remain untouched and serve text output when no newer entry exists. Cache lifetime remains indefinite.
- The consent token is read from the page that requested it, without fetching that page a second time. A title may contain an apostrophe or the other quote character.

Direct Rust dependencies use MIT, Apache-2.0, or compatible permissive licenses; scraper is ISC. Consult `Cargo.lock` for exact resolved versions and upstream packages for full notices.
