//! Finds a story in a commit history and tells it with git commands.
//! The output on a card is what the same command prints in the repository.
use crate::card::hash;
use crate::facts::Commit;
use std::collections::{BTreeMap, BTreeSet};

pub struct Story {
    /// Stories of one kind are kept apart in the feed.
    pub kind: &'static str,
    pub hook: String,
    pub demo: Vec<String>,
}

const DAY: i64 = 86400;
/// Words that rarely get into a commit message on a calm day.
const WORDS: [&str; 10] = [
    "it works", "please work", "finally", "oops", "wtf", "argh", "ugh", "sorry", "yolo", "i hate",
];

/// The most unusual story, if there is one. Commits go from new to old, as in `git log`.
/// When `complete` is false, these are only the latest ones.
pub fn story(repo: &str, commits: &[Commit], complete: bool) -> Option<Story> {
    let log = Log { commits, complete, repo: repo.to_lowercase(), pick: hash(repo) as usize };
    log.words()
        .or_else(|| log.gap())
        .or_else(|| log.old())
        .or_else(|| log.people())
        .or_else(|| log.reverts())
        .or_else(|| log.weekday())
        .or_else(|| log.repeated())
        .or_else(|| log.long_title())
        .or_else(|| log.fixes())
        .or_else(|| log.sprint())
        .or_else(|| log.busy_day())
}

struct Log<'a> {
    commits: &'a [Commit],
    complete: bool,
    repo: String,
    /// Chooses the wording, so that stories do not all sound alike.
    pick: usize,
}

