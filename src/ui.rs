use crate::card::{Card, hash, is_cmd};
use crate::feed;
use crate::github::{GitHub, LIMIT};
use crate::store::{Pack, State, Store, now};
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

/// How many cards are picked ahead.
const AHEAD: usize = 10;
/// How far back the feed can be scrolled.
const HISTORY: usize = 200;
/// With fewer unseen cards than this the feed looks for new projects.
const LOW: usize = 20;
/// Unseen cards kept on disk, so that the next start does not wait for GitHub.
const RESERVE: usize = 100;
/// GitHub allows 10 searches a minute without a token, and one round takes three.
const PAUSE: Duration = Duration::from_secs(20);
const RETRY: Duration = Duration::from_mins(1);
/// A broken connection often comes back soon.
const RECONNECT: Duration = Duration::from_secs(15);
/// A pause while the reserve is filled: there is no hurry then.
const CALM: Duration = Duration::from_secs(30);
const LANGS: [&str; 8] = ["Rust", "Go", "Python", "TypeScript", "C", "Shell", "JavaScript", "Zig"];
/// The first two give the most cards; the rest show something other than developer tools.
const TOPICS: [&str; 5] = ["cli", "command-line", "networking", "database", "terminal"];
const ACCENT: Color = Color::Cyan;

// ---------- playback ----------

/// How many lines, and characters of the last line, are visible at time `t`.
struct Playback {
    /// Start and duration of each line.
    marks: Vec<(f32, f32)>,
    total: f32,
}

impl Playback {
    fn new(demo: &[String]) -> Self {
        let outputs = demo.iter().filter(|l| !is_cmd(l)).count().max(1) as f32;
        let step = (3.5 / outputs).min(0.18);
        let mut t = 0.9; // a pause to read the hook
        let mut marks = Vec::new();
        for (i, l) in demo.iter().enumerate() {
            if is_cmd(l) {
                if i > 0 {
                    t += 0.7;
                }
                let dur = (l.chars().count() as f32 * 0.035).min(1.6);
                marks.push((t, dur));
                t += dur + 0.45;
            } else {
                marks.push((t, 0.0));
                t += step;
            }
        }
        Self { marks, total: t + 0.6 }
    }

    /// Visible characters of a line; None if the line has not appeared yet.
    fn chars(&self, i: usize, len: usize, t: f32) -> Option<usize> {
        let (start, dur) = self.marks[i];
        if t < start {
            None
        } else if dur == 0.0 || t >= start + dur {
            Some(len)
        } else {
            Some(((t - start) / dur * len as f32) as usize)
        }
    }
}

fn fit(s: &str, width: usize) -> String {
    let total: usize = s.chars().map(|c| c.width().unwrap_or(0)).sum();
    if total <= width {
        return s.into();
    }
    let (mut out, mut w) = (String::new(), 0);
    for c in s.chars() {
        w += c.width().unwrap_or(0);
        if w >= width {
            break;
        }
        out.push(c);
    }
    out + "…"
}

fn style_line(s: String, full: &str) -> Line<'static> {
    let t = full.trim_start();
    if is_cmd(full) {
        let cmd = s.chars().skip(2).collect::<String>();
        Line::from(vec![Span::from("$ ").fg(ACCENT).bold(), Span::from(cmd).bold()])
    } else if t.starts_with('#') || t.starts_with('…') {
        Line::from(s).dark_gray()
    } else if t.starts_with(['✓', '✔']) {
        Line::from(s).green()
    } else if t.starts_with(['✗', '✘']) {
        Line::from(s).red()
    } else {
        Line::from(s)
    }
}

/// The terminal frame. When there are more lines than space, the bottom is shown.
fn draw_demo(f: &mut Frame, area: Rect, card: &Card, t: f32, from: usize) {
    let play = Playback::new(&card.demo);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Color::DarkGray);
    let inner = block.inner(area);
    if t >= play.total {
        let lines = card.demo.iter().skip(from).map(|l| style_line(l.clone(), l)).collect::<Vec<_>>();
        f.render_widget(block, area);
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), Rect {
            x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner
        });
        return;
    }
    let width = inner.width.saturating_sub(2) as usize;
    let mut lines = Vec::new();
    for (i, l) in card.demo.iter().enumerate() {
        let len = l.chars().count();
        let Some(n) = play.chars(i, len, t) else { break };
        let shown: String = l.chars().take(n).collect();
        let mut line = style_line(fit(&shown, width), l);
        if n < len {
            line.push_span(Span::from("█").fg(ACCENT));
        }
        lines.push(line);
    }
    let skip = lines.len().saturating_sub(inner.height as usize);
    f.render_widget(block, area);
    let pad = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
    f.render_widget(Text::from(lines.split_off(skip)), pad);
}

fn centered(f: &Frame) -> Rect {
    let a = f.area();
    let w = a.width.min(104);
    Rect { x: a.x + (a.width - w) / 2, width: w, ..a }
}

fn wrapped_height(s: &str, width: u16) -> u16 {
    let w: usize = s.chars().map(|c| c.width().unwrap_or(0)).sum();
    // Leaves some room for word wrapping.
    (w as u16).div_ceil(width.saturating_sub(8).max(1)).clamp(1, 3)
}

