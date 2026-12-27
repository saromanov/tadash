//! Picks the next cards. Stars play no part in the ranking.
use crate::card::{Card, hash};
use crate::store::State;

/// How many cards there should be between two cards of one project or one author.
pub const APART: usize = 10;

/// A card with everything about it that stays the same while a pack is picked.
struct Candidate<'a> {
    card: &'a Card,
    id: String,
    seen: bool,
    ai: bool,
    affinity: f32,
    jitter: f32,
}

/// At least two of every five cards are about little-known projects,
/// every fifth is picked regardless of interests, and every fourth is a story.
/// `before` are the cards shown just before these ones, from old to new.
pub fn pick(
    cards: &[Card], st: &State, n: usize, seed: u64, lang: Option<&str>, before: &[&Card],
) -> Vec<String> {
    let mut pool: Vec<(&Card, String)> = cards
        .iter()
        .filter(|c| lang.is_none_or(|l| c.lang.eq_ignore_ascii_case(l)))
        .map(|c| (c, c.id()))
        .filter(|(_, id)| !st.hidden.contains(id))
        .collect();
    // Unseen cards first. If there are too few, add the ones seen longest ago.
    pool.sort_by_cached_key(|(_, id)| (st.seen.get(id).copied(), hash(&format!("{id}{seed}"))));
    let fresh = pool.iter().filter(|(_, id)| !st.seen.contains_key(id)).count();
    pool.truncate(fresh.max(n));
    let mut pool: Vec<Candidate> = pool
        .into_iter()
        .map(|(card, id)| Candidate {
            card,
            seen: st.seen.contains_key(&id),
            ai: card.is_ai(),
            affinity: affinity(card, st),
            jitter: (hash(&format!("{seed}{id}")) % 1000) as f32 / 1000.0,
            id,
        })
        .collect();

    let mut out: Vec<Candidate> = Vec::new();
    while out.len() < n && !pool.is_empty() {
        let k = out.len();
        let small = out.iter().filter(|c| !c.card.known).count();
        let need_small = small * 5 < (k + 1) * 2;
        // Counted from the first card ever, because the cards ahead are often picked again.
        let explore = (st.seen.len() + k) % 5 == 4;
        let shown: Vec<&Card> = before.iter().copied().chain(out.iter().map(|c| c.card)).collect();
        // The first story comes third, then three other cards follow each one.
        let story = shown.len() >= 2 && !shown.iter().rev().take(3).any(|c| c.is_story());
        let last = shown.last_chunk::<2>();
        let kind = shown.iter().rev().find_map(|c| c.story_kind());
        let ai = shown.iter().rev().take(2).any(|c| c.is_ai());
        let rank = |p: &Candidate| {
            let (c, mut s) = (p.card, 0.0);
            if need_small && !c.known {
                s += 100.0;
            }
            s += if c.is_story() == story { 0.0 } else { -50.0 };
            if lang.is_none() && last.is_some_and(|l| l.iter().all(|l| l.lang == c.lang)) {
                s -= 20.0;
            }
            if kind.is_some() && c.story_kind() == kind {
                s -= 30.0;
            }
            if ai && p.ai {
                s -= 30.0;
            }
            // Authors often publish a dozen projects that look the same.
            if shown.iter().rev().take(APART).any(|l| l.owner() == c.owner()) {
                s -= 200.0;
            }
            if shown.iter().rev().take(APART).any(|l| l.repo == c.repo) {
                s -= 200.0;
            }
            if p.seen {
                s -= 1000.0;
            }
            s + p.jitter + c.quality as f32 / 200.0 + if explore { 0.0 } else { 2.0 * p.affinity }
        };
        let ranks = pool.iter().map(rank).enumerate();
        let (best, _) = ranks.max_by(|(_, a), (_, b)| a.total_cmp(b)).unwrap();
        let chosen = pool.swap_remove(best);
        out.push(chosen);
    }
    out.into_iter().map(|c| c.id).collect()
}