impl Log<'_> {
    /// `git log`, limited to the commits that are known.
    fn git(&self, options: &str) -> String {
        let limit = if self.complete { String::new() } else { format!(" -{}", self.commits.len()) };
        format!("git log{limit} {options}")
    }

    /// Lines of `git log --format='%ad  %s'`. GitHub gives the time in UTC.
    fn dated(&self) -> Vec<String> {
        self.commits.iter().map(|c| format!("{}  {}", c.day, c.title)).collect()
    }

    fn say(&self, variants: &[String]) -> String {
        variants[self.pick % variants.len()].clone()
    }

    fn words(&self) -> Option<Story> {
        let good = |t: &str| t.chars().count() <= 60 && !t.contains('?');
        // "oops" means nothing in a project that is called oopsy.
        let (word, title) = WORDS.iter().filter(|w| !self.repo.contains(**w)).find_map(|w| {
            let c = self.commits.iter().find(|c| has_word(&c.title, w) && good(&c.title))?;
            Some((*w, c.title.clone()))
        })?;
        let found = self.dated().into_iter().filter(|l| has_word(l, word)).take(5);
        let cmd = self.git("--date=short-local --format='%ad  %s'");
        Some(Story {
            kind: "words",
            hook: self.say(&[
                format!("“{title}” is a real commit message here"),
                format!("Somebody described a commit as “{title}”"),
            ]),
            demo: demo(format!("TZ=UTC {cmd} | grep -iw '{word}' | head -5"), found),
        })
    }

    /// Half a year or more without a single commit. An old commit that was merged late
    /// looks like a pause too, so all dates are needed and the order must be right.
    fn gap(&self) -> Option<Story> {
        if !self.complete || !self.commits.is_sorted_by(|a, b| a.at >= b.at) {
            return None;
        }
        let (i, days) = (1..)
            .zip(self.commits.array_windows())
            .map(|(i, [new, old])| (i, (new.at - old.at) / DAY))
            .max_by_key(|(_, d)| *d)
            .filter(|(_, d)| *d >= 180)?;
        // Lines after the last commit before the pause, from old to new.
        let from = &self.commits[i].day;
        let mut lines = self.dated();
        lines.reverse();
        let first = lines.iter().position(|l| l.starts_with(from.as_str()))?;
        let last = lines.iter().rposition(|l| l.starts_with(from.as_str()))?;
        let same_day = last - first + 1;
        if same_day > 4 || last + 1 >= lines.len() {
            return None;
        }
        let cmd = self.git("--reverse --date=short-local --format='%ad  %s'");
        Some(Story {
            kind: "pause",
            hook: self.say(&[
                format!("Nobody touched this project for {days} days, then the work went on"),
                format!("{days} days of silence between two commits"),
                format!("This project slept for {days} days and woke up"),
            ]),
            demo: demo(
                format!("TZ=UTC {cmd} | grep -A3 '^{from}'"),
                lines.into_iter().skip(first).take(same_day + 3),
            ),
        })
    }

    /// Work that has been going on for five years or more.
    fn old(&self) -> Option<Story> {
        let (last, first) = (self.commits.first()?, self.commits.last()?);
        let years = (last.at - first.at) / (365 * DAY);
        if !self.complete || years < 5 {
            return None;
        }
        let year = first.day.get(..4)?;
        let cmd = self.git("--reverse --date=short-local --format='%ad  %s'");
        Some(Story {
            kind: "old project",
            hook: self.say(&[
                format!("It began in {year}, and the commits still come"),
                format!("A small project with {years} years of history"),
            ]),
            demo: demo(format!("TZ=UTC {cmd} | head -5"), self.dated().into_iter().rev().take(5)),
        })
    }

    fn people(&self) -> Option<Story> {
        let names: BTreeSet<&str> = self.commits.iter().map(|c| c.author.as_str()).collect();
        if names.len() < 8 || names.iter().any(|n| n.ends_with("[bot]")) {
            return None;
        }
        let n = names.len();
        Some(Story {
            kind: "crowd",
            hook: if self.complete {
                format!("{n} different names in the history of a project few have heard of")
            } else {
                format!("{n} different names in the latest {} commits", self.commits.len())
            },
            demo: demo(format!("{} | sort -u | wc -l", self.git("--format=%an")), [n.to_string()].into_iter()),
        })
    }

    fn repeated(&self) -> Option<Story> {
        let top = ranked(self.commits.iter().map(|c| c.title.as_str()));
        let (title, n) = top.first()?;
        let fits = (1..=40).contains(&title.chars().count()) && !title.contains('?');
        let routine = ["merge ", "bump ", "chore(deps"].iter().any(|p| title.to_lowercase().starts_with(p));
        if *n < 5 || !fits || routine {
            return None;
        }
        let of = if self.complete { "" } else { "latest " };
        let all = self.commits.len();
        Some(Story {
            kind: "repeats",
            hook: self.say(&[
                format!("{n} of the {of}{all} commits here say the same thing: “{title}”"),
                format!("“{title}”, and so {n} times out of the {of}{all} commits"),
            ]),
            demo: counted(self.git("--format=%s"), &top)?,
        })
    }

    fn reverts(&self) -> Option<Story> {
        let lines: Vec<&str> = self.commits.iter().map(|c| c.title.as_str()).filter(|t| t.starts_with("Revert ")).collect();
        let n = lines.len();
        if n < 2 {
            return None;
        }
        Some(Story {
            kind: "second thoughts",
            hook: self.say(&[
                format!("Somebody changed their mind here {n} times"),
                format!("{n} steps back on the way forward"),
            ]),
            demo: demo(
                format!("{} | grep '^Revert ' | head -5", self.git("--format=%s")),
                lines.into_iter().take(5).map(String::from),
            ),
        })
    }

    /// Most of the work on one day of the week, in at least three different weeks.
    fn weekday(&self) -> Option<Story> {
        const NAMES: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
        // 1 January 1970 was a Thursday.
        let name = |c: &Commit| NAMES[c.at.div_euclid(DAY).rem_euclid(7) as usize];
        let top = ranked(self.commits.iter().map(name));
        let (day, n) = *top.first()?;
        let weeks: BTreeSet<i64> = self.commits.iter().filter(|c| name(c) == day).map(|c| c.at.div_euclid(7 * DAY)).collect();
        let all = self.commits.len();
        if all < 12 || n * 2 < all || weeks.len() < 3 {
            return None;
        }
        let of = if self.complete { "" } else { "latest " };
        Some(Story {
            kind: "weekday",
            hook: self.say(&[
                format!("This project lives on {day}s: {n} of the {of}{all} commits"),
                format!("{n} of the {of}{all} commits were made on a {day}"),
            ]),
            demo: counted(format!("LC_ALL=C TZ=UTC {}", self.git("--date=format-local:%A --format=%ad")), &top)?,
        })
    }

    /// `awk` may count bytes, so only plain ASCII titles are compared.
    fn long_title(&self) -> Option<Story> {
        if !self.commits.iter().all(|c| c.title.is_ascii()) {
            return None;
        }
        let max = self.commits.iter().map(|c| c.title.len()).max().filter(|n| *n >= 140)?;
        let mut longest = self.commits.iter().filter(|c| c.title.len() == max);
        let title = &longest.next()?.title;
        if longest.next().is_some() {
            return None;
        }
        Some(Story {
            kind: "long title",
            hook: self.say(&[
                format!("One commit title here is {max} characters long"),
                format!("Somebody needed {max} characters for the title of a commit"),
            ]),
            demo: demo(
                format!("{} | awk '{{ print length, $0 }}' | sort -rn | head -1", self.git("--format=%s")),
                [format!("{max} {title}")].into_iter(),
            ),
        })
    }

    fn fixes(&self) -> Option<Story> {
        let n = self.commits.iter().filter(|c| c.title.to_lowercase().starts_with("fix")).count();
        let all = self.commits.len();
        if n < 6 || n * 3 < all {
            return None;
        }
        let of = if self.complete { "" } else { "latest " };
        Some(Story {
            kind: "fixes",
            hook: self.say(&[
                format!("{n} of the {of}{all} commits begin with the word “fix”"),
                format!("Build, fix, repeat: {n} fixes in the {of}{all} commits"),
            ]),
            demo: demo(format!("{} | grep -ic '^fix'", self.git("--format=%s")), [n.to_string()].into_iter()),
        })
    }

    /// The whole project so far in less than a day.
    fn sprint(&self) -> Option<Story> {
        let n = self.commits.len();
        let (min, max) = (self.commits.iter().map(|c| c.at).min()?, self.commits.iter().map(|c| c.at).max()?);
        let minutes = (max - min) / 60;
        if !self.complete || n < 6 || !(30..24 * 60).contains(&minutes) {
            return None;
        }
        let time = match minutes {
            ..=119 => format!("{minutes} minutes"),
            _ => format!("{} hours", (minutes + 30) / 60),
        };
        let cmd = self.git("--reverse --date=format-local:%H:%M --format='%ad  %s'");
        let lines = self.commits.iter().rev().take(6)
            .map(|c| format!("{:02}:{:02}  {}", c.at.rem_euclid(DAY) / 3600, c.at.rem_euclid(3600) / 60, c.title));
        Some(Story {
            kind: "sprint",
            hook: self.say(&[
                format!("The whole history took {time} and {n} commits"),
                format!("{n} commits in {time}, and that is the entire history"),
                format!("From the first commit to the latest in {time}"),
            ]),
            demo: demo(format!("TZ=UTC {cmd} | head -6"), lines),
        })
    }

    fn busy_day(&self) -> Option<Story> {
        let top = ranked(self.commits.iter().map(|c| c.day.as_str()));
        let (_, n) = top.first()?;
        if !self.complete || *n < 20 || top.len() < 2 {
            return None;
        }
        Some(Story {
            kind: "busy day",
            hook: self.say(&[
                format!("One day here had {n} commits"),
                format!("{n} commits between two midnights"),
            ]),
            demo: counted(format!("TZ=UTC {}", self.git("--date=short-local --format=%ad")), &top)?,
        })
    }
}

