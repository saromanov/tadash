# How it works

```text
GitHub search ─→ README ─→ demo and score ─┐
                                           ├─→ card ─→ reserve on disk ─→ feed
             commits ─→ facts and stories ─┘
```

- `readme.rs` looks in a README for a command together with its output and scores it
  from 0 to 100. Setup steps, help screens and output of other tools are skipped.
  Short pipelines get a bonus. Placeholder arguments and repetitive output lower the score.
  No LLM and no API keys.
- `feed.rs` picks the next cards. It learns from what you save, open, replay, finish,
  skip and hide. Every fifth card ignores your interests.
  It mixes languages and keeps cards of one project or one author, tools for AI agents and stories of one
  kind apart.
  Up to every fourth card is a story: `git log` instead of the tool, because a project
  is not only what it does.
- `story.rs` looks for stories in the commits of found projects: a year of silence, a whole
  project written in three hours, a project that lives on Sundays, a commit called “it works!!!”. The commands are real:
  run them in the repository and you get the same output, until new commits arrive.
- `facts.rs` reads the commit history: how many people, the busiest day, the first commit.
- `github.rs` finds projects with no stars in the background, in three languages and topics
  at a time. A built-in demo plays during the first search when available.
  After that Tadash keeps up to 100 cards you have not seen in `fresh.json`, so the
  next start is instant. **Nobody reviews these cards**, and they say so. If the search
  fails or finds nothing new, the feed repeats the cards you saw longest ago.
- `ui.rs` plays the demo, `store.rs` keeps everything on your machine in
  `$XDG_DATA_HOME/tadash` (usually `~/.local/share/tadash`). There is no telemetry.


## Limits

GitHub allows 60 requests an hour without a token. They go to commit histories, so after a while
new cards come without facts and stories. With `GITHUB_TOKEN` set the limit is 5000 an hour.
A token without any permissions is enough: Tadash only reads public data.