/// Shortcuts must keep working on a Russian keyboard layout.
fn latin(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    let (ru, en) = ("йукенщывфолдячсмтьг", "qertyosdajklzxcvnmu");
    // й→q у→e к→r е→t н→y щ→o ы→s в→d ф→a о→j л→k д→l я→z ч→x с→c м→v т→n ь→m
    ru.chars().position(|r| r == c).and_then(|i| en.chars().nth(i)).unwrap_or(c)
}

fn is_quit(k: &KeyEvent) -> bool {
    k.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(k.code, KeyCode::Char(c) if latin(c) == 'c')
}

// ---------- feed ----------

#[derive(PartialEq, Clone, Copy, Debug)]
enum Screen {
    Feed,
    Saved,
    /// Viewing a saved card.
    SavedCard,
}

/// What was already counted for this showing, so repeated keys add no weight.
#[derive(Default)]
struct Counted {
    open: bool,
    replay: bool,
}

struct HiddenCard {
    id: String,
    weights: Vec<(String, Option<f32>)>,
}

pub struct App {
    cards: HashMap<String, Card>,
    list: Vec<Card>,
    pub state: State,
    pack: Pack,
    lang: Option<String>,
    screen: Screen,
    sel: usize,
    t: f32,
    paused: bool,
    help: bool,
    note: String,
    /// New cards are on the way, so there is no need to repeat old ones.
    loading: bool,
    error: String,
    counted: Counted,
    from: usize,
    feed_resume: Option<(f32, bool, Counted, usize)>,
    undo: Option<HiddenCard>,
    quit: bool,
}

impl App {
    pub fn new(list: Vec<Card>, state: State, lang: Option<String>, loading: bool) -> Self {
        let cards: HashMap<_, _> = list.iter().map(|c| (c.id(), c.clone())).collect();
        let mut app = Self {
            cards, list, pack: Pack::default(), state, lang,
            screen: Screen::Feed, sel: 0, t: 0.0, paused: false, help: false,
            note: String::new(), loading, error: String::new(), counted: Counted::default(),
            from: 0, feed_resume: None, undo: None, quit: false,
        };
        if app.lang.is_none() {
            app.pack = app.state.pack.clone();
            // Cards may have disappeared since the last run.
            let old = std::mem::take(&mut app.pack.ids);
            let known = |i: &String| app.cards.contains_key(i) && !app.state.hidden.contains(i);
            app.pack.pos = old.iter().take(app.pack.pos).filter(|i| known(i)).count();
            app.pack.ids = old.into_iter().filter(|i| known(i)).collect();
        }
        app.start();
        app
    }

    /// Picks more cards when the current one is the last. The feed never ends:
    /// when everything has been seen, it starts over from the oldest.
    fn extend(&mut self) {
        if self.pack.pos + 1 < self.pack.ids.len() {
            return;
        }
        let seed = hash(&format!("{}/{}", now(), self.state.seen.len()));
        let shown = &self.pack.ids[self.pack.ids.len().saturating_sub(feed::APART)..];
        let before: Vec<&Card> = shown.iter().filter_map(|id| self.cards.get(id)).collect();
        let mut more = feed::pick(&self.list, &self.state, AHEAD, seed, self.lang.as_deref(), &before);
        if self.loading {
            more.retain(|id| !self.state.seen.contains_key(id));
        }
        // Keep browsing while the first search is slow or returns nothing.
        // Built-ins live in cards, outside the live reserve counted by unseen().
        if (more.is_empty() || (more.len() == 1 && more.first() == self.pack.ids.last()))
            && self.cards.len() > self.list.len()
            && let Some((id, _)) = self.cards.iter()
                .filter(|(id, c)| self.matches(c) && !c.is_story()
                    && !self.state.hidden.contains(*id) && !self.state.seen.contains_key(*id))
                .max_by_key(|(id, c)| (c.quality, std::cmp::Reverse(c.demo.len()), *id))
        {
            more = vec![id.clone()];
        }
        if more.len() > 1 && more.first() == self.pack.ids.last() {
            more.rotate_left(1);
        }
        self.pack.ids.append(&mut more);
        let cut = self.pack.pos.saturating_sub(HISTORY);
        self.pack.ids.drain(..cut);
        self.pack.pos -= cut;
    }

    fn matches(&self, c: &Card) -> bool {
        self.lang.as_ref().is_none_or(|l| c.lang.eq_ignore_ascii_case(l))
    }

    /// Unseen cards, counted up to `RESERVE`: this runs on every frame.
    fn unseen(&self) -> usize {
        self.list.iter().filter(|c| self.matches(c)).map(Card::id)
            .filter(|id| !self.state.seen.contains_key(id) && !self.state.hidden.contains(id)).take(RESERVE).count()
    }

    /// Adds a card found while the feed is running.
    fn add(&mut self, c: Card) {
        if self.list.iter().any(|o| o.id() == c.id()) {
            return;
        }
        self.cards.insert(c.id(), c.clone());
        self.list.push(c);
        // The cards ahead were picked from a smaller choice, so pick them again.
        while self.pack.ids.len() > self.pack.pos + 1
            && self.pack.ids.pop_if(|id| !self.state.seen.contains_key(id)).is_some() {}
        self.refill();
    }

    fn refill(&mut self) {
        if self.screen == Screen::Feed && self.current().is_none() {
            self.start();
        } else if !self.pack.ids.is_empty() {
            self.extend();
            self.sync();
        }
    }

    fn sync(&mut self) {
        if self.lang.is_none() {
            self.state.pack = self.pack.clone();
        }
    }

