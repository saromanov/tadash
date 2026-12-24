# Tadash

**Ta-da + sh.** A feed of short terminal demos of open source projects.
First a question, then a command typing itself out with its output, and only
then the name of the project.

![Tadash plays three terminal demos and reveals each project name at the end](assets/demo.gif)

Good small projects are hard to notice on GitHub. Tadash never shows stars and
does not rank by them. At least two of every five cards are about little-known
projects while there are any left to show.

## Install

Linux (x86_64):

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/saromanov/tadash/releases/latest/download/tadash-x86_64-unknown-linux-musl.tar.gz | tar -xz -C ~/.local/bin tadash
```

macOS (Intel):

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/saromanov/tadash/releases/latest/download/tadash-x86_64-apple-darwin.tar.gz | tar -xz -C ~/.local/bin tadash
```

Make sure `~/.local/bin` is in your `PATH`, then run `tadash`.

Builds for Linux on ARM and Windows, along with `SHA256SUMS`, are on the
[releases page](https://github.com/saromanov/tadash/releases/latest). The macOS and Windows
builds are not signed, so the system may warn you if you download them with a browser.

There is no ready-made build for Apple silicon Macs yet. There, or anywhere else with
Rust 1.89 or newer, you can build Tadash yourself:

```sh
cargo install --locked --git https://github.com/saromanov/tadash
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
