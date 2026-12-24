use crate::card::{Card, hash, is_cmd};
use crate::feed;
use crate::store::{Pack, State, Store, today};
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

pub const PACK: usize = 10;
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
fn draw_demo(f: &mut Frame, area: Rect, card: &Card, t: f32) {
    let play = Playback::new(&card.demo);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Color::DarkGray);
    let inner = block.inner(area);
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
    let (ru, en) = ("йукенщывфолдячсмть", "qertyosdajklzxcvnm");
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
    counted: Counted,
    quit: bool,
}

impl App {
    pub fn new(list: Vec<Card>, state: State, lang: Option<String>) -> Self {
        let cards: HashMap<_, _> = list.iter().map(|c| (c.id(), c.clone())).collect();
        let mut app = Self {
            cards, list, pack: Pack::default(), state, lang,
            screen: Screen::Feed, sel: 0, t: 0.0, paused: false, help: false,
            note: String::new(), counted: Counted::default(), quit: false,
        };
        let p = &app.state.pack;
        let usable = p.day == today() && !p.ids.is_empty() && p.ids.iter().all(|i| app.cards.contains_key(i));
        if app.lang.is_none() && usable {
            app.pack = p.clone();
            app.start();
        } else {
            app.new_pack();
        }
        app
    }

    fn new_pack(&mut self) {
        let day = today();
        let seed = hash(&format!("{day}/{}", self.state.seen.len()));
        let ids = feed::pick(&self.list, &self.state, PACK, seed, self.lang.as_deref());
        self.pack = Pack { day, ids, pos: 0 };
        self.start();
    }

    fn sync(&mut self) {
        if self.lang.is_none() {
            self.state.pack = self.pack.clone();
        }
    }

    /// Start showing the current card.
    fn start(&mut self) {
        self.t = 0.0;
        self.paused = false;
        self.counted = Counted::default();
        if self.screen == Screen::Feed
            && let Some(id) = self.pack.ids.get(self.pack.pos)
        {
            self.state.seen.insert(id.clone(), today());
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
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Tab => {
                self.screen = if self.screen == Screen::Feed { Screen::Saved } else { Screen::Feed };
                self.sel = 0;
                self.start();
            }
            KeyCode::Esc if self.screen == Screen::SavedCard => self.screen = Screen::Saved,
            KeyCode::Esc if self.screen == Screen::Saved => {
                self.screen = Screen::Feed;
                self.start();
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
                    self.state.hidden.insert(c.id());
                    self.state.signal(&c, -3.0);
                    self.note = "Hidden. You will see less like this".into();
                    self.pack.pos += 1;
                    self.start();
                }
            }
            KeyCode::Char('m') if self.screen == Screen::Feed && self.current().is_none() => {
                self.new_pack()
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
                (_, None) => self.draw_end(f, body),
            }
        }
        let keys = match self.screen {
            _ if self.help => "any key  close",
            Screen::Saved => "↑↓ select   Enter watch   s remove   o GitHub   Tab feed   q quit",
            Screen::SavedCard => "↑↓ browse   r replay   s remove   o GitHub   Esc list   q quit",
            Screen::Feed if self.current().is_none() => "m more   ↑ back   Tab saved   q quit",
            Screen::Feed => "↓ next   ↑ back   s save   x not for me   o GitHub   Tab saved   ? all keys",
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
        if feed && self.current().is_some() {
            // Style the span, not the line: a line style would repaint the whole header.
            let n = Span::from(format!("{}/{}", self.pack.pos + 1, self.pack.ids.len())).dark_gray();
            f.render_widget(Line::from(n).right_aligned(), pad(area));
        }
    }

