---
created_on: 2026-10-14 16:47
last_modified: 2026-11-30 12:00
status: current
---

# youtube-captions-dl

Independent Rust CLI for title/caption retrieval. The final Go implementation is on the `go-legacy` branch. Parent [AGENTS.md](../AGENTS.md) applies.

## Commands

- `just setup` prepares development dependencies.
- `just run <VIDEO>`, `just run caption get <VIDEO>` and `just run-ai caption get <VIDEO>`.
- `just test`, `just lint`, `just coverage`, and `just check`.
- CI runs `just check` and `cargo test --doc --locked` on GitHub-hosted Linux and macOS for pull requests and pushes to `main`; fork pull requests use the same hosted jobs.
- `just build` produces `bin/youtube-captions-dl`; Cargo's intermediate files stay in `target/`.

## Contracts

- Keep the root `youtube-captions-dl <VIDEO>` form and its Go-compatible text bytes (title, `---`, 80-column text) in both modes; only `caption get` emits JSON in agent mode. Wrapping is greedy and breaks only at spaces.
- Select the untranslated automatic track: yt-dlp lists machine translations beside it, often first, and marks the original with `-orig`.
- Integrate native yt-dlp metadata and subtitle request headers; use the shared `cli-deps::ProcessRunner`, without manual process emulation or private InnerTube request copies.
- Preserve the single 30-second workflow deadline and typed cancellation. Stop yt-dlp through the runner's cancellation token for both caller cancellation and the deadline, never by dropping its future, so the runner's SIGTERM-then-SIGKILL termination completes before the command exits. `main` translates SIGINT and SIGTERM into token cancellation because yt-dlp runs in its own session. Cache hits must avoid HTTP and subprocess execution.
- Keep manual-track priority, extractor JSON order, and `srv1` XML validation. The native Reader enforces one complete document with the expected root and collects each cue's direct character data.
- Retain atomic same-directory cache replacement and private Unix file permissions. Cache payloads hold cues rather than human presentation, so formatting is applied independently in both modes.
- Only the CLI error boundary reports returned errors. Route diagnostic paths through `cli_command_kit::display_message`; filesystem calls keep native paths.
- Keep `skills/youtube-captions-dl/SKILL.md` synchronized in the same change as commands, arguments, flags, aliases, defaults, environment, output, and side effects; update its `last_modified` metadata. The `skill` pointer names the `alexgorbatchev/youtube-captions-dl` repository.
- Whenever runtime results change, change a corresponding behavioral test and retain at least 90% line and function coverage; `scripts/` is excluded. Prove meaningful regressions by disabling and restoring the implementation.
- Use local HTTP servers and subprocesses for tests. Use owned system-temporary directories for test fixtures, and stop and reap their processes before deleting scratch. Keep disposable development artifacts in `.tmp/` and retained logs in `.state/`; scope rustfmt to this package's explicit files, including `tests/support/mod.rs`.
- Never claim live YouTube, macOS, Windows, release, or authenticated behavior from local fixtures. `.github/workflows/release.yml` publishes an annotated `v*` tag whose message becomes the release notes; its name must match the crate version. Never publish releases, tags, packages, or deployments without explicit authorization.
- Persist standing instructions in place; keep progress and test results outside this file.

## References

- [Dependency choices](DEPENDENCIES.md).
- [Usage skill](skills/youtube-captions-dl/SKILL.md).
