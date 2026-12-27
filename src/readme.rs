//! Extracts demos from a README. No LLM: a Markdown parser and rules.
use crate::card::{clean, is_cmd};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use std::collections::HashMap;

const MAX_LINES: usize = 18;

#[derive(Debug)]
pub struct Demo {
    pub hook: String,
    pub lines: Vec<String>,
    pub quality: u8,
}

struct Block {
    lang: String,
    text: String,
    /// The paragraph right before the block.
    lead: String,
}

fn blocks(md: &str) -> Vec<Block> {
    let (mut out, mut lead, mut buf) = (Vec::new(), String::new(), String::new());
    let mut lang = None;
    for ev in Parser::new(md) {
        match ev {
            Event::Start(Tag::CodeBlock(k)) => {
                lang = Some(match k {
                    CodeBlockKind::Fenced(l) => {
                        l.split([' ', ',']).next().unwrap_or("").to_lowercase()
                    }
                    CodeBlockKind::Indented => String::new(),
                });
                buf.clear();
            }
            Event::End(TagEnd::CodeBlock) => out.push(Block {
                lang: lang.take().unwrap_or_default(),
                text: std::mem::take(&mut buf),
                lead: std::mem::take(&mut lead),
            }),
            Event::Start(Tag::Paragraph | Tag::Heading { .. }) => buf.clear(),
            Event::End(TagEnd::Paragraph) => lead = std::mem::take(&mut buf),
            // A paragraph from the previous section does not belong to the new block.
            Event::End(TagEnd::Heading(_)) => {
                lead.clear();
                buf.clear();
            }
            Event::Text(t) | Event::Code(t) => buf.push_str(&t),
            Event::SoftBreak | Event::HardBreak => buf.push(' '),
            _ => {}
        }
    }
    out
}

/// Splits a block into lines and turns "❯ cmd" and "$ cmd" into "$ cmd".
/// When some prompt starts at the left edge, an indented one is part of the output.
fn normalized(text: &str) -> Vec<String> {
    let flush = text.lines().any(|l| l.starts_with("$ ") || l.starts_with("❯ "));
    text.lines().map(|l| normalize(l, flush)).collect()
}

fn normalize(line: &str, flush: bool) -> String {
    let l = clean(line.trim_end());
    if flush && l.starts_with(' ') {
        return l;
    }
    let t = l.trim_start();
    match t.strip_prefix("$ ").or_else(|| t.strip_prefix("❯ ")) {
        Some(cmd) => format!("$ {}", cmd.trim_start()),
        None => l,
    }
}

fn program(cmd: &str) -> &str {
    cmd.trim_start_matches("$ ")
        .split_whitespace()
        .find(|w| *w != "sudo" && *w != "time" && !w.contains('='))
        .map(|w| w.rsplit('/').next().unwrap_or(w))
        .unwrap_or("")
}

const COMMON: &[&str] = &[
    "git", "cd", "npm", "npx", "pnpm", "yarn", "cargo", "go", "pip", "pip3", "pipx", "uv", "uvx",
    "python", "python3", "brew", "curl", "wget", "docker", "kubectl", "make", "cat", "ls", "echo",
    "export", "mkdir", "cp", "mv", "rm", "chmod", "source", "tar", "apt", "apt-get", "pacman",
    "nix", "node", "bash", "sh", "#",
];

fn is_shell(lang: &str) -> bool {
    matches!(lang, "sh" | "bash" | "shell" | "zsh" | "console" | "shell-session" | "shellsession")
}

/// Names the tool is called by: the repository name and the most frequent
/// unfamiliar program in the examples (foldback runs as `fb`).
fn own_names(repo: &str, blocks: &[Block]) -> Vec<String> {
    let name = repo.rsplit('/').next().unwrap_or(repo).to_lowercase();
    let mut names = vec![name.clone()];
    for affix in ["-cli", "-rs", "-go", ".rs", ".py"] {
        if let Some(n) = name.strip_suffix(affix) {
            names.push(n.to_string());
        }
    }
    let mut freq: HashMap<String, usize> = HashMap::new();
    for b in blocks {
        for l in normalized(&b.text) {
            if is_cmd(&l) || is_shell(&b.lang) {
                let p = program(&l).to_lowercase();
                let word = p.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
                if !p.is_empty() && word && !COMMON.contains(&p.as_str()) {
                    *freq.entry(p).or_default() += 1;
                }
            }
        }
    }
    let top = freq.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)));
    if let Some((p, n)) = top
        && n >= 3
        && !names.contains(&p)
    {
        names.push(p);
    }
    names
}