    /// Start showing the current card.
    fn start(&mut self) {
        self.t = 0.0;
        self.from = 0;
        self.paused = false;
        self.counted = Counted::default();
        if self.screen == Screen::Feed {
            if self.pack.pos >= self.pack.ids.len() {
                self.extend();
            }
            if let Some(id) = self.pack.ids.get(self.pack.pos) {
                self.state.mark_seen(id);
            }
            self.extend();
        }
        self.sync();
    }

    fn saved(&self) -> Vec<&Card> {
        self.state.saved.iter().rev().filter_map(|id| self.cards.get(id)).collect()
    }

    fn current(&self) -> Option<Card> {
        match self.screen {
            Screen::Feed => self.pack.ids.get(self.pack.pos).and_then(|i| self.cards.get(i)).cloned(),
            _ => self.saved().get(self.sel).map(|c| (*c).clone()),
        }
    }

    fn done(&self, c: &Card) -> bool {
        self.t >= Playback::new(&c.demo).total
    }

    pub fn tick(&mut self, dt: f32) {
        if !self.paused && !self.help && self.screen != Screen::Saved {
            self.t += dt;
        }
    }

    fn next(&mut self) {
        if self.screen == Screen::Feed {
            if let Some(c) = self.current() {
                // A quick skip is a weak signal: the project may be familiar already.
                let w = if self.done(&c) { 0.5 } else { -0.3 };
                self.state.signal(&c, w);
                self.pack.pos += 1;
                self.start();
            }
        } else if self.sel + 1 < self.saved().len() {
            self.sel += 1;
            self.start();
        }
    }

    fn back(&mut self) {
        let i = if self.screen == Screen::Feed { &mut self.pack.pos } else { &mut self.sel };
        if *i > 0 {
            *i -= 1;
            self.start();
        }
    }

    fn toggle_save(&mut self) {
        if let Some(c) = self.current() {
            let added = self.state.toggle_saved(&c);
            self.note = if added { "Saved" } else { "Removed from saved" }.into();
            let n = self.saved().len();
            if self.screen != Screen::Feed {
                self.sel = self.sel.min(n.saturating_sub(1));
                self.screen = Screen::Saved;
            }
        }
    }

    fn resume_feed(&mut self) {
        self.screen = Screen::Feed;
        if let Some((t, paused, counted, from)) = self.feed_resume.take() {
            self.t = t;
            self.paused = paused;
            self.counted = counted;
            self.from = from;
        }
        self.refill();
    }

    pub fn key(&mut self, k: KeyEvent) {
        self.note.clear();
        if is_quit(&k) {
            self.quit = true;
            return;
        }
        if self.help {
            self.help = false;
            return;
        }
        let code = match k.code {
            KeyCode::Char(c) => KeyCode::Char(latin(c)),
            c => c,
        };
        let undo = self.undo.take();
        match code {
            KeyCode::Char('u') if self.screen == Screen::Feed => {
                if let Some(hidden) = undo {
                    self.state.hidden.remove(&hidden.id);
                    for (tag, old) in hidden.weights {
                        if let Some(w) = old {
                            self.state.interests.insert(tag, w);
                        } else {
                            self.state.interests.remove(&tag);
                        }
                    }
                    self.pack.ids.insert(self.pack.pos, hidden.id);
                    self.start();
                }
            }
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Tab if self.screen == Screen::Feed => {
                self.feed_resume = Some((self.t, self.paused, std::mem::take(&mut self.counted), self.from));
                self.screen = Screen::Saved;
                self.sel = 0;
            }
            KeyCode::Tab => self.resume_feed(),
            KeyCode::Esc if self.screen == Screen::SavedCard => self.screen = Screen::Saved,
            KeyCode::Esc if self.screen == Screen::Saved => self.resume_feed(),
            KeyCode::Enter | KeyCode::PageUp | KeyCode::PageDown if self.screen != Screen::Saved => {
                self.from = match code {
                    KeyCode::PageDown => (self.from + 1).min(self.current().map_or(0, |c| c.demo.len().saturating_sub(1))),
                    KeyCode::PageUp => self.from.saturating_sub(1),
                    _ => 0,
                };
                if let Some(c) = self.current() {
                    self.t = Playback::new(&c.demo).total;
                    self.paused = false;
                }
            }
            KeyCode::Enter if self.screen == Screen::Saved && !self.saved().is_empty() => {
                self.screen = Screen::SavedCard;
                self.start();
            }
            KeyCode::Char('j') | KeyCode::Down => self.next(),
            KeyCode::Char('k') | KeyCode::Up => self.back(),
            KeyCode::Char('s') => self.toggle_save(),
            KeyCode::Char('o') => {
                if let Some(c) = self.current() {
                    self.note = match open_url(&c.url()) {
                        Ok(()) => format!("Opening {}", c.repo),
                        Err(_) => format!("Could not open a browser: {}", c.url()),
                    };
                    if !self.counted.open {
                        self.counted.open = true;
                        self.state.signal(&c, 2.0);
                    }
                }
            }
            KeyCode::Char('r') if self.screen != Screen::Saved => {
                if let Some(c) = self.current() {
                    if self.done(&c) && !self.counted.replay {
                        self.counted.replay = true;
                        self.state.signal(&c, 1.0);
                    }
                    self.from = 0;
                    self.t = 0.0;
                    self.paused = false;
                }
            }
            KeyCode::Char(' ') if self.screen != Screen::Saved => {
                if let Some(c) = self.current() {
                    if self.done(&c) { self.next() } else { self.paused = !self.paused }
                }
            }
            KeyCode::Char('x') if self.screen == Screen::Feed => {
                if let Some(c) = self.current() {
                    let id = c.id();
                    if self.state.hidden.insert(id.clone()) {
                        let weights = c.tags().into_iter().map(|tag| {
                            let old = self.state.interests.get(&tag).copied();
                            (tag, old)
                        }).collect();
                        self.undo = Some(HiddenCard { id: id.clone(), weights });
                        self.state.signal(&c, -3.0);
                    }
                    self.note = "Hidden. Press u to undo".into();
                    let earlier = self.pack.ids[..self.pack.pos].iter().filter(|i| **i == id).count();
                    self.pack.ids.retain(|i| *i != id);
                    self.pack.pos -= earlier;
                    self.start();
                }
            }
            _ => {}
        }
        self.sync();
    }