    fn draw_card(&self, f: &mut Frame, area: Rect, c: &Card) {
        let area = pad(area);
        let hook_h = wrapped_height(&c.hook, area.width);
        let demo_h = (c.demo.len() as u16 + 2).min(area.height.saturating_sub(hook_h + 6)).max(3);
        let [hook, _, demo, bar, _, info] = Layout::vertical([
            Constraint::Length(hook_h), Constraint::Length(1), Constraint::Length(demo_h),
            Constraint::Length(1), Constraint::Length(1), Constraint::Length(3),
        ]).areas(area);
        let star = if self.state.saved.contains(&c.id()) { "♥ " } else { "" };
        let title = Line::from(vec![Span::from(star).red(), Span::from(c.hook.as_str()).bold()]);
        f.render_widget(Paragraph::new(title).wrap(Wrap { trim: true }), hook);
        draw_demo(f, demo, c, self.t);

        let total = Playback::new(&c.demo).total;
        let w = bar.width as usize;
        let filled = ((self.t / total).min(1.0) * w as f32) as usize;
        f.render_widget(Line::from(vec![
            Span::from("━".repeat(filled)).fg(ACCENT),
            Span::from("─".repeat(w - filled)).dark_gray(),
        ]), bar);

        // The project name is revealed after the demo.
        let text = if self.done(c) || self.screen == Screen::SavedCard {
            let mut meta = vec![Span::from(c.repo.clone()).fg(ACCENT).bold()];
            for m in [&c.lang, &c.license] {
                if !m.is_empty() {
                    meta.push(Span::from(format!("  ·  {m}")).dark_gray());
                }
            }
            Text::from(vec![Line::from(meta), Line::from(c.about.clone())])
        } else if self.paused {
            Text::from("paused, press space to resume").dark_gray()
        } else {
            Text::from("what is this project?").dark_gray()
        };
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), info);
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
            lines.push(Line::from(vec![mark, Span::from(fit(&format!("{}  {}", c.repo, c.lang), w)).dark_gray()]));
            lines.push(Line::default());
        }
        f.render_widget(Text::from(lines), area);
    }

    fn draw_end(&self, f: &mut Frame, area: Rect) {
        let kept = self.pack.ids.iter().filter(|i| self.state.saved.contains(i)).count();
        let mut top: Vec<_> = self.state.interests.iter().filter(|(_, w)| **w > 0.9).collect();
        top.sort_by(|a, b| b.1.total_cmp(a.1));
        let mut lines = if self.pack.ids.is_empty() {
            vec![Line::from("No cards").bold(), Line::from("Add some: tadash add owner/project, then tadash review")]
        } else {
            vec![
                Line::from("That's all for today").bold(),
                Line::default(),
                Line::from(format!("Seen {}, saved {kept}", self.pack.ids.len())),
            ]
        };
        if !top.is_empty() {
            let names: Vec<&str> = top.iter().take(5).map(|(t, _)| t.as_str()).collect();
            lines.push(Line::from(format!("You seem to like: {}", names.join(", "))));
        }
        lines.push(Line::default());
        lines.push(Line::from("m: more cards, tuned to your reactions").fg(ACCENT));
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), pad(area));
    }
}

fn pad(r: Rect) -> Rect {
    Rect { x: r.x + 2.min(r.width), width: r.width.saturating_sub(4), ..r }
}

fn draw_help(f: &mut Frame, area: Rect) {
    let rows = [
        ("↓ j", "next card"), ("↑ k", "previous card"),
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

pub fn run(store: &Store, cards: Vec<Card>, lang: Option<String>) -> Result<()> {
    let mut app = App::new(cards, store.state()?, lang);
    let mut term = ratatui::init();
    let res = run_loop(&mut term, &mut app, store);
    ratatui::restore();
    res.and(store.save_state(&app.state))
}

fn run_loop(term: &mut DefaultTerminal, app: &mut App, store: &Store) -> Result<()> {
    let mut last = Instant::now();
    while !app.quit {
        term.draw(|f| app.draw(f))?;
        // Nothing to redraw once the animation ends, so wait for a key longer.
        let animating = !app.paused && app.current().is_some_and(|c| !app.done(&c));
        let wait = Duration::from_millis(if animating { 33 } else { 500 });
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
    draw_demo(f, demo, c, f32::MAX);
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
        }
    }
    fn app(n: usize) -> App {
        App::new((0..n).map(card).collect(), State::default(), None)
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
    fn name_is_revealed_after_demo() {
        let mut a = app(3);
        let repo = a.current().unwrap().repo;
        let s = screen(&a, 80, 24);
        assert!(!s.contains(&repo) && !s.contains("finished"), "{s}");
        a.tick(20.0);
        let s = screen(&a, 80, 24);
        assert!(s.contains(&repo) && s.contains("finished"), "{s}");
    }

    #[test]
    fn counter_does_not_repaint_the_header() {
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
    fn hide_end_and_more() {
        let mut a = app(12);
        let hidden = a.current().unwrap().id();
        press(&mut a, "x");
        press(&mut a, "jjjjjjjjj");
        assert!(a.current().is_none());
        assert!(screen(&a, 80, 24).contains("That's all for today"));
        press(&mut a, "m");
        assert!(a.current().is_some());
        assert!(!a.pack.ids.contains(&hidden));
    }

    #[test]
    fn resumes_same_pack() {
        let mut a = app(12);
        press(&mut a, "jj");
        let id = a.current().unwrap().id();
        let b = App::new(a.list.clone(), a.state, None);
        assert_eq!(b.current().unwrap().id(), id);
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
        screen(&App::new(vec![], State::default(), None), 40, 10);
    }

    #[test]
    fn fit_counts_columns() {
        assert_eq!(fit("abcde", 4), "abc…");
        assert_eq!(fit("日本語", 5), "日本…");
        assert_eq!(fit("ok", 2), "ok");
    }
}
