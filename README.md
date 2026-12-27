<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/saromanov/tadash/main/assets/logo-dark.svg">
  <img alt="Tadash" src="https://raw.githubusercontent.com/saromanov/tadash/main/assets/logo-light.svg" width="380">
</picture>

**An endless feed of small open source projects, right in your terminal**

[![CI](https://github.com/saromanov/tadash/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/saromanov/tadash/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/saromanov/tadash?color=2BB3C0)](https://github.com/saromanov/tadash/releases/latest)
[![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-2BB3C0)](https://github.com/saromanov/tadash/blob/main/Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-2BB3C0)](https://github.com/saromanov/tadash/blob/main/LICENSE)

[Install](#install) •
[Usage](#usage) •
[How it works](#how-it-works) •
[Privacy](#privacy-and-safety) •
[Contributing](#contributing)

<img alt="Tadash plays three cards: a tool that undoes rm -rf, a funny commit message and a guitar chord finder" src="https://raw.githubusercontent.com/saromanov/tadash/main/assets/demo.gif" width="820">

<sub>Real projects with no stars, found by the feed itself</sub>

</div>

**Ta-da + sh.** A command types itself out with its output. Then you learn what the project is
about and a thing or two about the people and commits behind it. Like it? Save it. If not, go on
to the next one: Tadash finds new projects on GitHub while you watch.

## Why

Good small projects are hard to notice on GitHub, because search and trending pages favour stars.
Tadash never shows stars and does not rank by them.

- **You see the tool at work first.** Every demo is a command with its output, quoted from the project's README.
- **It never ends.** New projects load in the background, and the next start is instant.
- **Not only code.** Some cards tell a story from `git log`: 2688 days of silence, a project that
  lives on Sundays, a commit called “it works!!!”.
- **It learns what you like**, on your machine only. Every fifth card ignores your interests.
- **Variety.** Languages and topics are mixed, and similar cards are kept apart.
- **One small binary.** No account, no API key, no LLM, no telemetry.

## Install

**From [crates.io](https://crates.io/crates/tadash)** with Rust 1.99 or newer:

```sh
cargo install tadash --locked
```

**From the latest GitHub sources:**

```sh
cargo install --locked --git https://github.com/saromanov/tadash
```

**Ready-made builds:**

| System | Download |
|---|---|
| Linux x86_64 | [tadash-x86_64-unknown-linux-musl.tar.gz](https://github.com/saromanov/tadash/releases/latest/download/tadash-x86_64-unknown-linux-musl.tar.gz) |
| Linux ARM64 | [tadash-aarch64-unknown-linux-musl.tar.gz](https://github.com/saromanov/tadash/releases/latest/download/tadash-aarch64-unknown-linux-musl.tar.gz) |
| macOS Intel | [tadash-x86_64-apple-darwin.tar.gz](https://github.com/saromanov/tadash/releases/latest/download/tadash-x86_64-apple-darwin.tar.gz) |
| Windows x86_64 | [tadash-x86_64-pc-windows-msvc.zip](https://github.com/saromanov/tadash/releases/latest/download/tadash-x86_64-pc-windows-msvc.zip) |
| macOS Apple silicon | build from source for now |

<details>
<summary>Install a build with one command</summary>

Linux x86_64:

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/saromanov/tadash/releases/latest/download/tadash-x86_64-unknown-linux-musl.tar.gz | tar -xz -C ~/.local/bin tadash
```

macOS Intel:

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/saromanov/tadash/releases/latest/download/tadash-x86_64-apple-darwin.tar.gz | tar -xz -C ~/.local/bin tadash
```

Make sure `~/.local/bin` is in your `PATH`. `SHA256SUMS` is on the
[releases page](https://github.com/saromanov/tadash/releases/latest). The macOS and Windows builds
are not signed, so the system may warn you if you download them with a browser.

</details>

## Usage

```sh
tadash               # the feed; it goes on from where you left it
tadash --lang rust   # only projects in one language
tadash --offline     # no network: the built-in cards and the ones already loaded
tadash saved         # list saved projects
tadash stats         # your interests and the number of cards
```

| Key | Action | Key | Action |
|---|---|---|---|
| <kbd>↓</kbd> <kbd>j</kbd> | next card | <kbd>x</kbd> | not for me |
| <kbd>↑</kbd> <kbd>k</kbd> | previous card | <kbd>o</kbd> | open on GitHub |
| <kbd>space</kbd> | pause | <kbd>Tab</kbd> | saved projects |
| <kbd>Enter</kbd> | reveal demo and facts | <kbd>u</kbd> | undo a hide immediately |
| <kbd>PgUp</kbd> / <kbd>PgDn</kbd> | scroll demo output | <kbd>Esc</kbd> | back from saved |
| <kbd>r</kbd> | replay | <kbd>?</kbd> | help |
| <kbd>s</kbd> | save | <kbd>q</kbd> | quit |

On a fresh profile, a built-in demo plays while GitHub results load. If a language has no
matching built-in demo, the feed waits for a match. Switching to saved projects and back
preserves your playback position and pause.

Only one session can edit a profile at a time. You can still run `tadash saved` and
`tadash stats` while browsing. The `add` and `collect` commands require network access
and reject `--offline`.

<details>
<summary>Make your own cards</summary>

| Command | What it does |
|---|---|
| `tadash add owner/project` | make candidate cards from one repository |
| `tadash collect --lang Go --limit 100` | find projects with no stars and make candidate cards |
| `tadash collect --lang Go --known` | the same for well-known projects (1000+ stars) |
| `tadash review` | <kbd>y</kbd> accept, <kbd>n</kbd> reject, <kbd>e</kbd> rewrite the hook |

</details>

## How it works

1. **Search.** Tadash looks for projects with no stars, in three languages and topics at a time.
2. **Read.** It finds a command with its output in the README and scores it from 0 to 100. Setup steps
   and help screens are skipped.
3. **Look into the history.** Commits give facts, and sometimes a story. The `git log` commands on
   the cards are real: you can run them yourself.
4. **Pick.** The feed chooses the next card from up to 100 waiting ones.

Set `GITHUB_TOKEN` if you hit the GitHub rate limit; without it many cards have no facts.
More in [How it works](https://github.com/saromanov/tadash/blob/main/docs/how-it-works.md) and [The built-in catalog](https://github.com/saromanov/tadash/blob/main/docs/catalog.md).

## Privacy and safety

- Everything stays on your machine, in `$XDG_DATA_HOME/tadash` (usually `~/.local/share/tadash`).
- The network is used only to read public data from GitHub. `tadash --offline` keeps the feed off it.
- Tadash never runs code from the projects it shows and strips control characters from their text.
- **Nobody reviews the cards the feed finds**, and they say so. Look at a project before you install it.

## Contributing

Ideas, bug reports and pull requests are welcome: see [CONTRIBUTING.md](https://github.com/saromanov/tadash/blob/main/CONTRIBUTING.md).
Changes are listed in [CHANGELOG.md](https://github.com/saromanov/tadash/blob/main/CHANGELOG.md).

Is your project here and you want its card changed or removed?
[Open an issue](https://github.com/saromanov/tadash/issues/new?template=card.yml).

## License

[MIT](https://github.com/saromanov/tadash/blob/main/LICENSE). Demos belong to their authors, under the license named on each card.
Built with [Ratatui](https://ratatui.rs).
