//! Turns a commit history into short facts about a project.
use crate::card::clean;
use std::collections::{BTreeMap, BTreeSet};

pub struct Commit {
    /// YYYY-MM-DD
    pub day: String,
    pub author: String,
    /// The subject as git prints it with %s.
    pub title: String,
    /// Seconds since 1970.
    pub at: i64,
}

impl Commit {
    /// `date` is what GitHub gives: 2026-12-24T19:49:05Z. `shift` moves it by some seconds.
    pub fn new(author: String, date: &str, message: &str, shift: i64) -> Option<Self> {
        let num = |r: std::ops::Range<usize>| date.get(r)?.parse::<i64>().ok();
        let day = days(num(0..4)?, num(5..7)?, num(8..10)?);
        let at = day * 86400 + num(11..13)? * 3600 + num(14..16)? * 60 + num(17..19)? + shift;
        let (y, m, d) = civil(at.div_euclid(86400));
        let subject: Vec<&str> = message.trim_start().lines().take_while(|l| !l.trim().is_empty()).collect();
        Some(Self { day: format!("{y:04}-{m:02}-{d:02}"), author: clean(&author), title: clean(subject.join(" ").trim()), at })
    }
}

/// Days since 1970 for a date, and back (Howard Hinnant's algorithms).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

/// At most two facts. `complete` is false when only the latest commits are known;
/// then nothing is said about totals or the beginning.
pub fn facts(commits: &[Commit], complete: bool) -> Vec<String> {
    let mut out = Vec::new();
    let people: Vec<&Commit> = commits.iter().filter(|c| !c.author.ends_with("[bot]")).collect();
    let (Some(last), Some(first)) = (people.first(), people.last()) else { return out };
    let n = people.len();
    // Bots write commits too, so claims about the whole history need a history without them.
    let bots = n < commits.len();
    let mut days: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &people {
        *days.entry(&c.day).or_default() += 1;
    }
    let (busy, mut top) = days.iter().max_by_key(|(_, n)| **n).map_or(("", 0), |(d, n)| (*d, *n));

    if commits.iter().filter(|c| c.day == busy).count() > top {
        top = 0;
    }

    if !complete {
        if top >= 20 {
            out.push(format!("{} had {top} commits", date(busy)));
        }
        return out;
    }
    if n == 1 && !bots {
        out.push(format!("The whole history is one commit, made on {}", date(&last.day)));
        return out;
    }
    if bots {
        // Only what is said about people below.
    } else if days.len() == 1 && n == 2 {
        out.push(format!("Both commits were made on {}", date(&last.day)));
    } else if days.len() == 1 {
        out.push(format!("All {n} commits were made on {}", date(&last.day)));
    } else if top >= 20 {
        out.push(format!("Busiest day: {}, with {top} commits", date(busy)));
    }
    let names: BTreeSet<&str> = people.iter().map(|c| c.author.as_str()).collect();
    let since = date(&first.day);
    if bots && names.len() == 1 {
        out.push(format!("One person and bots made all {} commits since {}", commits.len(), date(&commits[commits.len() - 1].day)));
    } else if names.len() > 1 {
        out.push(format!("{n} commits under {} names since {since}", names.len()));
    } else if days.len() > 1 {
        out.push(format!("One person made all {n} commits since {since}"));
    }
    let title = clean(commits[commits.len() - 1].title.trim());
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
            .map(|(d, a, t)| Commit::new(a.to_string(), &format!("{d}T10:00:00Z"), t, 0).unwrap())
            .collect()
    }

    #[test]
    fn commit_dates_and_subjects() {
        let c = Commit::new("a".into(), "2024-02-29T23:59:30Z", "one\ntwo\n\nbody", 0).unwrap();
        assert_eq!((c.day.as_str(), c.title.as_str(), c.at), ("2024-02-29", "one two", 1709251170));
        assert_eq!(Commit::new("a".into(), "2024-02-29T23:59:30Z", "x", 30).unwrap().day, "2024-03-01");
        assert!(Commit::new("a".into(), "yesterday", "x", 0).is_none());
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
    fn bots_are_not_left_out_of_the_total() {
        let c = commits(&[
            ("2026-12-24", "renovate[bot]", "bump a"),
            ("2026-12-24", "renovate[bot]", "bump b"),
            ("2026-12-24", "ann", "Initial commit"),
        ]);
        assert_eq!(facts(&c, true), ["One person and bots made all 3 commits since 24 December 2026"]);
    }

    #[test]
    fn partial_history_makes_no_claims_about_the_whole() {
        let some = commits(&[("2026-12-24", "ann", "b"), ("2026-12-23", "ann", "a")]);
        assert!(facts(&some, false).is_empty());
    }
}
