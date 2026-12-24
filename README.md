# Tadash

**Ta-da + sh.** A feed of short terminal demos of open source projects.
First a question, then a command typing itself out with its output, and only
then the name of the project.

```text
  ▶ tadash   Feed   Saved 0                                         1/10

  Who took port 3000?

  ╭────────────────────────────────────────────────────────────────────╮
  │ $ sonar list --tree                                                │
  │ my-app  (3 ports, running)                        ~/code/my-app    │
  │ ├─ 5432  db          postgres:17                  http://localh…   │
  │ ├─ 5173  frontend    vite (v5.4)                  http://localh…   │
  │ └─ 8000  api         uvicorn app:app              http://localh…   │
  │ ungrouped (1 port)                                                 │
  │ └─ 3000  next-server (v16.1.6)                    http://localh…   │
  ╰────────────────────────────────────────────────────────────────────╯

  raskrebs/sonar  ·  Go  ·  MIT
```

Good small projects are hard to notice on GitHub. Tadash never shows stars and
does not rank by them. At least two of every five cards are about little-known
projects while there are any left to show.

## Install

You need Rust 1.89.0 or newer.

```sh
cargo install --git https://github.com/saromanov/tadash
tadash
```

## Commands

| Command | What it does |
|---|---|
| `tadash` | today's pack of 10 cards |
| `tadash --lang rust` | only projects in one language |
| `tadash collect --lang Go --limit 100` | find projects with no stars and make candidate cards |
| `tadash collect --lang Go --known` | the same for well-known projects (1000+ stars) |
| `tadash add owner/project` | make candidate cards from one repository |
| `tadash review` | `y` accept, `n` reject, `e` rewrite the hook |
| `tadash saved` | list saved projects |
| `tadash stats` | your interests and the catalog size |

Keys in the feed: `↓`/`j` next, `↑`/`k` back, `space` pause, `r` replay, `s` save,
`x` not for me, `o` open on GitHub, `Tab` saved, `?` help, `q` quit.

## How it works

- `readme.rs` looks in a README for a command together with its output and scores it
  from 0 to 100. Setup steps, help screens and output of other tools are skipped.
  No LLM and no API keys.
- `feed.rs` builds the pack. It learns from what you save, open, replay, finish,
  skip and hide. Every fifth card ignores your interests.
- `ui.rs` plays the demo, `store.rs` keeps everything on your machine in
  `$XDG_DATA_HOME/tadash` (usually `~/.local/share/tadash`). There is no telemetry.

Tadash never runs code from the projects it shows and strips control characters
from README text. Only `collect` and `add` use the network. Set `GITHUB_TOKEN` if you hit
the GitHub rate limit.

## The built-in catalog

`assets/cards.json` has 100 projects; 80 of them had no stars when collected on
25 December 2026. Demos are quoted from the projects' READMEs, some are shortened,
and they belong to their authors under the license named on each card (MIT or
Apache-2.0). The tools were not run, so the output is as their authors
documented it. The hooks were written with Claude.

Is your project here and you want it changed or removed? Please open an issue.

## License

[MIT](LICENSE)
