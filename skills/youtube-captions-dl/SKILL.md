---
name: youtube-captions-dl
description: Retrieve a YouTube video's title and plain-text captions with youtube-captions-dl, including cached retrieval and machine-readable output.
author: alexgorbatchev
metadata:
  created_on: 2026-10-14 16:47
  last_modified: 2026-12-17 18:16
  status: current
---

# youtube-captions-dl

`AGENT=1 youtube-captions-dl caption get <VIDEO>` prints one JSON object: `video_id`, `title`,
`language`, `generated` (boolean) and `text` (unwrapped cue groups). `youtube-captions-dl [VIDEO]` prints
the title, a `---` line and text wrapped to 80 columns in either mode, as does `caption get` without
agent mode. `youtube-captions-dl caption` only groups `caption get`; without arguments the root prints
help to stderr and exits 2.

`VIDEO` is an 11-character ID (`A-Z`, `a-z`, `0-9`, `_`, `-`, case-sensitive) or an HTTP(S) URL on
`youtube.com`, `m.youtube.com`, `music.youtube.com` or `youtu.be` (optional `www.`): `/watch?v=`,
`/shorts/`, `/live/`, `/embed/` or `youtu.be/<ID>`. Put `--` before an ID that begins with `-`.

Flags: `--help`, `-h` (bool, default false) on every command; `--version`, `-v` (bool, default false) on
the root. Generated commands: `youtube-captions-dl help [COMMAND]...`, `youtube-captions-dl completion
<shell>`, `youtube-captions-dl skill` (prints the install command offline) and
`youtube-captions-dl skill install <dir>` (installs with Git into `<dir>/youtube-captions-dl`, refuses an
existing one, prints `installed: <path>`).

## Retrieval and caching

The first manual caption track is used, else the first automatic one, ordered by the default audio track's caption list when YouTube provides it (falling back to player order). Uncached runs read the watch page
for the title and public API key, ask YouTube's private player endpoint for tracks and download the track
XML, all within one 30-second deadline. A consent page's `CONSENT` cookie is used for that run only.
YouTube can restrict a video or change these undocumented endpoints; no flag works around that. Errors
name the failed step (missing title, key or captions, non-200 status, bad XML, empty transcript).

The cache is `$XDG_CACHE_HOME/youtube-captions-dl/<ID>.v9.json` (`~/.cache/...` when `XDG_CACHE_HOME` is
empty or unset; a nonempty value must be absolute), kept indefinitely, written atomically with mode 0600.
Cache hits make no requests; delete the file to fetch again. Cache failures are warnings and retrieval
continues. Text output also reads an older nonempty `<ID>.v8.txt`; JSON output fetches instead.

Captions are decoded to plain text; speaker cues (`>>`) and bracketed sound cues start new lines.

## Environment and results

| Variable | Behavior |
| :--- | :--- |
| `AGENT` | `1`, `true` or `yes`: agent help, `ERR:`/`WARN:` prefixes and JSON from `caption get`. |
| `XDG_CACHE_HOME` | Absolute cache parent. |
| `COLUMNS` | Terminal width for human help and dividers. |
| `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY` | Standard proxy settings. |

Exit 0 success; 2 usage error; 1 invalid video, cache location, HTTP, parsing, output or signal-setup
failure; 130 cancelled by SIGINT or SIGTERM. Errors print once on stderr. A failed output write can
happen after the cache entry was written.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/youtube-captions-dl> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