    pub fn draw(&self, f: &mut Frame) {
        let area = centered(f);
        let [head, body, foot] =
            Layout::vertical([Constraint::Length(2), Constraint::Min(0), Constraint::Length(2)]).areas(area);
        self.draw_head(f, head);
        if self.help {
            draw_help(f, body);
        } else {
            match (self.screen, self.current()) {
                (Screen::Saved, _) => self.draw_saved(f, body),
                (_, Some(c)) => self.draw_card(f, body, &c),
                (_, None) => self.draw_empty(f, body),
            }
        }
        let keys = match self.screen {
            _ if self.help => "any key  close",
            Screen::Saved => "↑↓ select   Enter watch   s remove   o GitHub   Tab feed   q quit",
            Screen::SavedCard => "↑↓ browse   Enter reveal   r replay   s remove   o GitHub   Esc list   q quit",
            Screen::Feed if self.current().is_none() => "Tab saved   q quit",
            Screen::Feed => "↓ next  ↑ back  Enter reveal  s save  x hide  o GitHub  Tab saved  ? help",
        };
        let line = if self.note.is_empty() {
            Line::from(keys).dark_gray()
        } else {
            Line::from(self.note.as_str()).fg(ACCENT)
        };
        f.render_widget(Paragraph::new(vec![Line::default(), line]), pad(foot));
    }

    fn draw_head(&self, f: &mut Frame, area: Rect) {
        let tab = |name: String, on: bool| {
            if on { Span::from(name).bold().underlined() } else { Span::from(name).dark_gray() }
        };
        let feed = self.screen == Screen::Feed;
        let mut left = vec![Span::from("▶ tadash   ").fg(ACCENT).bold(), tab("Feed".into(), feed), "   ".into()];
        left.push(tab(format!("Saved {}", self.saved().len()), !feed));
        if let Some(l) = &self.lang {
            left.push(Span::from(format!("   {l} only")).fg(ACCENT));
        }
        f.render_widget(Line::from(left), pad(area));
    }

    fn draw_card(&self, f: &mut Frame, area: Rect, c: &Card) {
        let area = pad(area);
        let hook_h = wrapped_height(&c.hook, area.width);
        let info = self.info(c);
        // The demo keeps at least eight lines; the text below gets the rest.
        let free = area.height.saturating_sub(hook_h + 3);
        let want = if self.done(c) {
            let width = area.width.saturating_sub(4).max(1) as usize;
            c.demo.iter().map(|l| unicode_width::UnicodeWidthStr::width(l.as_str())
                .div_ceil(width).max(1)).sum::<usize>().min(free as usize) as u16 + 2
        } else {
            c.demo.len() as u16 + 2
        };
        let info_h = info.iter().map(|l| wrapped_height(&l.to_string(), area.width)).sum::<u16>()
            .min(free.saturating_sub(want.min(10))).max(1);
        let demo_h = want.min(free.saturating_sub(info_h)).max(3);
        let [hook, _, demo, bar, _, below] = Layout::vertical([
            Constraint::Length(hook_h), Constraint::Length(1), Constraint::Length(demo_h),
            Constraint::Length(1), Constraint::Length(1), Constraint::Length(info_h),
        ]).areas(area);
        let star = if self.state.saved.contains(&c.id()) { "♥ " } else { "" };
        let title = Line::from(vec![Span::from(star).red(), Span::from(c.hook.as_str()).bold()]);
        f.render_widget(Paragraph::new(title).wrap(Wrap { trim: true }), hook);
        draw_demo(f, demo, c, self.t, self.from);

        let total = Playback::new(&c.demo).total;
        let w = bar.width as usize;
        let filled = ((self.t / total).min(1.0) * w as f32) as usize;
        f.render_widget(Line::from(vec![
            Span::from("━".repeat(filled)).fg(ACCENT),
            Span::from("─".repeat(w - filled)).dark_gray(),
        ]), bar);

        // The link is always there; what the project is about comes after the demo.
        let shown = if self.done(c) || self.screen == Screen::SavedCard { info.len() } else { 1 };
        let mut lines: Vec<Line> = info.into_iter().take(shown).collect();
        if self.paused {
            lines.push(Line::from("paused, press space to resume").dark_gray());
        }
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), below);
    }

    /// Link, description and facts, one line each.
    fn info(&self, c: &Card) -> Vec<Line<'static>> {
        let mut link = vec![Span::from(c.url()).fg(ACCENT).underlined()];
        for m in [&c.lang, &c.license] {
            if !m.is_empty() {
                link.push(Span::from(format!("  ·  {m}")).dark_gray());
            }
        }
        let mut lines = vec![Line::from(link)];
        if !c.about.is_empty() {
            lines.push(Line::from(c.about.clone()));
        }
        for fact in &c.facts {
            lines.push(Line::from(vec![Span::from("◆ ").fg(ACCENT), Span::from(fact.clone())]));
        }
        if c.fresh {
            lines.push(Line::from("Just found on GitHub, not reviewed by anyone").dark_gray());
        }
        lines
    }

    fn draw_saved(&self, f: &mut Frame, area: Rect) {
        let area = pad(area);
        let saved = self.saved();
        if saved.is_empty() {
            f.render_widget(Text::from("Nothing here yet. Press s on a card to save it.").dark_gray(), area);
            return;
        }
        let rows = (area.height as usize / 3).max(1);
        let from = (self.sel + 1).saturating_sub(rows);
        let mut lines = Vec::new();
        for (i, c) in saved.iter().enumerate().skip(from).take(rows) {
            let on = i == self.sel;
            let w = area.width.saturating_sub(2) as usize;
            let mark = Span::from(if on { "▌ " } else { "  " }).fg(ACCENT);
            let hook = Span::from(fit(&c.hook, w));
            lines.push(Line::from(vec![mark.clone(), if on { hook.bold() } else { hook }]));
            lines.push(Line::from(vec![mark, Span::from(fit(&format!("{}  {}", c.url(), c.lang), w)).dark_gray()]));
            lines.push(Line::default());
        }
        f.render_widget(Text::from(lines), area);
    }

    fn draw_empty(&self, f: &mut Frame, area: Rect) {
        let text = if self.loading {
            "Looking for projects on GitHub…"
        } else if !self.error.is_empty() {
            &format!("{}. Built-in cards work without a network: tadash --offline", self.error)
        } else if let Some(l) = &self.lang {
            &format!("No new {l} projects right now. Tadash looks again every minute")
        } else {
            "No cards to show. Add some: tadash add owner/project, then tadash review"
        };
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), pad(area));
    }
}

