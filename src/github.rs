use crate::card::{Card, clean, owner, shorten, statement, valid_repo};
use crate::facts::{Commit, facts};
use crate::readme;
use crate::story::story;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc::Sender};
use std::time::Duration;
use ureq::Agent;

#[derive(Deserialize)]
pub struct Repo {
    pub full_name: String,
    description: Option<String>,
    language: Option<String>,
    #[serde(default)]
    topics: Vec<String>,
    license: Option<License>,
    stargazers_count: u64,
}
#[derive(Deserialize)]
struct License {
    spdx_id: Option<String>,
}
#[derive(Deserialize)]
struct Found {
    items: Vec<Repo>,
}

#[derive(Deserialize)]
struct CommitItem {
    commit: CommitData,
}
#[derive(Deserialize)]
struct CommitData {
    message: String,
    author: Option<Author>,
}
#[derive(Deserialize)]
struct Author {
    name: String,
    date: String,
}

/// Cards below this score are fine for a review, but not for the feed.
const GOOD: u8 = 75;
/// How many cards one search may give.
const BATCH: usize = 20;
/// How many projects of one author go before the projects of others.
const PER_OWNER: usize = 2;
const THREADS: usize = 12;
pub const LIMIT: &str = "GitHub rate limit reached: wait a minute or set GITHUB_TOKEN";

/// One project from each list in turn, without repeats. An error only if every search has failed.
fn mix(found: Vec<Result<Vec<Repo>>>) -> Result<Vec<Repo>> {
    let (mut lists, mut error) = (Vec::new(), None);
    for f in found {
        match f {
            Ok(l) => lists.push(l.into_iter()),
            Err(e) => error = Some(e),
        }
    }
    if let (true, Some(e)) = (lists.is_empty(), error) {
        return Err(e);
    }
    let (mut out, mut names) = (Vec::new(), BTreeSet::new());
    loop {
        let row: Vec<Repo> = lists.iter_mut().filter_map(Iterator::next).collect();
        if row.is_empty() {
            return Ok(out);
        }
        out.extend(row.into_iter().filter(|r| names.insert(r.full_name.clone())));
    }
}

/// Moves the projects of authors who have many of them to the end. None are dropped:
/// in a rare language there may be nothing else.
fn spread(repos: Vec<Repo>) -> Vec<Repo> {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let (mut out, extra): (Vec<Repo>, Vec<Repo>) = repos.into_iter().partition(|r| {
        let n = count.entry(owner(&r.full_name).to_string()).or_default();
        *n += 1;
        *n <= PER_OWNER
    });
    out.extend(extra);
    out
}

pub struct GitHub {
    agent: Agent,
    token: Option<String>,
}