fn demo(cmd: String, output: impl Iterator<Item = String>) -> Vec<String> {
    let cut = |l: String| {
        if l.chars().count() <= 96 { l } else { l.chars().take(95).chain(['…']).collect() }
    };
    std::iter::once(format!("$ {cmd}")).chain(output.map(cut)).collect()
}

/// Different values with their counts, the most frequent first.
fn ranked<'a>(values: impl Iterator<Item = &'a str>) -> Vec<(&'a str, usize)> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for v in values {
        *counts.entry(v).or_default() += 1;
    }
    let mut out: Vec<_> = counts.into_iter().collect();
    out.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    out
}

/// `sort | uniq -c | sort -rn`. The order of equal counts depends on the system,
/// so the list stops before them. None if already the first place is shared.
fn counted(cmd: String, top: &[(&str, usize)]) -> Option<Vec<String>> {
    let n = (0..top.len().min(5))
        .take_while(|&i| top.get(i + 1).is_none_or(|next| next.1 < top[i].1))
        .count();
    (n > 0).then(|| {
        demo(
            format!("{cmd} | sort | uniq -c | sort -rn | head -{n}"),
            top.iter().take(n).map(|(v, k)| format!("{k:7} {v}")),
        )
    })
}

/// The same rule as in `grep -iw`.
fn has_word(line: &str, word: &str) -> bool {
    let line = line.to_lowercase();
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    line.match_indices(word).any(|(i, w)| {
        !part(line[..i].chars().next_back()) && !part(line[i + w.len()..].chars().next())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (days after 1 January 2020, minutes, title), from old to new.
    fn log(list: &[(i64, i64, &str)]) -> Vec<Commit> {
        list.iter().rev()
            .map(|(d, m, t)| Commit::new("ann".into(), "2020-01-01T00:00:00Z", t, d * DAY + m * 60).unwrap())
            .collect()
    }

    #[test]
    fn unusual_words_win() {
        let c = log(&[(0, 0, "add parser"), (1, 0, "It works!!!"), (400, 0, "fix")]);
        let s = story("a/b", &c, true).unwrap();
        assert!(s.hook.contains("“It works!!!”"), "{}", s.hook);
        assert_eq!(s.demo[1..], ["2020-01-02  It works!!!"]);
        assert!(!has_word("rough edges", "ugh") && has_word("Ugh, again", "ugh"));
    }

    #[test]
    fn long_pause() {
        let c = log(&[(0, 0, "a"), (1, 0, "b"), (301, 0, "c"), (302, 0, "d")]);
        let s = story("a/b", &c, true).unwrap();
        assert!(s.hook.contains("300 days"), "{}", s.hook);
        assert_eq!(s.demo, [
            "$ TZ=UTC git log --reverse --date=short-local --format='%ad  %s' | grep -A3 '^2020-01-02'",
            "2020-01-02  b", "2020-10-28  c", "2020-10-29  d",
        ]);
        // A commit written long ago and merged late is not a pause.
        let late = log(&[(0, 0, "a"), (300, 0, "b"), (1, 0, "c"), (301, 0, "d")]);
        assert!(story("a/b", &late, true).is_none());
        assert!(story("a/b", &c, false).is_none());
    }

    #[test]
    fn sprint_needs_the_whole_history() {
        let c = log(&[(0, 0, "a"), (0, 9, "b"), (0, 60, "c"), (0, 90, "d"), (0, 100, "e"), (0, 185, "f")]);
        let s = story("a/b", &c, true).unwrap();
        assert!(s.hook.contains("3 hours"), "{}", s.hook);
        assert_eq!(s.demo[1..3], ["00:00  a", "00:09  b"]);
        assert!(story("a/b", &c, false).is_none());
    }

    #[test]
    fn habits() {
        let sundays: Vec<_> = (0..12).map(|i| (4 + 7 * i, 0, "work")).collect();
        let s = story("a/b", &log(&sundays), true).unwrap();
        assert!(s.kind == "weekday" && s.hook.contains("Sunday"), "{}", s.hook);
        assert_eq!(s.demo[1], "     12 Sunday");
        let mut titles = vec![(0, 0, "Revert \"a\""), (1, 0, "b"), (2, 0, "Revert \"b\"")];
        assert_eq!(story("a/b", &log(&titles), true).unwrap().kind, "second thoughts");
        titles = (0..9).map(|i| (i, 0, ["fix a", "Fix b", "add c"][i as usize % 3])).collect();
        let s = story("a/b", &log(&titles), true).unwrap();
        assert_eq!((s.kind, s.demo[1].as_str()), ("fixes", "6"));
        let long = "x".repeat(150);
        assert_eq!(story("a/b", &log(&[(0, 0, "a"), (1, 0, &long)]), true).unwrap().kind, "long title");
    }

    #[test]
    fn counts_stop_before_a_tie() {
        let top = ranked("x x x x y y z w".split(' '));
        assert_eq!(counted("cmd".into(), &top).unwrap(), [
            "$ cmd | sort | uniq -c | sort -rn | head -2", "      4 x", "      2 y",
        ]);
        assert!(counted("cmd".into(), &ranked("a a b b".split(' '))).is_none());
    }

    #[test]
    fn ordinary_history_has_no_story() {
        assert!(story("a/b", &log(&[(0, 0, "Initial commit"), (3, 0, "Add docs")]), true).is_none());
        assert!(story("a/b", &[], true).is_none());
    }
}
