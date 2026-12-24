use serde::{Deserialize, Serialize};

/// Одна карточка ленты. `demo` — строки терминала, команды начинаются с "$ ".
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Card {
    pub repo: String,
    pub hook: String,
    pub demo: Vec<String>,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub license: String,
    /// Известный проект. Влияет только на баланс ленты и не показывается зрителю.
    #[serde(default)]
    pub known: bool,
    /// Оценка демонстрации 0–100.
    #[serde(default)]
    pub quality: u8,
}

impl Card {
    pub fn id(&self) -> String {
        let cmd = self.demo.iter().find(|l| is_cmd(l)).map_or("", |s| s);
        format!("{}#{:08x}", self.repo, hash(cmd) as u32)
    }

    pub fn url(&self) -> String {
        format!("https://github.com/{}", self.repo)
    }

    /// Признаки, по которым копятся интересы.
    pub fn tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        for t in std::iter::once(&self.lang).chain(&self.topics) {
            let t = t.to_lowercase();
            // cli есть почти у всех карточек и ничего не говорит об интересах.
            if !t.is_empty() && t != "cli" && !tags.contains(&t) {
                tags.push(t);
            }
        }
        tags
    }
}

pub fn is_cmd(line: &str) -> bool {
    line.starts_with("$ ")
}

/// FNV-1a: одинаков между запусками, в отличие от стандартного хешера.
pub fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

/// Чужой текст не должен управлять терминалом: убираем ESC и прочие
/// управляющие символы, а также невидимые и меняющие направление письма.
pub fn clean(s: &str) -> String {
    s.replace('\t', "    ")
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(*c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                    | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
        .collect()
}

pub fn valid_repo(s: &str) -> bool {
    let ok = |p: &str| {
        !p.is_empty()
            && !p.starts_with('.')
            && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    s.split_once('/').is_some_and(|(o, n)| ok(o) && ok(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_removes_terminal_control() {
        assert_eq!(clean("a\x1b[2Jb\u{202e}c\x07\u{9b}"), "a[2Jbc");
        assert_eq!(clean("привет\t✓"), "привет    ✓");
    }

    #[test]
    fn repo_names() {
        assert!(valid_repo("kinbiko/kokodoko"));
        for bad in ["x", "a/b/c", "a/", "--x/../y", "a/b;rm", "../b"] {
            assert!(!valid_repo(bad), "{bad}");
        }
    }
}