impl GitHub {
    pub fn new() -> Self {
        let agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        let token = std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty());
        Self { agent, token }
    }

    fn api<T: serde::de::DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T> {
        let mut req = self
            .agent
            .get(format!("https://api.github.com{path}"))
            .header("User-Agent", "tadash-tui")
            .header("Accept", "application/vnd.github+json");
        for (k, v) in query {
            req = req.query(k, v);
        }
        if let Some(t) = &self.token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        let mut res = req.call().context("GitHub is not responding")?;
        match res.status().as_u16() {
            200 => Ok(res.body_mut().read_json()?),
            403 | 429 => bail!(LIMIT),
            404 => bail!("repository not found"),
            s => bail!("GitHub returned {s}"),
        }
    }

    pub fn search(&self, query: &str, limit: usize, page: usize) -> Result<Vec<Repo>> {
        let (n, page) = (limit.clamp(1, 100).to_string(), page.to_string());
        let q = [("q", query), ("sort", "updated"), ("per_page", &n), ("page", &page)];
        Ok(self.api::<Found>("/search/repositories", &q)?.items)
    }

    pub fn repo(&self, name: &str) -> Result<Repo> {
        if !valid_repo(name) {
            bail!("expected owner/project");
        }
        self.api(&format!("/repos/{name}"), &[])
    }

    fn readme(&self, repo: &str) -> Result<Option<String>> {
        for file in ["README.md", "readme.md", "Readme.md"] {
            let url = format!("https://raw.githubusercontent.com/{repo}/HEAD/{file}");
            let mut res = self.agent.get(url).header("User-Agent", "tadash-tui").call()?;
            match res.status().as_u16() {
                200 => return Ok(Some(res.body_mut().read_to_string()?)),
                404 => {}
                s => bail!("README of {repo}: status {s}"),
            }
        }
        Ok(None)
    }

    /// The latest commits, at most 100, from new to old, and whether that is all of them.
    fn commits(&self, repo: &str) -> Result<(Vec<Commit>, bool)> {
        let list: Vec<CommitItem> = self.api(&format!("/repos/{repo}/commits"), &[("per_page", "100")])?;
        let complete = list.len() < 100;
        let log = list
            .into_iter()
            .filter_map(|c| {
                let a = c.commit.author?;
                Commit::new(a.name, &a.date, &c.commit.message, 0)
            })
            .collect();
        Ok((log, complete))
    }

    /// Finds new cards for the feed and sends each one as soon as it is ready:
    /// projects with no stars, a license and a good demo. If the commits of a project
    /// tell a story, it gets a card of its own. `what` holds pairs of a language and a topic;
    /// their projects come mixed.
    pub fn fresh(
        &self, what: &[(String, &str)], page: usize, skip: &BTreeSet<String>, tx: &Sender<Result<Card>>,
    ) -> Result<()> {
        let found: Vec<Result<Vec<Repo>>> = std::thread::scope(|s| {
            let searches: Vec<_> = what.iter().map(|(lang, topic)| {
                let q = format!("topic:{topic} language:{lang} stars:0 archived:false fork:false");
                s.spawn(move || self.search(&q, 100, page))
            }).collect();
            searches.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let mut repos = mix(found)?;
        repos.retain(|r| !skip.contains(&r.full_name));
        let repos = spread(repos);
        // Stories go last, so that a project does not come twice in a row.
        let stories = Mutex::new(Vec::new());
        let (next, sent, limited) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicBool::new(false));
        std::thread::scope(|s| {
            for _ in 0..THREADS {
                s.spawn(|| {
                    while sent.load(Ordering::Relaxed) < BATCH
                        && let Some(r) = repos.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let Some(mut c) = self.cards(r, 1).ok().and_then(|c| c.into_iter().next()) else { continue };
                        // Nobody will fix a hook taken out of context, so the description goes first.
                        let hook = [&c.about, &c.hook].into_iter().filter_map(|s| statement(s))
                            .find(|s| s.chars().count() >= 15);
                        let Some(hook) = hook else { continue };
                        if c.quality < GOOD || c.license.is_empty() || sent.fetch_add(1, Ordering::Relaxed) >= BATCH {
                            continue;
                        }
                        (c.hook, c.fresh) = (shorten(&hook, 90), true);
                        // A card without facts is still a good card. Once the limit is reached, stop asking.
                        if !limited.load(Ordering::Relaxed) {
                            match self.commits(&c.repo) {
                                Ok((log, complete)) => {
                                    c.facts = facts(&log, complete);
                                    if let Some(s) = story(&c.repo, &log, complete) {
                                        let mut topics = c.topics.clone();
                                        topics.extend(["story".into(), format!("{} story", s.kind)]);
                                        // The story is the fact here, so nothing is repeated below it.
                                        let card = Card { hook: s.hook, demo: s.demo, topics, facts: vec![], ..c.clone() };
                                        stories.lock().unwrap().push(card);
                                    }
                                }
                                Err(e) if e.to_string() == LIMIT => limited.store(true, Ordering::Relaxed),
                                Err(_) => {}
                            }
                        }
                        if tx.send(Ok(c)).is_err() {
                            return;
                        }
                    }
                });
            }
        });
        for card in stories.into_inner().unwrap() {
            drop(tx.send(Ok(card)));
        }
        Ok(())
    }

    /// The best cards of a repository, at most `max`.
    pub fn cards(&self, r: &Repo, max: usize) -> Result<Vec<Card>> {
        if !valid_repo(&r.full_name) {
            return Ok(vec![]);
        }
        let Some(md) = self.readme(&r.full_name)? else { return Ok(vec![]) };
        let about = clean(r.description.as_deref().unwrap_or("").trim());
        Ok(readme::demos(&md, &r.full_name, &about)
            .into_iter()
            .take(max)
            .map(|d| Card {
                repo: r.full_name.clone(),
                hook: d.hook,
                demo: d.lines,
                about: about.clone(),
                lang: clean(r.language.as_deref().unwrap_or("")),
                topics: r.topics.iter().map(|t| clean(t)).collect(),
                license: r.license.as_ref().and_then(|l| l.spdx_id.clone())
                    .filter(|l| l != "NOASSERTION").map(|l| clean(&l)).unwrap_or_default(),
                known: r.stargazers_count >= 1000,
                quality: d.quality,
                facts: vec![],
                fresh: false,
            })
            .collect())
    }

    /// Downloads READMEs on several threads. Returns the cards and the error count.
    pub fn cards_for(&self, repos: &[Repo], max: usize) -> (Vec<Card>, usize) {
        let (next, errors) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let out = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    while let Some(r) = repos.get(next.fetch_add(1, Ordering::Relaxed)) {
                        match self.cards(r, max) {
                            Ok(c) => out.lock().unwrap().extend(c),
                            Err(_) => {
                                errors.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                });
            }
        });
        let mut cards = out.into_inner().unwrap();
        cards.sort_by(|a: &Card, b| b.quality.cmp(&a.quality).then_with(|| a.repo.cmp(&b.repo)));
        (cards, errors.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_are_mixed() {
        let list = |names: &[&str]| -> Result<Vec<Repo>> {
            Ok(names.iter().map(|n| Repo {
                full_name: n.to_string(), description: None, language: None, topics: vec![],
                license: None, stargazers_count: 0,
            }).collect())
        };
        let names = |found| -> Vec<String> { mix(found).unwrap().into_iter().map(|r| r.full_name).collect() };
        let fail = || Err(anyhow::anyhow!("no network"));
        assert_eq!(names(vec![list(&["a/1", "a/2", "a/3"]), fail(), list(&["b/1", "a/2"])]), ["a/1", "b/1", "a/2", "a/3"]);
        assert!(mix(vec![fail(), fail()]).is_err());
    }

    #[test]
    fn busy_authors_go_last() {
        let repos = ["a/1", "a/2", "a/3", "b/1", "a/4", "c/1"].map(|n| Repo {
            full_name: n.to_string(), description: None, language: None, topics: vec![],
            license: None, stargazers_count: 0,
        });
        let names: Vec<String> = spread(repos.into()).into_iter().map(|r| r.full_name).collect();
        assert_eq!(names, ["a/1", "a/2", "b/1", "c/1", "a/3", "a/4"]);
    }
}
