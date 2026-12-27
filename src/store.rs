use crate::card::Card;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const BUILTIN: &str = include_str!("../assets/cards.json");

const FRESH: &str = "fresh.json";
const MAX_FRESH: usize = 500;

#[derive(Default, Serialize, Deserialize, Clone, Debug)]
pub struct Pack {
    pub ids: Vec<String>,
    pub pos: usize,
}

#[derive(Default, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct State {
    /// In the order they were saved.
    pub saved: Vec<String>,
    pub hidden: BTreeSet<String>,
    /// Card id → when it was last shown. Bigger is later; old files hold days here.
    pub seen: BTreeMap<String, u64>,
    /// Language or topic → interest weight.
    pub interests: BTreeMap<String, f32>,
    pub pack: Pack,
    /// Repositories rejected during review.
    pub rejected: BTreeSet<String>,
}

impl State {
    pub fn signal(&mut self, card: &Card, weight: f32) {
        for tag in card.tags() {
            let w = self.interests.entry(tag).or_default();
            *w = (*w + weight).clamp(-10.0, 10.0);
        }
    }

    /// Remembers the order of showings even when several happen within a second.
    pub fn mark_seen(&mut self, id: &str) {
        let last = self.seen.values().max().map_or_default(|t| t + 1);
        self.seen.insert(id.to_string(), now().max(last));
    }

    pub fn toggle_saved(&mut self, card: &Card) -> bool {
        let id = card.id();
        if let Some(i) = self.saved.iter().position(|s| *s == id) {
            self.saved.remove(i);
            self.signal(card, -3.0);
            false
        } else {
            self.saved.push(id);
            self.signal(card, 3.0);
            true
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or_default(|d| d.as_secs())
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open() -> Result<Self> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|h| h.join(".local/share")))
            .context("home directory not found")?;
        let dir = base.join("tadash");
        std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
        Ok(Self { dir })
    }

    /// Hold this handle for the entire read-modify-write session.
    pub fn lock_writer(&self) -> Result<std::fs::File> {
        let lock = std::fs::File::options().create(true).truncate(false)
            .read(true).write(true).open(self.dir.join("writer.lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) => anyhow::bail!(
                "another tadash session is using {}. Close it or choose a different XDG_DATA_HOME",
                self.dir.display()
            ),
            Err(e) => Err(e.into()),
        }
    }

    /// A missing file gives the default. A broken file is an error, so that
    /// user data is never overwritten with an empty state.
    fn load<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        let path = self.dir.join(name);
        match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b)
                .with_context(|| format!("{} is corrupted", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    fn save<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        let (path, tmp) = (self.dir.join(name), self.dir.join(format!("{name}.tmp")));
        std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(&tmp, &path).with_context(|| format!("cannot write {}", path.display()))
    }

    pub fn state(&self) -> Result<State> {
        self.load("state.json")
    }
    pub fn save_state(&self, s: &State) -> Result<()> {
        self.save("state.json", s)
    }
    pub fn queue(&self) -> Result<Vec<Card>> {
        self.load("queue.json")
    }
    pub fn save_queue(&self, q: &[Card]) -> Result<()> {
        self.save("queue.json", &q)
    }

    /// Built-in cards plus the ones the user accepted and the ones the feed found.
    pub fn catalog(&self) -> Result<Vec<Card>> {
        self.with_own(serde_json::from_str(BUILTIN).context("built-in catalog")?)
    }

    /// Only the cards the user accepted and the ones the feed found.
    pub fn own(&self) -> Result<Vec<Card>> {
        self.with_own(vec![])
    }

    fn with_own(&self, mut cards: Vec<Card>) -> Result<Vec<Card>> {
        let mut ids: BTreeSet<String> = cards.iter().map(Card::id).collect();
        for file in ["cards.json", FRESH] {
            cards.extend(self.load::<Vec<Card>>(file)?.into_iter().filter(|c| ids.insert(c.id())));
        }
        Ok(cards)
    }

    /// Keeps the cards the feed found. Old ones go first, saved ones stay.
    pub fn add_fresh(&self, new: &[Card], st: &State) -> Result<()> {
        let mut all: Vec<Card> = self.load(FRESH)?;
        all.extend_from_slice(new);
        let mut extra = all.len().saturating_sub(MAX_FRESH);
        // Cards nobody has watched yet are the reserve, so they go last.
        for unwatched in [false, true] {
            all.retain(|c| {
                let id = c.id();
                let drop = extra > 0 && !st.saved.contains(&id) && (unwatched || st.seen.contains_key(&id));
                extra -= drop as usize;
                !drop
            });
        }
        self.save(FRESH, &all)
    }

    pub fn accept(&self, card: Card) -> Result<()> {
        let mut mine: Vec<Card> = self.load("cards.json")?;
        if !mine.iter().any(|c| c.id() == card.id()) {
            mine.push(card);
        }
        self.save("cards.json", &mine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{clean, is_cmd, valid_repo};

    #[test]
    fn builtin_catalog_is_sound() {
        let cards: Vec<Card> = serde_json::from_str(BUILTIN).unwrap();
        let ids: BTreeSet<_> = cards.iter().map(Card::id).collect();
        assert_eq!(ids.len(), cards.len());
        for c in &cards {
            assert!(valid_repo(&c.repo) && !c.hook.is_empty() && !c.license.is_empty(), "{}", c.repo);
            assert!(is_cmd(&c.demo[0]) && c.demo.iter().any(|l| !is_cmd(l)), "{}", c.repo);
            assert!(c.demo.iter().chain(&c.facts).all(|l| clean(l) == *l), "{}", c.repo);
            assert!(!c.hook.contains('?'), "{}", c.hook);
            assert!(c.is_story() || !c.facts.is_empty(), "{}", c.repo);
        }
    }

    #[test]
    fn watched_cards_go_first_and_saved_ones_stay() {
        let dir = std::env::temp_dir().join(format!("tadash-fresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = Store { dir: dir.clone() };
        let base: Card = serde_json::from_str::<Vec<Card>>(BUILTIN).unwrap().remove(0);
        let cards: Vec<Card> = (0..MAX_FRESH + 2)
            .map(|i| Card { repo: format!("o/p{i}"), ..base.clone() })
            .collect();
        let mut state = State { saved: vec![cards[0].id()], ..State::default() };
        state.mark_seen(&cards[0].id());
        state.mark_seen(&cards[5].id());
        st.add_fresh(&cards, &state).unwrap();
        let left: Vec<Card> = st.load(FRESH).unwrap();
        assert_eq!(left.len(), MAX_FRESH);
        // The saved card stays, the watched one goes first, then the oldest.
        let names: Vec<&str> = left.iter().take(5).map(|c| c.repo.as_str()).collect();
        assert_eq!(names, ["o/p0", "o/p2", "o/p3", "o/p4", "o/p6"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn broken_file_is_an_error_not_a_reset() {
        let dir = std::env::temp_dir().join(format!("tadash-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = Store { dir: dir.clone() };
        let mut s = State::default();
        s.saved.push("a/b#1".into());
        st.save_state(&s).unwrap();
        assert_eq!(st.state().unwrap().saved, s.saved);
        std::fs::write(dir.join("state.json"), "{oops").unwrap();
        assert!(st.state().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
