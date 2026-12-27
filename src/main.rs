mod card;
mod facts;
mod feed;
mod github;
mod readme;
mod store;
mod story;
mod ui;

use anyhow::{Result, bail};
use card::Card;
use clap::{Parser, Subcommand};
use github::GitHub;
use std::collections::BTreeSet;
use std::io::IsTerminal;
use store::Store;

/// A feed of short terminal demos of open source projects
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Show only projects in this language
    #[arg(long)]
    lang: Option<String>,
    /// Never use the network: show the built-in cards and the ones found earlier
    #[arg(long)]
    offline: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Find projects on GitHub and turn their READMEs into candidate cards
    Collect {
        /// Project language
        #[arg(long, default_value = "Rust")]
        lang: String,
        /// GitHub topic
        #[arg(long, default_value = "cli")]
        topic: String,
        /// How many repositories to look at (up to 100)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Look for well-known projects instead of projects with no stars
        #[arg(long)]
        known: bool,
    },
    /// Make candidate cards from one repository
    Add { repo: String },
    /// Review candidates: accept, reject or rewrite the hook
    Review,
    /// List saved projects
    Saved,
    /// Show learned interests and the catalog size
    Stats,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    if cli.offline && matches!(cli.cmd, Some(Cmd::Add { .. } | Cmd::Collect { .. })) {
        bail!("add and collect require GitHub access. Remove --offline to continue");
    }
    let store = Store::open()?;
    let _writer = match cli.cmd {
        Some(Cmd::Stats | Cmd::Saved) => None,
        _ => Some(store.lock_writer()?),
    };
    match cli.cmd {
        None => {
            need_terminal()?;
            if let Some(l) = &cli.lang
                && (l.contains([' ', '"', ':']) || l.is_empty())
            {
                bail!("language must be a single word");
            }
            if let Some(l) = &cli.lang
                && cli.offline
                && !store.catalog()?.iter().any(|c| c.lang.eq_ignore_ascii_case(l))
            {
                bail!("no {l} cards in the catalog. Try: tadash collect --lang {l}");
            }
            ui::run(&store, cli.lang, cli.offline)
        }
        Some(Cmd::Collect { lang, topic, limit, known }) => {
            if [&lang, &topic].iter().any(|s| s.contains([' ', '"', ':'])) {
                bail!("language and topic must be single words");
            }
            let stars = if known { ">=1000" } else { "0" };
            let q = format!("topic:{topic} language:{lang} stars:{stars} archived:false fork:false");
            let gh = GitHub::new();
            let repos = gh.search(&q, limit, 1)?;
            println!("Projects found: {}. Reading READMEs…", repos.len());
            let (cards, errors) = gh.cards_for(&repos, 1);
            if errors > 0 {
                eprintln!("READMEs that failed to load: {errors}");
            }
            println!("With a usable demo: {}", cards.len());
            enqueue(&store, cards, false)
        }
        Some(Cmd::Add { repo }) => {
            let name = repo.trim_start_matches("https://").trim_start_matches("github.com/");
            let gh = GitHub::new();
            let r = gh.repo(name.trim_end_matches('/').trim_end_matches(".git"))?;
            let cards = gh.cards(&r, 3)?;
            if cards.is_empty() {
                bail!("the README of {} has no command with output to make a card from", r.full_name);
            }
            enqueue(&store, cards, true)
        }
        Some(Cmd::Review) => {
            need_terminal()?;
            let r = ui::review(&store)?;
            println!("Accepted {}, rejected {}, left {}", r.accepted, r.rejected, r.left);
            Ok(())
        }
        Some(Cmd::Saved) => {
            let (st, cards) = (store.state()?, store.catalog()?);
            for c in st.saved.iter().rev().filter_map(|id| cards.iter().find(|c| c.id() == *id)) {
                println!("{}\n  {}", c.hook, c.url());
            }
            if st.saved.is_empty() {
                println!("Nothing saved yet");
            }
            Ok(())
        }
        Some(Cmd::Stats) => stats(&store),
    }
}

fn need_terminal() -> Result<()> {
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        bail!("this command needs a terminal");
    }
    Ok(())
}

/// Queues new candidates. A manual add ignores an earlier rejection.
fn enqueue(store: &Store, cards: Vec<Card>, manual: bool) -> Result<()> {
    let mut queue = store.queue()?;
    let rejected = store.state()?.rejected;
    // A card the feed has found is not reviewed yet, so it can still be added by hand.
    let mut known: BTreeSet<String> = store.catalog()?.iter().filter(|c| !(manual && c.fresh))
        .chain(&queue).map(Card::id).collect();
    let before = queue.len();
    for c in cards {
        if (manual || !rejected.contains(&c.repo)) && known.insert(c.id()) {
            queue.push(c);
        }
    }
    store.save_queue(&queue)?;
    println!("New candidates: {}, in the queue: {}", queue.len() - before, queue.len());
    if manual && queue.len() == before {
        println!("These cards are already in the catalog or in the queue");
    }
    if !queue.is_empty() {
        println!("Review them: tadash review");
    }
    Ok(())
}

fn stats(store: &Store) -> Result<()> {
    let (st, cards) = (store.state()?, store.catalog()?);
    let small = cards.iter().filter(|c| !c.known).count();
    println!("Cards: {} (little-known projects: {small})", cards.len());
    println!("Seen {}, saved {}, hidden {}", st.seen.len(), st.saved.len(), st.hidden.len());
    let ready = store.own()?.iter().map(Card::id)
        .filter(|id| !st.seen.contains_key(id) && !st.hidden.contains(id)).count();
    println!("Loaded and not watched yet: {ready}");
    println!("Waiting for review: {}", store.queue()?.len());
    let mut tags: Vec<_> = st.interests.iter().filter(|(_, w)| w.abs() >= 0.5).collect();
    tags.sort_by(|a, b| b.1.total_cmp(a.1));
    if !tags.is_empty() {
        println!("\nInterests");
        for (t, w) in tags.iter().take(15) {
            println!("  {t:<20} {w:>5.1}");
        }
    }
    Ok(())
}
