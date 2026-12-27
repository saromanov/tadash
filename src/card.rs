use serde::{Deserialize, Serialize};

/// A feed card. `demo` holds terminal lines; commands start with "$ ".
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
    /// A well-known project. Only used to balance the feed, never shown to the viewer.
    #[serde(default)]
    pub known: bool,
    /// Demo score, 0–100.
    #[serde(default)]
    pub quality: u8,
    /// Facts about the repository, its commits and contributors.
    #[serde(default)]
    pub facts: Vec<String>,
    /// Found by the feed itself; nobody has reviewed this card.
    #[serde(default)]
    pub fresh: bool,
}

impl Card {
    pub fn id(&self) -> String {
        let cmd = self.demo.iter().find(|l| is_cmd(l)).map_or("", |s| s);
        format!("{}#{:08x}", self.repo, hash(cmd) as u32)
    }

    pub fn owner(&self) -> &str {
        owner(&self.repo)
    }

    pub fn url(&self) -> String {
        format!("https://github.com/{}", self.repo)
    }

    /// A story card shows the history of a project instead of what it does.
    pub fn is_story(&self) -> bool {
        self.topics.iter().any(|t| t == "story")
    }

    /// What the story is about, for stories found by the feed.
    pub fn story_kind(&self) -> Option<&str> {
        self.topics.iter().find_map(|t| t.strip_suffix(" story"))
    }

    /// Every third new project is a tool for AI agents, so the feed keeps them apart.
    pub fn is_ai(&self) -> bool {
        const WORDS: [&str; 11] =
            ["ai", "agent", "agents", "llm", "llms", "mcp", "claude", "codex", "gpt", "copilot", "prompt"];
        std::iter::once(&self.about).chain(&self.topics).any(|s| {
            s.split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.iter().any(|x| w.eq_ignore_ascii_case(x)))
        })
    }

    /// Tags that interests are built from.
    pub fn tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        for t in std::iter::once(&self.lang).chain(&self.topics) {
            let t = t.to_lowercase();
            // Almost every card has the cli topic, so it says nothing about interests.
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

/// FNV-1a: stable between runs, unlike the standard hasher.
pub fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

/// Third-party text must not control the terminal: drop ESC and other control
/// characters, as well as invisible and direction-changing ones.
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

/// The first sentence that is not a question, without the final dot.
pub fn statement(s: &str) -> Option<String> {
    s.split_inclusive(['.', '!', '?'])
        .fold(Vec::<String>::new(), |mut v, part| {
            // "v1.2" and "node.js" are not sentence ends.
            match v.last_mut() {
                Some(l) if !part.starts_with(' ') => l.push_str(part),
                _ => v.push(part.to_string()),
            }
            v
        })
        .iter()
        .map(|l| l.trim().trim_end_matches(['.', ':']).to_string())
        .find(|l| !l.is_empty() && !l.contains('?'))
}

/// Shortens a long line at a word boundary.
pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", cut[..end].trim_end_matches([',', ';', ':', '-', '–', '—', ' ']))
}

/// The account a repository belongs to.
pub fn owner(repo: &str) -> &str {
    repo.split('/').next().unwrap_or(repo)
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
        assert_eq!(clean("naïve\t✓"), "naïve    ✓");
    }

    #[test]
    fn statements() {
        assert_eq!(statement("Lost a file? node.js undo. Fast.").as_deref(), Some("node.js undo"));
        assert_eq!(statement("What is this?"), None);
        assert_eq!(statement(""), None);
    }

    #[test]
    fn long_lines_end_at_a_word() {
        assert_eq!(shorten("check, test, generate", 14), "check, test…");
        assert_eq!(shorten("short", 14), "short");
    }

    #[test]
    fn ai_projects() {
        let card = |about: &str, topic: &str| -> Card {
            serde_json::from_value(serde_json::json!({
                "repo": "a/b", "hook": "", "demo": [], "about": about, "topics": [topic],
            })).unwrap()
        };
        assert!(card("Memory for AI agents", "").is_ai() && card("", "claude-code").is_ai());
        assert!(!card("Maintain a mail server", "email").is_ai());
    }

    #[test]
    fn repo_names() {
        assert!(valid_repo("kinbiko/kokodoko"));
        for bad in ["x", "a/b/c", "a/", "--x/../y", "a/b;rm", "../b"] {
            assert!(!valid_repo(bad), "{bad}");
        }
    }
}
