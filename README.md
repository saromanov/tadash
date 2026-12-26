# Tadash

**Ta-da + sh.** A feed of short terminal demos of open source projects.
A command types itself out with its output, and then you learn what the project
is about and a thing or two about the people and commits behind it. The feed never ends:
new projects are found on GitHub while you watch.

![Tadash plays three terminal cards with a link to each project and facts about it](assets/demo.gif)

<sub>Recorded with `tadash --offline`, which plays the built-in cards.</sub>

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
Rust 1.99 or newer, you can build Tadash yourself:

```sh
cargo install --locked --git https://github.com/saromanov/tadash
```

## Commands

| Command | What it does |
|---|---|
| `tadash` | the feed; it goes on from where you left it |
| `tadash --lang rust` | only projects in one language |
| `tadash --offline` | no network: the built-in cards and the ones already loaded |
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
- `feed.rs` picks the next cards. It learns from what you save, open, replay, finish,
  skip and hide. Every fifth card ignores your interests.
  It mixes languages and keeps cards of one project, tools for AI agents and stories of one
  kind apart.
  Up to every fourth card is a story: `git log` instead of the tool, because a project
  is not only what it does.
- `story.rs` looks for stories in the commits of found projects: a year of silence, a whole
  project written in three hours, a project that lives on Sundays, a commit called “it works!!!”. The commands are real:
  run them in the repository and you get the same output, until new commits arrive.
- `facts.rs` reads the commit history: how many people, the busiest day, the first commit.
- `github.rs` finds projects with no stars in the background, in three languages and topics
  at a time. The first card takes a few
  seconds. After that Tadash keeps up to 100 cards you have not seen in `fresh.json`, so the
  next start is instant. **Nobody reviews these cards**, and they say so. If the search
  fails or finds nothing new, the feed repeats the cards you saw longest ago.
- `ui.rs` plays the demo, `store.rs` keeps everything on your machine in
  `$XDG_DATA_HOME/tadash` (usually `~/.local/share/tadash`). There is no telemetry.

Tadash never runs code from the projects it shows and strips control characters
from README text. The network is used by the feed, `collect` and `add`, and only to read public
data from GitHub. `tadash --offline` keeps the feed off the network. Set `GITHUB_TOKEN` if you
hit the GitHub rate limit; without it many cards have no facts.

## The built-in catalog

It is played by `tadash --offline`. `assets/cards.json` has 127 cards about 100 projects: 100 demos and 27 stories. 80 of them had no stars when collected on
25 December 2026. Demos are quoted from the projects' READMEs, some are shortened,
and they belong to their authors under the license named on each card (MIT or
Apache-2.0). The tools were not run, so the output is as their authors
documented it. The hooks were written with Claude.

Stories and facts come from the real commit history, read on the same day. Numbers may have
changed since then.

Is your project here and you want it changed or removed? Please open an issue.

## License

[MIT](LICENSE)
