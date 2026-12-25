//! Turns a commit history into short facts about a project.
use crate::card::clean;
use std::collections::{BTreeMap, BTreeSet};

pub struct Commit {
    /// YYYY-MM-DD
    pub day: String,
    pub author: String,
    pub title: String,
}

/// At most two facts. `complete` is false when only the latest commits are known;
/// then nothing is said about totals or the beginning.
pub fn facts(commits: &[Commit], complete: bool) -> Vec<String> {
    let mut out = Vec::new();
    let people: Vec<&Commit> = commits.iter().filter(|c| !c.author.ends_with("[bot]")).collect();
    let (Some(last), Some(first)) = (people.first(), people.last()) else { return out };
    let n = people.len();
    let mut days: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &people {
        *days.entry(&c.day).or_default() += 1;
    }
    let (busy, top) = days.iter().max_by_key(|(_, n)| **n).map_or(("", 0), |(d, n)| (*d, *n));

    if !complete {
        if top >= 20 {
            out.push(format!("{} had {top} commits", date(busy)));
        }
        return out;
    }
    if n == 1 {
        out.push(format!("The whole history is one commit, made on {}", date(&last.day)));
        return out;
    }
    if days.len() == 1 && n == 2 {
        out.push(format!("Both commits were made on {}", date(&last.day)));
    } else if days.len() == 1 {
        out.push(format!("All {n} commits were made on {}", date(&last.day)));
    } else if top >= 20 {
        out.push(format!("Busiest day: {}, with {top} commits", date(busy)));
    }
    let names: BTreeSet<&str> = people.iter().map(|c| c.author.as_str()).collect();
    let since = date(&first.day);
    if names.len() > 1 {
        out.push(format!("{n} commits under {} names since {since}", names.len()));
    } else if days.len() > 1 {
        out.push(format!("One person made all {n} commits since {since}"));
    }
    let title = clean(first.title.trim());
    if !title.to_lowercase().contains("initial") && (1..=60).contains(&title.chars().count()) {
        out.push(format!("The first commit says “{title}”"));
    }
    out.truncate(2);
    out
}

/// "2026-12-24" → "24 December 2026"
fn date(day: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let mut p = day.split('-').map(|x| x.parse::<usize>().unwrap_or(0));
    let (y, m, d) = (p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0));
    match m.checked_sub(1).and_then(|i| MONTHS.get(i)) {
        Some(m) => format!("{d} {m} {y}"),
        None => day.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commits(list: &[(&str, &str, &str)]) -> Vec<Commit> {
        list.iter()
            .map(|(d, a, t)| Commit { day: d.to_string(), author: a.to_string(), title: t.to_string() })
            .collect()
    }

    #[test]
    fn small_histories() {
        let one = commits(&[("2026-12-24", "ann", "Initial commit")]);
        assert_eq!(facts(&one, true), ["The whole history is one commit, made on 24 December 2026"]);
        let two = commits(&[
            ("2026-12-24", "bob", "fix"),
            ("2026-12-20", "renovate[bot]", "bump"),
            ("2026-12-01", "ann", "it works!!!"),
        ]);
        assert_eq!(facts(&two, true), [
            "2 commits under 2 names since 1 December 2026",
            "The first commit says “it works!!!”",
        ]);
        assert!(facts(&[], true).is_empty());
    }

    #[test]
    fn partial_history_makes_no_claims_about_the_whole() {
        let some = commits(&[("2026-12-24", "ann", "b"), ("2026-12-23", "ann", "a")]);
        assert!(facts(&some, false).is_empty());
    }
}
