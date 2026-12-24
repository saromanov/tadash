use crate::card::{Card, clean, valid_repo};
use crate::readme;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::sync::{Mutex, atomic::{AtomicUsize, Ordering}};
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
        let mut res = req.call().context("GitHub не отвечает")?;
        match res.status().as_u16() {
            200 => Ok(res.body_mut().read_json()?),
            403 | 429 => bail!("лимит запросов GitHub исчерпан: подождите минуту или задайте GITHUB_TOKEN"),
            404 => bail!("репозиторий не найден"),
            s => bail!("GitHub ответил {s}"),
        }
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Repo>> {
        let n = limit.clamp(1, 100).to_string();
        let q = [("q", query), ("sort", "updated"), ("per_page", &n)];
        Ok(self.api::<Found>("/search/repositories", &q)?.items)
    }

    pub fn repo(&self, name: &str) -> Result<Repo> {
        if !valid_repo(name) {
            bail!("нужен формат владелец/проект");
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
                s => bail!("README {repo}: ответ {s}"),
            }
        }
        Ok(None)
    }

    /// Лучшие карточки репозитория, не больше `max`.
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
            })
            .collect())
    }

    /// Загружает README в несколько потоков. Возвращает карточки и число ошибок.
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
