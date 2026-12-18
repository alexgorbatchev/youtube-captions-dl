`youtube-captions-dl` retrieves a YouTube video's title and readable captions for terminal users and automation. It caches successful retrievals so repeated reads work offline.

# What It Does

- **Captions:** Accepts video IDs and watch, short, live, embed, and short-link URLs.
- **Track selection:** Prefers manual captions and falls back to automatic captions.
- **Readable text:** Decodes markup, groups speaker and sound cues, and wraps human output.
- **Automation:** `AGENT=1 youtube-captions-dl caption get <VIDEO>` emits a compact JSON object.

# How It Works

- Run `youtube-captions-dl <VIDEO>` with a YouTube URL or video ID to print plain text. `youtube-captions-dl caption get <VIDEO>` prints the same text, or JSON when `AGENT=1`.
- A cached copy is returned immediately when available.
- Otherwise, the tool asks YouTube which captions exist, downloads the selected transcript, caches it, and prints the result.

# How it Really Works

- Uncached retrieval reads the watch page, YouTube's private player endpoint, and the selected XML caption track over HTTPS. No other program is needed. YouTube's official captions API only serves videos its caller can edit, so these endpoints are undocumented and can change.
- Manual captions take precedence over automatic captions, following the default audio track's caption order when present and player order otherwise. There is no language-selection option.
- A 30-second deadline covers all requests together. YouTube access restrictions can prevent a fetch.
- Cached cues live indefinitely in `$XDG_CACHE_HOME/youtube-captions-dl/<ID>.v9.json`, falling back to `~/.cache/youtube-captions-dl/`. Remove a video's file to refresh it. Text transcripts cached by Go releases (`<ID>.v8.txt`) are still printed when no newer entry exists; JSON output ignores them. Cache files are atomically replaced and private on Unix.
- Cache warnings go to stderr and retrieval continues when possible. Text output contains the title, a `---` line, and captions wrapped to 80 display columns, without splitting words. JSON output contains `video_id`, `title`, `language`, `generated`, and unwrapped `text` as one JSON object.
- Ctrl-C (SIGINT) and SIGTERM cancel the run.
- Exit 0 means success or help/version output, exit 1 means failure, exit 2 means incorrect command-line usage, and exit 130 means cancellation. An output failure can occur after a successful cache write.

# Installation

Download the archive for your platform from [GitHub Releases](https://github.com/alexgorbatchev/youtube-captions-dl/releases) and put the `youtube-captions-dl` executable on `PATH`. Releases cover Linux, macOS, and Windows on amd64 and arm64. Contributor build instructions are in [AGENTS.md](AGENTS.md).

# Setup

- Set `XDG_CACHE_HOME` to an absolute directory when choosing a cache parent; empty/unset uses the resolved home directory's `.cache`.

# Quick Start

```sh
youtube-captions-dl https://youtu.be/tG1CSRaJhKQ
AGENT=1 youtube-captions-dl caption get tG1CSRaJhKQ
youtube-captions-dl --version
youtube-captions-dl skill
```

Sample Output, from a local cached example:

```text
Offline title
---
Offline caption.
```

# Options & Flags

| Flag | Short | Default | Description |
| :--- | :--- | :--- | :--- |
| `--help` | `-h` | `false` | Print help for the current command. |
| `--version` | `-v` | `false` | Print the raw version at the root. |

Both `youtube-captions-dl <VIDEO>` and `caption get <VIDEO>` accept one URL or 11-character video ID and have no additional flags. Put `--` before an ID that begins with `-`. `help [COMMAND]...` prints nested help. `skill` prints the install command and source skill URL offline; the Rust skill itself lives at [skills/youtube-captions-dl/SKILL.md](skills/youtube-captions-dl/SKILL.md).

# Go Implementation

Versions up to 1.1.0 were written in Go. The last Go revision is on the `go-legacy` branch.

# License

[MIT](LICENSE), Alex Gorbatchev.