fn pad(r: Rect) -> Rect {
    Rect { x: r.x + 2.min(r.width), width: r.width.saturating_sub(4), ..r }
}

fn draw_help(f: &mut Frame, area: Rect) {
    let rows = [
        ("↓ j", "next card"), ("↑ k", "previous card"),
        ("u", "undo the last hide immediately"), ("PgUp/Dn", "scroll demo by one line"),
        ("Enter", "reveal the demo and facts immediately"),
        ("space", "pause; at the end, next card"), ("r", "replay the demo"),
        ("s", "save or remove"), ("x", "not for me: hide and show less like this"),
        ("o", "open on GitHub"), ("Tab", "feed / saved"), ("q", "quit"),
    ];
    let mut lines: Vec<Line> = rows.iter()
        .map(|(k, v)| Line::from(vec![Span::from(format!("{k:<9}")).fg(ACCENT).bold(), Span::from(*v)]))
        .collect();
    lines.push(Line::default());
    lines.push(Line::from("Demos come from project READMEs. No third-party code is ever run.").dark_gray());
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), pad(area));
}

fn open_url(url: &str) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let (bin, args): (_, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    let mut child = Command::new(bin).args(args).arg(url)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Looks for new projects in the background while the feed is running:
/// quickly when cards are about to run out, slowly to fill the reserve.
struct Finder {
    rx: Option<Receiver<Result<Card>>>,
    next: Instant,
    next_calm: Instant,
    tries: usize,
    /// Cards that the current search has brought.
    got: usize,
    /// The last search found nothing new, so there is nothing to wait for.
    dry: bool,
    /// The current search has ended with an error.
    failed: bool,
}

impl Finder {
    fn poll(&mut self, app: &mut App, store: &Store) -> Result<()> {
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Ok(card)) => {
                    (self.got, self.dry) = (self.got + 1, false);
                    store.add_fresh(std::slice::from_ref(&card), &app.state)?;
                    app.error.clear();
                    app.add(card);
                }
                Ok(Err(e)) => {
                    app.error = e.to_string();
                    // An error is not an empty search: the connection may come back sooner.
                    self.failed = true;
                    self.next = Instant::now() + if app.error == LIMIT { RETRY } else { RECONNECT };
                    self.next_calm = self.next;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                    if self.got == 0 {
                        self.dry = true;
                        if !self.failed {
                            self.next = Instant::now() + RETRY;
                            self.next_calm = self.next;
                        }
                    }
                }
            }
        }
        let unseen = app.unseen();
        let due = match unseen {
            0..LOW => self.next,
            LOW..RESERVE => self.next_calm,
            _ => Instant::now() + RETRY,
        };
        if self.rx.is_none() && Instant::now() >= due {
            let seed = hash(&format!("{}/{}", now(), self.tries)) as usize;
            let what = [TOPICS[0], TOPICS[1], TOPICS[2 + seed % 3]].into_iter().enumerate().map(|(i, topic)| {
                (app.lang.clone().unwrap_or_else(|| LANGS[(seed + 3 * i) % LANGS.len()].into()), topic)
            }).collect::<Vec<_>>();
            // The first pages change all the time, so they rarely repeat.
            let page = if app.lang.is_some() { self.tries % 10 + 1 } else { seed / 8 % 5 + 1 };
            let skip: BTreeSet<String> = app.list.iter().map(|c| c.repo.clone())
                .chain(app.state.rejected.iter().cloned()).collect();
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                if let Err(e) = GitHub::new().fresh(&what, page, &skip, &tx) {
                    drop(tx.send(Err(e)));
                }
            });
            (self.rx, self.got, self.failed) = (Some(rx), 0, false);
            self.next = Instant::now() + PAUSE;
            self.next_calm = Instant::now() + CALM;
            self.tries += 1;
        }
        // After a failure or an empty search the feed repeats the cards it has.
        let loading = !self.dry && (self.rx.is_some() || app.error.is_empty() && unseen < LOW);
        if app.loading != loading {
            app.loading = loading;
            app.refill();
        }
        Ok(())
    }
}

