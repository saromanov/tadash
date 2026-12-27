# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- A live feed: new projects are found on GitHub in the background, and up to 100 unseen cards
  are kept on disk, so the next start is instant.
- Story cards told with `git log`: long pauses, projects written in a day, favourite weekdays,
  reverted commits and more.
- Facts about commits and contributors under each demo.
- A link to the project on every card.
- `tadash stats` shows how many loaded cards are waiting.

### Changed

- The feed never ends. When there is nothing new, it repeats the cards seen longest ago.
- Languages and topics are mixed; cards of one project or one author, tools for AI agents and stories of one kind
  are kept apart.
- The built-in cards are now played only by `tadash --offline`.
- Hooks are statements, not questions.
- Picking the next cards is about 11 times faster.
- Building from source needs Rust 1.99.

### Fixed

- `tadash add` takes a project the feed has already found, and says when there is nothing to add.

## [0.1.0] - 2026-12-25

The first release: a feed of 100 built-in cards, `collect`, `add` and `review` for making your own,
and builds for Linux, macOS (Intel) and Windows.

[Unreleased]: https://github.com/saromanov/tadash/compare/v0.1.0...main
[0.1.0]: https://github.com/saromanov/tadash/releases/tag/v0.1.0
