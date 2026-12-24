mod card;
mod feed;
mod github;
mod readme;
mod store;
mod ui;

use anyhow::{Result, bail};
use card::Card;
use clap::{Parser, Subcommand};
use github::GitHub;
use std::collections::BTreeSet;
use std::io::IsTerminal;
use store::Store;

/// Лента коротких терминальных демонстраций open source проектов
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Показывать только проекты на этом языке
    #[arg(long)]
    lang: Option<String>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Найти проекты на GitHub и сделать из README кандидатов в ленту
    Collect {
        /// Язык проектов
        #[arg(long, default_value = "Rust")]
        lang: String,
        /// Тема GitHub
        #[arg(long, default_value = "cli")]
        topic: String,
        /// Сколько репозиториев просмотреть (до 100)
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Искать известные проекты вместо проектов без звёзд
        #[arg(long)]
        known: bool,
    },
    /// Сделать кандидатов из конкретного репозитория
    Add { repo: String },
    /// Отобрать кандидатов: принять, отклонить, переписать фразу
    Review,
    /// Показать сохранённые проекты
    Saved,
    /// Показать накопленные интересы и размер каталога
    Stats,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let store = Store::open()?;
    match cli.cmd {
        None => {
            need_terminal()?;
            let cards = store.catalog()?;
            if let Some(l) = &cli.lang
                && !cards.iter().any(|c| c.lang.eq_ignore_ascii_case(l))
            {
                bail!("в каталоге нет карточек на {l}. Попробуйте: tadash collect --lang {l}");
            }
            ui::run(&store, cards, cli.lang)
        }
        Some(Cmd::Collect { lang, topic, limit, known }) => {
            if [&lang, &topic].iter().any(|s| s.contains([' ', '"', ':'])) {
                bail!("язык и тема должны быть одним словом");
            }
            let stars = if known { ">=1000" } else { "0" };
            let q = format!("topic:{topic} language:{lang} stars:{stars} archived:false fork:false");
            let gh = GitHub::new();
            let repos = gh.search(&q, limit)?;
            println!("Найдено проектов: {}. Читаю README…", repos.len());
            let (cards, errors) = gh.cards_for(&repos, 1);
            if errors > 0 {
                eprintln!("Не удалось загрузить README: {errors}");
            }
            println!("С пригодной демонстрацией: {}", cards.len());
            enqueue(&store, cards, false)
        }
        Some(Cmd::Add { repo }) => {
            let name = repo.trim_start_matches("https://").trim_start_matches("github.com/");
            let gh = GitHub::new();
            let r = gh.repo(name.trim_end_matches('/').trim_end_matches(".git"))?;
            let cards = gh.cards(&r, 3)?;
            if cards.is_empty() {
                bail!("в README {} нет команды с выводом, карточку сделать не из чего", r.full_name);
            }
            enqueue(&store, cards, true)
        }
        Some(Cmd::Review) => {
            need_terminal()?;
            let r = ui::review(&store)?;
            println!("Принято {}, отклонено {}, осталось {}", r.accepted, r.rejected, r.left);
            Ok(())
        }
        Some(Cmd::Saved) => {
            let (st, cards) = (store.state()?, store.catalog()?);
            for c in st.saved.iter().rev().filter_map(|id| cards.iter().find(|c| c.id() == *id)) {
                println!("{}\n  {}", c.hook, c.url());
            }
            if st.saved.is_empty() {
                println!("Пока ничего не сохранено");
            }
            Ok(())
        }
        Some(Cmd::Stats) => stats(&store),
    }
}

fn need_terminal() -> Result<()> {
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        bail!("эту команду нужно запускать в терминале");
    }
    Ok(())
}

/// Кладёт новых кандидатов в очередь. При ручном добавлении прошлый отказ не мешает.
fn enqueue(store: &Store, cards: Vec<Card>, manual: bool) -> Result<()> {
    let mut queue = store.queue()?;
    let rejected = store.state()?.rejected;
    let mut known: BTreeSet<String> = store.catalog()?.iter().chain(&queue).map(Card::id).collect();
    let before = queue.len();
    for c in cards {
        if (manual || !rejected.contains(&c.repo)) && known.insert(c.id()) {
            queue.push(c);
        }
    }
    store.save_queue(&queue)?;
    println!("Новых кандидатов: {}, в очереди: {}", queue.len() - before, queue.len());
    if !queue.is_empty() {
        println!("Отобрать: tadash review");
    }
    Ok(())
}

fn stats(store: &Store) -> Result<()> {
    let (st, cards) = (store.state()?, store.catalog()?);
    let small = cards.iter().filter(|c| !c.known).count();
    println!("Карточек: {} (малоизвестных проектов {small})", cards.len());
    println!("Просмотрено {}, сохранено {}, скрыто {}", st.seen.len(), st.saved.len(), st.hidden.len());
    println!("В очереди на отбор: {}", store.queue()?.len());
    let mut tags: Vec<_> = st.interests.iter().filter(|(_, w)| w.abs() >= 0.5).collect();
    tags.sort_by(|a, b| b.1.total_cmp(a.1));
    if !tags.is_empty() {
        println!("\nИнтересы");
        for (t, w) in tags.iter().take(15) {
            println!("  {t:<20} {w:>5.1}");
        }
    }
    Ok(())
}