/// Give a cold profile one matching demo while the first search runs.
fn warm_start(list: &mut Vec<Card>, all: &[Card], state: &State, lang: Option<&str>) {
    let eligible = |c: &Card| lang.is_none_or(|l| c.lang.eq_ignore_ascii_case(l))
        && !state.hidden.contains(&c.id());
    if list.iter().any(eligible) {
        return;
    }
    if let Some(c) = all.iter().filter(|c| eligible(c) && !c.is_story())
        .max_by_key(|c| (!state.seen.contains_key(&c.id()), c.quality, std::cmp::Reverse(c.demo.len())))
    {
        list.push(c.clone());
    }
}

pub fn run(store: &Store, lang: Option<String>, offline: bool) -> Result<()> {
    let all = store.catalog()?;
    let state = store.state()?;
    let mut list = if offline { all.clone() } else { store.own()? };
    if !offline {
        warm_start(&mut list, &all, &state, lang.as_deref());
    }
    let mut app = App::new(list, state, lang, !offline);
    // Saved built-in cards must still open in the live feed.
    for c in all {
        app.cards.entry(c.id()).or_insert(c);
    }
    app.refill();
    let mut finder = (!offline).then(|| Finder {
        rx: None, next: Instant::now(), next_calm: Instant::now(), tries: 0, got: 0, dry: false, failed: false,
    });
    let mut term = ratatui::init();
    let res = run_loop(&mut term, &mut app, store, &mut finder);
    ratatui::restore();
    res.and(store.save_state(&app.state))
}

fn run_loop(term: &mut DefaultTerminal, app: &mut App, store: &Store, finder: &mut Option<Finder>) -> Result<()> {
    let mut last = Instant::now();
    while !app.quit {
        if let Some(f) = finder {
            f.poll(app, store)?;
        }
        term.draw(|f| app.draw(f))?;
        // Nothing to redraw once the animation ends, so wait for a key longer.
        let animating = !app.paused && app.current().is_some_and(|c| !app.done(&c));
        let wait = Duration::from_millis(if animating { 33 } else if app.loading { 100 } else { 500 });
        let key = if event::poll(wait)? { Some(event::read()?) } else { None };
        app.tick(last.elapsed().as_secs_f32());
        last = Instant::now();
        if let Some(Event::Key(k)) = key
            && k.kind != KeyEventKind::Release
        {
            app.key(k);
            store.save_state(&app.state)?;
        }
    }
    Ok(())
}

// ---------- review ----------

pub struct Reviewed {
    pub accepted: usize,
    pub rejected: usize,
    pub left: usize,
}

/// Candidate queue: y accepts, n rejects, e rewrites the hook.
pub fn review(store: &Store) -> Result<Reviewed> {
    let mut queue = store.queue()?;
    let mut state = store.state()?;
    let mut res = Reviewed { accepted: 0, rejected: 0, left: queue.len() };
    if queue.is_empty() {
        return Ok(res);
    }
    let mut term = ratatui::init();
    let out = review_loop(&mut term, store, &mut queue, &mut state, &mut res);
    ratatui::restore();
    res.left = queue.len();
    out.map(|()| res)
}

fn review_loop(
    term: &mut DefaultTerminal, store: &Store, queue: &mut Vec<Card>, state: &mut State, res: &mut Reviewed,
) -> Result<()> {
    let mut edit: Option<String> = None;
    while let Some(c) = queue.first().cloned() {
        term.draw(|f| draw_review(f, &c, queue.len(), edit.as_deref()))?;
        let Event::Key(k) = event::read()? else { continue };
        if k.kind == KeyEventKind::Release {
            continue;
        }
        if is_quit(&k) {
            break;
        }
        if let Some(text) = &mut edit {
            match k.code {
                KeyCode::Char(ch) => text.push(ch),
                KeyCode::Backspace => drop(text.pop()),
                KeyCode::Esc => edit = None,
                KeyCode::Enter => {
                    let t = text.trim().to_string();
                    if !t.is_empty() {
                        queue[0].hook = t;
                        store.save_queue(queue)?;
                    }
                    edit = None;
                }
                _ => {}
            }
            continue;
        }
        let KeyCode::Char(ch) = k.code else {
            if k.code == KeyCode::Esc { break } else { continue }
        };
        match latin(ch) {
            'y' => {
                store.accept(queue.remove(0))?;
                store.save_queue(queue)?;
                res.accepted += 1;
            }
            'n' => {
                state.rejected.insert(queue.remove(0).repo);
                store.save_state(state)?;
                store.save_queue(queue)?;
                res.rejected += 1;
            }
            'e' => edit = Some(c.hook.clone()),
            'l' => queue.rotate_left(1),
            'o' => drop(open_url(&c.url())),
            'q' => break,
            _ => {}
        }
    }
    Ok(())
}

