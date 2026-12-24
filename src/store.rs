use crate::card::Card;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const BUILTIN: &str = include_str!("../assets/cards.json");

#[derive(Default, Serialize, Deserialize, Clone, Debug)]
pub struct Pack {
    pub day: u64,
    pub ids: Vec<String>,
    pub pos: usize,
}

#[derive(Default, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct State {
    /// In the order they were saved.
    pub saved: Vec<String>,
    pub hidden: BTreeSet<String>,
    /// Card id → day it was last shown.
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

pub fn today() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400)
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

    /// Built-in cards plus the ones the user accepted.
    pub fn catalog(&self) -> Result<Vec<Card>> {
        let mut cards: Vec<Card> = serde_json::from_str(BUILTIN).context("built-in catalog")?;
        let mut ids: BTreeSet<String> = cards.iter().map(Card::id).collect();
        cards.extend(self.load::<Vec<Card>>("cards.json")?.into_iter().filter(|c| ids.insert(c.id())));
        Ok(cards)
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
            assert!(c.demo.iter().all(|l| clean(l) == *l), "{}", c.repo);
        }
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
