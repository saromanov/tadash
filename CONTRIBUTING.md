# Contributing

Thank you for helping Tadash! Bug reports, ideas and pull requests are welcome.
For a bigger change, please open an issue first, so that we can agree on the idea.

## Build and test

You need Rust 1.99 or newer.

```sh
cargo run                                      # the live feed
cargo run -- --offline                         # the built-in cards, no network
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

Tadash keeps its data in `$XDG_DATA_HOME/tadash`. To leave your own feed alone, use another folder:

```sh
XDG_DATA_HOME=/tmp/tadash-dev cargo run
```

## Where things are

| File | What it does |
|---|---|
| `src/github.rs` | searches GitHub and builds cards |
| `src/readme.rs` | finds demos in a README and scores them |
| `src/facts.rs`, `src/story.rs` | facts and stories from commits |
| `src/feed.rs` | picks the next cards |
| `src/ui.rs` | the terminal interface |
| `src/store.rs` | files on disk |
| `assets/cards.json` | the built-in cards |

[How it works](docs/how-it-works.md) has the details.

## A few rules

- Tadash never runs code from the projects it shows.
- Text from other people goes through `card::clean` before it reaches the terminal.
- The output on a story card must be exactly what the command on it prints.
- No telemetry, no stars on cards, no ranking by stars.
- Code, comments and commit messages are in English.