fn draw_review(f: &mut Frame, c: &Card, left: usize, edit: Option<&str>) {
    let area = pad(centered(f));
    let demo_h = (c.demo.len() as u16 + 2).min(area.height.saturating_sub(9)).max(3);
    let [head, hook, demo, info, foot] = Layout::vertical([
        Constraint::Length(2), Constraint::Length(3), Constraint::Length(demo_h),
        Constraint::Min(0), Constraint::Length(1),
    ]).areas(area);
    f.render_widget(Line::from(format!("Review: {left} left, demo score {}/100", c.quality)).fg(ACCENT), head);
    let title = match edit {
        Some(t) => Line::from(vec![Span::from(t).bold(), Span::from("█").fg(ACCENT)]),
        None => Line::from(c.hook.as_str()).bold(),
    };
    f.render_widget(Paragraph::new(title).wrap(Wrap { trim: true }), hook);
    draw_demo(f, demo, c, f32::MAX, 0);
    let info_text = vec![Line::from(format!("{}  ·  {}  ·  {}", c.repo, c.lang, c.license)).fg(ACCENT), Line::from(c.about.as_str())];
    f.render_widget(Paragraph::new(info_text).wrap(Wrap { trim: true }), info);
    let keys = if edit.is_some() { "Enter save hook   Esc cancel" }
        else { "y accept   n reject   e edit hook   l later   o GitHub   q quit" };
    f.render_widget(Line::from(keys).dark_gray(), foot);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn card(i: usize) -> Card {
        Card {
            repo: format!("own/tool{i}"), hook: format!("Hook {i}"),
            demo: vec![format!("$ tool{i} run"), "✓ finished".into()],
            about: "About".into(), lang: "Rust".into(), topics: vec!["tui".into()],
            license: "MIT".into(), known: false, quality: 70,
            facts: vec!["Made on a Sunday".into()], fresh: false,
        }
    }
    fn app(n: usize) -> App {
        App::new((0..n).map(card).collect(), State::default(), None, false)
    }
    fn press(a: &mut App, keys: &str) {
        for c in keys.chars() {
            a.key(KeyEvent::from(KeyCode::Char(c)));
        }
    }
    fn screen(a: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| a.draw(f)).unwrap();
        t.backend().to_string()
    }

    #[test]
    fn link_is_always_shown_and_facts_after_the_demo() {
        let mut a = app(3);
        let url = a.current().unwrap().url();
        let s = screen(&a, 80, 24);
        assert!(s.contains(&url) && !s.contains("Sunday") && !s.contains("finished"), "{s}");
        a.tick(20.0);
        let s = screen(&a, 80, 24);
        assert!(s.contains(&url) && s.contains("Sunday") && s.contains("finished"), "{s}");
    }

    #[test]
    fn reveal_wraps_and_scrolls_then_replay_resets() {
        let mut c = card(1);
        c.demo.push(format!("{} final result", "a".repeat(75)));
        let mut a = App::new(vec![c], State::default(), None, false);
        press(&mut a, " ");
        a.key(KeyCode::Enter.into());
        let shown = screen(&a, 80, 24);
        assert!(shown.contains("final result") && shown.contains("Sunday") && !a.paused, "{shown}");
        a.key(KeyCode::PageDown.into());
        assert!(!screen(&a, 80, 24).contains("tool1 run"));
        a.key(KeyCode::PageUp.into());
        assert!(screen(&a, 80, 24).contains("tool1 run"));
        press(&mut a, "r");
        assert!(!screen(&a, 80, 24).contains("finished"));
    }

    #[test]
    fn saved_round_trip_preserves_paused_feed() {
        let mut a = app(3);
        a.tick(1.2);
        press(&mut a, "s ");
        let seen = a.state.seen.clone();
        for key in [KeyCode::Tab, KeyCode::Enter, KeyCode::Enter, KeyCode::Esc, KeyCode::Esc] {
            a.key(key.into());
        }
        a.tick(10.0);
        assert_eq!((a.screen, a.t, a.paused), (Screen::Feed, 1.2, true));
        assert_eq!(a.state.seen, seen);
    }

    #[test]
    fn hidden_cards_leave_history_and_cannot_be_penalized_twice() {
        let mut a = app(1);
        let id = a.current().unwrap().id();
        press(&mut a, "xkx");
        assert!(a.current().is_none());
        assert_eq!(a.state.interests["rust"], -3.0);
        a.state.pack.ids.push(id);
        let b = App::new(a.list, a.state, None, false);
        assert!(b.current().is_none());
    }

    #[test]
    fn undo_restores_even_saturated_weights() {
        let mut a = app(3);
        let c = a.current();
        a.state.interests.insert("rust".into(), -9.0);
        let weights = a.state.interests.clone();
        press(&mut a, "xu");
        assert_eq!(a.current(), c);
        assert_eq!(a.state.interests, weights);
        assert!(a.state.hidden.is_empty());
    }

    #[test]
    fn cold_start_respects_filters_and_yields_to_live_cards() {
        let all = vec![card(1), card(2), Card { lang: "Go".into(), ..card(3) }];
        let mut state = State::default();
        state.hidden.insert(card(1).id());
        let mut list = vec![];
        warm_start(&mut list, &all, &state, Some("ruby"));
        assert!(list.is_empty());
        warm_start(&mut list, &all, &state, Some("rust"));
        assert_eq!(list, [card(2)]);
        let mut a = App::new(list, state, Some("rust".into()), true);
        assert_eq!(a.current(), Some(card(2)));
        a.add(card(4));
        press(&mut a, "j");
        assert_eq!(a.current(), Some(card(4)));
        let mut cached = vec![card(4)];
        warm_start(&mut cached, &all, &a.state, None);
        assert_eq!(cached, [card(4)]);
    }

    #[test]
    fn slow_search_falls_back_without_inflating_the_live_reserve() {
        let mut a = App::new(vec![card(1)], State::default(), None, true);
        a.cards.insert(card(2).id(), card(2));
        a.refill();
        assert_eq!(a.unseen(), 0);
        assert_eq!(a.pack.ids[1], card(2).id());
        a.add(card(3));
        press(&mut a, "j");
        assert_eq!(a.current(), Some(card(3)));
        press(&mut a, "j");
        assert_eq!(a.current(), Some(card(2)));
    }

    #[test]
    fn header_is_colored() {
        let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
        t.draw(|f| app(3).draw(f)).unwrap();
        assert_eq!(t.backend().buffer()[(2, 0)].fg, ACCENT);
    }

    #[test]
    fn save_twice_leaves_no_trace() {
        let mut a = app(3);
        press(&mut a, "s");
        assert_eq!(a.state.saved.len(), 1);
        assert_eq!(a.state.interests["tui"], 3.0);
        press(&mut a, "ы"); // the same key on a Russian layout
        assert!(a.state.saved.is_empty());
        assert_eq!(a.state.interests["tui"], 0.0);
    }

    #[test]
    fn feed_never_ends() {
        let mut a = app(12);
        let hidden = a.current().unwrap().id();
        press(&mut a, "x");
        let (mut shown, mut before) = (BTreeSet::new(), hidden.clone());
        for i in 0..500 {
            let id = a.current().unwrap().id();
            assert!(id != hidden && id != before, "step {i}");
            if i < 11 {
                assert!(shown.insert(id.clone()), "repeated too early: step {i}");
            }
            before = id;
            press(&mut a, "j");
        }
        assert_eq!(shown.len(), 11);
        assert!(a.pack.ids.len() <= HISTORY + 2 * AHEAD);
        press(&mut a, "k");
        assert_eq!(a.current().unwrap().id(), before);
    }

    #[test]
    fn new_cards_join_a_running_feed() {
        let mut a = App::new(vec![], State::default(), None, false);
        a.loading = true;
        assert!(screen(&a, 80, 24).contains("Looking for projects"));
        a.add(card(1));
        a.add(card(1));
        assert_eq!((a.list.len(), a.pack.ids.len()), (1, 1));
        // Nothing is repeated while new cards are on the way.
        press(&mut a, "j");
        assert!(a.current().is_none());
        a.add(card(2));
        assert_eq!(a.current().unwrap().repo, "own/tool2");
        // When the search has failed, old cards come back.
        press(&mut a, "j");
        a.loading = false;
        a.refill();
        assert_eq!(a.current().unwrap().repo, "own/tool1");
    }

    #[test]
    fn new_cards_change_the_order_ahead() {
        let mut a = app(3);
        press(&mut a, "jk");
        let ids = a.pack.ids[..2].to_vec();
        let last = Card { quality: 100, topics: vec!["story".into()], ..card(9) };
        a.add(last.clone());
        assert_eq!(a.pack.ids[..2], ids);
        press(&mut a, "jj");
        assert_eq!(a.current().unwrap().id(), last.id());
    }

    #[test]
    fn resumes_same_pack() {
        let mut a = app(12);
        press(&mut a, "jj");
        let id = a.current().unwrap().id();
        let b = App::new(a.list.clone(), a.state, None, false);
        assert_eq!(b.current().unwrap().id(), id);
        // A card that is gone does not break the feed.
        let left = b.list.iter().filter(|c| c.id() != id).cloned().collect();
        assert_ne!(App::new(left, b.state, None, false).current().unwrap().id(), id);
    }

    #[test]
    fn saved_screen() {
        let mut a = app(3);
        press(&mut a, "sjs");
        a.key(KeyEvent::from(KeyCode::Tab));
        assert_eq!(a.screen, Screen::Saved);
        press(&mut a, "j");
        a.key(KeyEvent::from(KeyCode::Enter));
        assert_eq!(a.screen, Screen::SavedCard);
        press(&mut a, "s");
        assert_eq!((a.state.saved.len(), a.sel, a.screen), (1, 0, Screen::Saved));
        press(&mut a, "s");
        assert!(screen(&a, 80, 24).contains("Nothing here yet"));
    }

    #[test]
    fn any_size_does_not_panic() {
        let mut a = app(2);
        for t in [0.0, 1.2, 20.0] {
            a.tick(t);
            for (w, h) in [(1, 1), (3, 5), (20, 8), (80, 24), (250, 70)] {
                screen(&a, w, h);
            }
        }
        for keys in ["?", "?j", "j", "\t"] {
            press(&mut a, keys);
            screen(&a, 10, 4);
        }
        screen(&App::new(vec![], State::default(), None, false), 40, 10);
    }

    #[test]
    fn fit_counts_columns() {
        assert_eq!(fit("abcde", 4), "abc…");
        assert_eq!(fit("日本語", 5), "日本…");
        assert_eq!(fit("ok", 2), "ok");
    }
}