fn is_setup(cmd: &str) -> bool {
    let c = cmd.trim_start_matches("$ ");
    let words: Vec<&str> = c.split_whitespace().collect();
    matches!(words.first(), Some(&("cd" | "git" | "brew" | "make" | "mkdir" | "export")))
        || words.iter().any(|w| {
            matches!(*w, "install" | "--help" | "-h" | "help" | "--version" | "version" | "-V")
        })
}

/// All usable demos, best first.
pub fn demos(md: &str, repo: &str, description: &str) -> Vec<Demo> {
    let bl = blocks(md);
    let names = own_names(repo, &bl);
    let mut out: Vec<Demo> = Vec::new();
    for (i, b) in bl.iter().enumerate() {
        let mut lines: Vec<String> = normalized(&b.text);
        if !lines.iter().any(|l| is_cmd(l)) {
            // The command is in one block, its output in the next one, introduced by "Output:".
            let single = is_shell(&b.lang) && lines.len() == 1 && !lines[0].starts_with('#');
            let next = bl.get(i + 1).filter(|n| {
                let l = n.lead.to_lowercase();
                matches!(n.lang.as_str(), "" | "text" | "txt" | "console" | "output")
                    && ["output", "print", "result", "produces"].iter().any(|w| l.contains(w))
            });
            let (true, Some(next)) = (single, next) else { continue };
            lines[0] = format!("$ {}", lines[0].trim_start());
            lines.extend(normalized(&next.text));
        }
        // Cut everything before the first command: window titles, comments.
        let start = lines.iter().position(|l| is_cmd(l)).unwrap_or(0);
        lines.drain(..start);
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        if let Some(quality) = score(&lines, &names) {
            if lines.len() > MAX_LINES {
                lines.truncate(MAX_LINES - 1);
                lines.push("… (output truncated)".into());
            }
            out.push(Demo { hook: hook(&b.lead, description, repo), lines, quality });
        }
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.quality));
    out
}

/// None means nothing to show: no output, a setup step or someone else's tool.
fn score(lines: &[String], names: &[String]) -> Option<u8> {
    let cmds: Vec<&String> = lines.iter().filter(|l| is_cmd(l)).collect();
    let output: Vec<&String> = lines
        .iter()
        .enumerate()
        .filter(|(i, l)| {
            let t = l.trim();
            // A continuation after "\\" or a command without "$" is not output yet.
            let continued = *i > 0 && lines[i - 1].ends_with('\\');
            let bare_cmd = t.contains(" -") && names.iter().any(|n| program(t) == n);
            !is_cmd(l) && !t.is_empty() && !t.starts_with('#') && !continued && !bare_cmd
        })
        .map(|(_, l)| l)
        .collect();
    if cmds.is_empty() || output.is_empty() || cmds.iter().all(|c| is_setup(c)) {
        return None;
    }
    // Help without --help is common in README usage blocks.
    let flags = output.iter().filter(|l| l.trim_start().starts_with('-')
        && l.trim_start().trim_start_matches('-').starts_with(char::is_alphanumeric)).count();
    let heading = output.iter().any(|l| matches!(
        l.trim().trim_end_matches(':').to_ascii_lowercase().as_str(),
        "options" | "flags" | "arguments" | "commands" | "available commands"
    ));
    if output[0].trim_start().to_ascii_lowercase().starts_with("usage:")
        || (heading && flags > 0) || (flags >= 2 && flags * 2 >= output.len())
        || cmds.iter().any(|c| c.to_ascii_lowercase().contains("[options]"))
    {
        return None;
    }
    let own = |s: &str| {
        let s = s.to_lowercase();
        s.split(|c: char| !(c.is_alphanumeric() || "-_".contains(c)))
            .any(|w| names.iter().any(|n| n == w))
    };
    if !lines.iter().any(|l| own(l)) {
        return None;
    }
    let mut q = 30i32;
    if cmds.iter().any(|c| own(c)) {
        q += 20;
    }
    q += match output.len() {
        1 => 5,
        2..=14 => 20,
        _ => 8,
    };
    let width = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    q += match width {
        0..=80 => 15,
        81..=100 => 8,
        _ => -10,
    };
    if output.iter().any(|l| l.contains(['✓', '✗', '✔', '│', '─', '█', '→', '●', '⚠'])) {
        q += 10;
    }
    if cmds[0].chars().count() > 90 {
        q -= 10;
    }
    if cmds.iter().any(|c| is_setup(c)) {
        q -= 15;
    }
    if cmds[0].contains(" | ") && output.len() <= 5 {
        q += 10;
    }
    if cmds.iter().any(|c| c.split_whitespace().any(|w| w.starts_with('<') && w.ends_with('>'))) {
        q -= 25;
    }
    if output.len() >= 4 && output.iter().all(|l| *l == output[0]) {
        q -= 20;
    }
    Some(q.clamp(0, 100) as u8)
}