/// Match with the interests, from -1 to 1.
fn affinity(c: &Card, st: &State) -> f32 {
    let tags = c.tags();
    let sum: f32 = tags.iter().filter_map(|t| st.interests.get(t)).sum();
    (sum / (tags.len().max(1) as f32).sqrt() / 3.0).tanh()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(i: usize, lang: &str, known: bool) -> Card {
        Card {
            repo: format!("o{i}/p{i}"), hook: "h".into(), demo: vec![format!("$ p{i}"), "x".into()],
            about: String::new(), lang: lang.into(), topics: vec![], license: String::new(),
            known, quality: 50, facts: vec![], fresh: false,
        }
    }
    fn deck() -> Vec<Card> {
        (0..40).map(|i| card(i, ["Go", "Rust", "C"][i % 3], i % 8 != 0)).collect()
    }

    #[test]
    fn small_projects_get_their_share() {
        let cards = deck(); // only 5 of 40 are little-known
        for seed in 0..50 {
            let p = pick(&cards, &State::default(), 10, seed, None, &[]);
            assert_eq!(p.len(), 10);
            let small = cards.iter().filter(|c| !c.known && p.contains(&c.id())).count();
            assert!(small >= 4, "seed {seed}: {small}");
        }
    }

    #[test]
    fn every_fourth_card_is_a_story() {
        let mut cards: Vec<Card> = (0..40).map(|i| card(i, ["Go", "Rust", "C"][i % 3], i % 2 == 0)).collect();
        for c in cards.iter_mut().skip(20) {
            c.topics = vec!["story".into()];
        }
        for seed in 0..50 {
            for (k, id) in pick(&cards, &State::default(), 10, seed, None, &[]).iter().enumerate() {
                let c = cards.iter().find(|c| c.id() == *id).unwrap();
                assert_eq!(c.is_story(), k % 4 == 2, "seed {seed}, card {k}");
            }
        }
    }

    #[test]
    fn remembers_what_was_shown_before() {
        let mut cards = deck();
        cards[8].topics = vec!["story".into()];
        let id = cards[8].id();
        let first = |before: &[&Card]| pick(&cards, &State::default(), 1, 1, None, before).remove(0);
        assert_eq!(first(&[&cards[3], &cards[5]]), id);
        assert_ne!(first(&[&cards[8], &cards[3], &cards[5]]), id);
    }

    #[test]
    fn similar_cards_stay_apart() {
        let mut cards = deck();
        for (i, c) in cards.iter_mut().enumerate() {
            c.repo = format!("o/p{}", i / 2);
            c.topics = if i % 4 < 2 { vec!["mcp".into()] } else { vec![] };
        }
        for seed in 0..50 {
            let ids = pick(&cards, &State::default(), 10, seed, None, &[]);
            let p: Vec<&Card> = ids.iter().map(|id| cards.iter().find(|c| c.id() == *id).unwrap()).collect();
            for (i, c) in p.iter().enumerate() {
                assert!(p[..i].iter().all(|o| o.repo != c.repo), "seed {seed}");
                assert!(i == 0 || !c.is_ai() || !p[i - 1].is_ai(), "seed {seed}");
            }
        }
    }

    #[test]
    fn one_author_does_not_fill_the_feed() {
        let mut cards = deck();
        for c in cards.iter_mut().take(28) {
            c.repo = c.repo.replace(c.owner(), "busy");
        }
        for seed in 0..50 {
            let ids = pick(&cards, &State::default(), 10, seed, None, &[]);
            let busy = ids.iter().filter(|id| id.starts_with("busy/")).count();
            assert!(busy <= 1, "seed {seed}: {busy}");
        }
        // With nobody else left, the feed still goes on.
        assert_eq!(pick(&cards[..28], &State::default(), 10, 1, None, &[]).len(), 10);
    }

    #[test]
    fn interests_change_the_feed() {
        let cards = deck();
        let mut st = State::default();
        let rust = |st: &State| -> usize {
            (0..50).map(|s| pick(&cards, st, 10, s, None, &[]).iter()
                .filter(|id| cards.iter().any(|c| c.id() == **id && c.lang == "Rust")).count()).sum()
        };
        let before = rust(&st);
        st.signal(&cards[1], 6.0);
        assert!(rust(&st) > before + 50, "{before} -> {}", rust(&st));
    }

    #[test]
    fn unseen_first_hidden_never() {
        let cards = deck();
        let mut st = State::default();
        let first = pick(&cards, &st, 10, 1, None, &[]);
        for id in &first {
            st.seen.insert(id.clone(), 1);
        }
        let second = pick(&cards, &st, 10, 1, None, &[]);
        assert!(second.iter().all(|id| !first.contains(id)));
        st.hidden.extend(cards.iter().take(35).map(Card::id));
        let rest = pick(&cards, &st, 10, 1, None, &[]);
        assert_eq!(rest.len(), 5);
        assert!(rest.iter().all(|id| !st.hidden.contains(id)));
    }

    #[test]
    fn language_filter() {
        let cards = deck();
        let p = pick(&cards, &State::default(), 5, 1, Some("rust"), &[]);
        assert!(p.iter().all(|id| cards.iter().any(|c| c.id() == *id && c.lang == "Rust")));
    }
}