fn hook(lead: &str, description: &str, repo: &str) -> String {
    let first = |s: &str| {
        let s = clean(s.trim());
        let end = s.find(". ").unwrap_or(s.len());
        s[..end].trim_end_matches(['.', ':']).trim().to_string()
    };
    let (l, d) = (first(lead), first(description));
    if (20..=90).contains(&l.chars().count()) {
        l
    } else if !d.is_empty() {
        d.chars().take(110).collect()
    } else {
        repo.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_with_output() {
        let md = "# x\nFind live hosts on the network:\n\n```console\n$ lanping -all\nFound 2 devices\n10.0.0.1 ok\n```\n";
        let d = demos(md, "me/lanping", "desc");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].hook, "Find live hosts on the network");
        assert_eq!(d[0].lines, ["$ lanping -all", "Found 2 devices", "10.0.0.1 ok"]);
    }

    #[test]
    fn rejects_install_foreign_and_silent() {
        for block in [
            "$ cargo install lanping\nInstalled lanping",
            "$ kubectl config get-contexts\nCURRENT NAME",
            "$ lanping -all",
            "$ lanping [options]\nOptions\n  -path string\n  -port int",
            "$ lanping\nUsage: lanping HOST",
            "$ lanping\nFlags:\n  --port int\n      port number",
            "$ lanping\n  -a   all\n  -b   brief",
            "$ lanping -all \\\n    --json",
            "$ lanping -all\nlanping -subnet 10.0.0.0/8",
        ] {
            let md = format!("```sh\n{block}\n```");
            assert!(demos(&md, "me/lanping", "").is_empty(), "{block}");
        }
    }

    #[test]
    fn concrete_pipeline_beats_placeholders_and_repetition() {
        let md = "```sh\n$ foo <file>\nresult\n```\n\n```sh\n$ echo abc | foo\nABC\n```\n\n```sh\n$ foo run\nok\nok\nok\nok\n```";
        let d = demos(md, "me/foo", "");
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].lines[0], "$ echo abc | foo");
        assert!(d[0].quality >= 75 && d[1].quality < 75);
    }

    #[test]
    fn output_in_next_block() {
        let md = "```sh\nfoo run\n```\nOutput:\n```\nall good\n```\n";
        assert_eq!(demos(md, "me/foo", "d")[0].lines, ["$ foo run", "all good"]);
        // Without an introduction the second block could be anything, such as a config.
        let md = "```sh\nfoo run\n```\nConfig file\n```\na = 1\n```\n";
        assert!(demos(md, "me/foo", "d").is_empty());
    }

    #[test]
    fn finds_short_binary_name() {
        let md = "```sh\nfb a\nfb b\n```\n```\n$ fb undo\nUndid 1\n```";
        assert_eq!(demos(md, "me/foldback", "d").len(), 1);
    }

    #[test]
    fn indented_prompt_in_output_is_not_a_command() {
        let md = "```\n$ oops\nSnapshot 12\n  $ rm -rf src\n```";
        assert_eq!(demos(md, "me/oops", "d")[0].lines[2], "  $ rm -rf src");
        // A block that is indented as a whole still works.
        let md = "```\n  $ oops\n  done\n```";
        assert_eq!(demos(md, "me/oops", "d")[0].lines[0], "$ oops");
    }

    #[test]
    fn long_output_is_marked() {
        let md = format!("```\n$ foo x\n{}```", "line\n".repeat(50));
        let d = demos(&md, "me/foo", "d");
        assert_eq!(d[0].lines.len(), MAX_LINES);
        assert!(d[0].lines.last().unwrap().contains("truncated"));
    }
}
