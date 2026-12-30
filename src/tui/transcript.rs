//! A task's feed. Settled output is laid out once per width, so a long transcript stays quick.
use super::{highlight, prose};
use super::text::*;
use crate::stream::{Entry, Kind};
use std::collections::HashMap;

const MAXIMUM: usize = 4_000;

#[derive(Default)]
struct Cache { key: (usize, bool), /** Entries already laid out for good. A run of steps at the end can still grow. */ settled: usize, rows: Vec<Line>, tail: Vec<Line>, seen: usize }

#[derive(Default)]
pub struct Transcript { pub entries: Vec<Entry>, cache: Cache }

fn is_step(entry: &Entry) -> bool { matches!(entry.kind, Kind::Tool | Kind::Result | Kind::Lifecycle) }
fn is_empty_step(entry: &Entry) -> bool { entry.kind == Kind::Lifecycle && entry.title == "Session started" }
fn body(entry: &Entry) -> &str { if entry.detail.is_empty() { &entry.title } else { &entry.detail } }

impl Transcript {
    pub fn append(&mut self, new: Vec<Entry>) {
        self.entries.extend(new);
        if self.entries.len() > MAXIMUM { self.entries.drain(..self.entries.len() - MAXIMUM); self.cache = Cache::default(); }
    }

    /// When the current turn began.
    pub fn turn_start(&self) -> Option<f64> { self.entries.iter().rev().find(|e| e.kind == Kind::Lifecycle && (e.title.starts_with("Started") || e.title.starts_with("Resumed"))).or(self.entries.first()).map(|e| e.date) }
    /// The agent's replies, newest first.
    pub fn replies(&self) -> impl Iterator<Item = &str> { self.entries.iter().rev().filter(|e| e.kind == Kind::Message).map(body) }

    /// Brings the layout up to date and returns how many rows there are.
    pub fn layout(&mut self, width: usize, all: bool) -> usize {
        if self.cache.key != (width, all) || self.cache.settled > self.entries.len() { self.cache = Cache { key: (width, all), ..Cache::default() }; }
        let cache = &mut self.cache;
        while cache.settled < self.entries.len() {
            let start = cache.settled;
            if !is_step(&self.entries[start]) { add(block(&self.entries[start], width, all), &mut cache.rows); cache.settled += 1; continue; }
            let Some(end) = self.entries[start..].iter().position(|e| !is_step(e)).map(|n| start + n) else {
                if cache.seen != self.entries.len() {
                    cache.seen = self.entries.len();
                    cache.tail = steps(&self.entries[start..], width, all, true);
                    if !cache.tail.is_empty() && !cache.rows.is_empty() { cache.tail.insert(0, blank()); }
                }
                return cache.rows.len() + cache.tail.len();
            };
            add(steps(&self.entries[start..end], width, all, false), &mut cache.rows);
            cache.settled = end;
            cache.tail.clear();
        }
        cache.tail.clear();
        cache.rows.len()
    }

    /// The rows of the last `layout`.
    pub fn row(&self, index: usize) -> Option<&Line> { self.cache.rows.get(index).or_else(|| self.cache.tail.get(index - self.cache.rows.len().min(index))) }

    /// The whole conversation as Markdown, without tool output.
    pub fn markdown(&self, title_text: &str, summary: Option<&str>) -> String {
        let (mut parts, mut run): (Vec<String>, Vec<&Entry>) = (vec![format!("# {}", title(title_text))], vec![]);
        for entry in &self.entries {
            if entry.kind == Kind::Tool { run.push(entry); continue; }
            if matches!(entry.kind, Kind::Lifecycle | Kind::Result) { continue; }
            if !run.is_empty() { parts.push(format!("_{}_", counted(run.drain(..)))); }
            let text = crate::util::clean(body(entry));
            parts.push(match entry.kind { Kind::Person => format!("**You**\n\n{text}"), Kind::Message => format!("**Agent**\n\n{text}"), Kind::Outcome => format!("**{}**\n\n{}", title(&entry.title), crate::util::clean(&entry.detail)).trim_end().into(), _ => format!("> {}", title(&entry.title)) });
        }
        if !run.is_empty() { parts.push(format!("_{}_", counted(run.into_iter()))); }
        if let Some(summary) = summary.filter(|s| !s.is_empty() && !parts.iter().any(|p| p.contains(*s))) { parts.push(format!("## Result\n\n{}", crate::util::clean(summary))); }
        parts.join("\n\n") + "\n"
    }
}

fn add(new: Vec<Line>, rows: &mut Vec<Line>) {
    if new.is_empty() { return; }
    if !rows.is_empty() { rows.push(blank()); }
    rows.extend(new);
}

/// While the agent works, the latest steps are listed. Afterwards a long run of them becomes one row.
pub fn steps(entries: &[Entry], width: usize, all: bool, live: bool) -> Vec<Line> {
    if all { return entries.iter().flat_map(|e| block(e, width, true)).collect(); }
    const LIMIT: usize = 4;
    let mut rows: Vec<Line> = entries.iter().filter(|e| e.kind == Kind::Lifecycle).flat_map(|e| block(e, width, false)).collect();
    let tools: Vec<&Entry> = entries.iter().filter(|e| e.kind == Kind::Tool).collect();
    let failures = entries.iter().filter(|e| e.failed()).count();
    let hidden = if tools.len() <= LIMIT { 0 } else if live { tools.len() - LIMIT + 1 } else { tools.len() };
    if hidden > 0 {
        let mut spans = vec![span("  ⎿ ", FAINT), span(counted(tools[..hidden].iter().copied()), FAINT)];
        if failures > 0 && !live { spans.push(span(format!(" · {failures} failed"), ink(Color::Red))); }
        rows.push(row(spans).truncated(width - 1));
    }
    if hidden == 0 && failures > 0 {
        // Few enough to show each failure under the step it belongs to.
        rows.extend(entries.iter().filter(|e| e.kind != Kind::Lifecycle).flat_map(|e| block(e, width, false)));
        return rows;
    }
    rows.extend(tools[hidden..].iter().flat_map(|e| block(e, width, false)));
    if live && let Some(last) = entries.iter().rev().find(|e| e.kind == Kind::Result).filter(|e| e.failed()) { rows.extend(block(last, width, false)); }
    rows
}

/// The first word of a step, and what it is about.
fn verb(entry: &Entry) -> (&str, &str) {
    let end = entry.title.find([':', ' ']).unwrap_or(entry.title.len());
    let (verb, rest) = entry.title.split_at(end);
    let rest = rest.trim_start_matches([':', ' ']);
    if verb == "Web" { ("Search", rest.strip_prefix("search:").map_or(rest, str::trim_start)) } else { (verb, rest) }
}

pub fn counted<'a>(tools: impl Iterator<Item = &'a Entry>) -> String {
    const KINDS: [(&str, &str, &str); 7] = [("Run", "command", "commands"), ("Read", "file read", "files read"), ("Edit", "edit", "edits"), ("Search", "search", "searches"), ("Fetch", "web lookup", "web lookups"), ("Subagent", "subagent", "subagents"), ("", "other step", "other steps")];
    let mut counts = [0; 7];
    for tool in tools {
        let name = match verb(tool).0 { "Write" => "Edit", _ if tool.title.starts_with("Web") => "Fetch", name => name };
        counts[KINDS.iter().position(|k| k.0 == name).unwrap_or(6)] += 1;
    }
    counts.iter().zip(KINDS).filter(|c| *c.0 > 0).map(|(n, k)| format!("{n} {}", if *n == 1 { k.1 } else { k.2 })).collect::<Vec<_>>().join(", ")
}

/// Claude Code reports the text it replaced, so an edit can be shown without asking for a diff.
fn edit(entry: &Entry) -> Option<(String, Vec<String>, Vec<String>)> {
    if !entry.title.starts_with("Edit ") || !entry.detail.starts_with('{') { return None; }
    let input: HashMap<String, serde_json::Value> = serde_json::from_str(&entry.detail).ok()?;
    let get = |key: &str| input.get(key)?.as_str();
    let rows = |text: &str| -> Vec<String> { if text.is_empty() { vec![] } else { text.split('\n').map(Into::into).collect() } };
    let (mut old, mut new) = (rows(get("old_string")?), rows(get("new_string")?));
    let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    (old, new) = (old.split_off(same), new.split_off(same));
    let same = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
    old.truncate(old.len() - same);
    new.truncate(new.len() - same);
    Some((get("file_path")?.into(), old, new))
}

pub fn block(entry: &Entry, width: usize, all: bool) -> Vec<Line> {
    match entry.kind {
        Kind::Person => {
            let mut rows: Vec<Line> = tidy(body(entry).trim()).split('\n').flat_map(|t| line(t, PLAIN).wrapped(width.saturating_sub(4), "")).collect();
            if !all && rows.len() > 8 { let more = rows.len() - 6; rows.truncate(6); rows.push(line(format!("… {more} more lines, ctrl+o shows them"), FAINT)); }
            prefixed(rows, span("› ", HEAD), "  ").into_iter().map(|r| r.tinted(Tint::Selected, width - 1)).collect()
        }
        Kind::Message => words(body(entry), span("● ", ACCENT), width, PLAIN),
        Kind::Tool => {
            let (verb, rest) = verb(entry);
            let color = match verb { "Edit" | "Write" => Color::Green, "Run" => Color::Yellow, "Subagent" | "Tool" => Color::Magenta, _ => Color::Cyan };
            let change = edit(entry);
            // The verbs share a column, so what each step worked on reads as a list.
            let mut spans = vec![span(pad(&title(verb), 7), ink(color)), span(title(rest), FAINT)];
            if let Some((_, old, new)) = &change { spans.extend([span(format!("  +{}", new.len()), ink(Color::Green)), span(format!(" -{}", old.len()), ink(Color::Red))]); }
            let made = row(spans);
            let mut rows = prefixed(if all { made.wrapped(width.saturating_sub(5), "       ") } else { vec![made.truncated(width.saturating_sub(5))] }, span("  ⎿ ", FAINT), "    ");
            if all && let Some((path, old, new)) = change {
                let language = highlight::language(&path);
                for (text, mark, tint, color) in [(old, "- ", Tint::Removed, Color::Red), (new, "+ ", Tint::Added, Color::Green)] {
                    rows.extend(text.iter().take(10).map(|t| row([vec![span("      ", PLAIN), span(mark, ink(color))], language.spans(&flat(t))].concat()).truncated(width - 1).tinted(tint, width - 1)));
                    if text.len() > 10 { rows.push(line(format!("      … {} more lines", text.len() - 10), FAINT)); }
                }
            }
            rows
        }
        Kind::Result if all || entry.failed() => {
            let style = if entry.failed() { ink(Color::Red) } else { FAINT };
            let text = tidy(body(entry));
            let (rows, limit): (Vec<&str>, usize) = (text.split('\n').filter(|t| !t.is_empty()).collect(), if all { 12 } else { 4 });
            let mut shown: Vec<Line> = rows.iter().take(limit).map(|t| line(*t, style).truncated(width.saturating_sub(7))).collect();
            if rows.len() > limit { shown.push(line(format!("… {} more lines", rows.len() - limit), FAINT)); }
            prefixed(shown, span("      ", PLAIN), "      ")
        }
        Kind::Result => vec![],
        Kind::Lifecycle => {
            if !all && is_empty_step(entry) { return vec![]; }
            let mut rows = vec![line(format!("· {}", title(&entry.title)), FAINT).truncated(width - 1)];
            if all && !entry.detail.is_empty() { rows.extend(words(&entry.detail, span("  ", PLAIN), width, FAINT)); }
            rows
        }
        Kind::Warning | Kind::Error => {
            let (mark, style) = if entry.kind == Kind::Error { ("✗ ", ink(Color::Red)) } else { ("! ", ink(Color::Yellow)) };
            let mut rows = line(format!("{mark}{}", title(&entry.title)), style).wrapped(width - 1, "  ");
            if !entry.detail.is_empty() && entry.detail != entry.title { rows.extend(words(&entry.detail, span("  ", PLAIN), width, FAINT)); }
            rows
        }
        Kind::Outcome => {
            let mark = if entry.title.starts_with("The agent") { span("? ", ink(Color::Yellow)) } else { span("✓ ", ink(Color::Green)) };
            let mut rows = vec![row(vec![mark, span(title(&entry.title), STRONG)]).truncated(width - 1)];
            if !entry.detail.is_empty() { rows.extend(words(&entry.detail, span("  ", PLAIN), width, PLAIN)); }
            rows
        }
    }
}

pub fn words(text: &str, marker: Span, to: usize, base: Style) -> Vec<Line> {
    let rows = prose::lines(text.trim(), base, to.saturating_sub(3).max(8)).into_iter().flat_map(|l| { let indent = prose::hanging(&l); l.wrapped(to.saturating_sub(3), &indent) }).collect();
    let rest = " ".repeat(width(&marker.text));
    prefixed(rows, marker, &rest)
}

fn prefixed(rows: Vec<Line>, first: Span, rest: &str) -> Vec<Line> { rows.into_iter().enumerate().map(|(n, r)| r.after(if n == 0 { first.clone() } else { span(rest, PLAIN) })).collect() }

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(title: &str) -> Entry { Entry::new(Kind::Tool, title, "") }
    fn shown(t: &mut Transcript, all: bool) -> Vec<String> { (0..t.layout(60, all)).map(|n| t.row(n).unwrap().text().trim_end().to_string()).collect() }

    #[test]
    fn a_long_run_of_steps_becomes_one_row_when_it_ends() {
        let mut t = Transcript::default();
        t.append(vec![Entry::new(Kind::Person, "", "fix it")]);
        t.append((0..5).map(|n| tool(&format!("Run: test {n}"))).collect());
        assert_eq!(shown(&mut t, false), ["› fix it", "", "  ⎿ 2 commands", "  ⎿ Run    test 2", "  ⎿ Run    test 3", "  ⎿ Run    test 4"]);
        t.append(vec![Entry::new(Kind::Result, "Tool failed", "no"), Entry::new(Kind::Message, "", "Done.")]);
        assert_eq!(shown(&mut t, false), ["› fix it", "", "  ⎿ 5 commands · 1 failed", "", "● Done."]);
        assert_eq!(shown(&mut t, true).len(), 10);
    }

    #[test]
    fn an_edit_shows_its_size_and_its_rows() {
        let detail = r#"{"file_path":"/a/x.rs","old_string":"a\nb\nc","new_string":"a\nB\nB2\nc"}"#;
        let entry = Entry::new(Kind::Tool, "Edit x.rs", detail);
        assert_eq!(block(&entry, 60, false)[0].text(), "  ⎿ Edit   x.rs  +2 -1");
        assert_eq!(block(&entry, 60, true).iter().map(|l| l.text().trim_end().to_string()).collect::<Vec<_>>()[1..], ["      - b", "      + B", "      + B2"]);
    }

    #[test]
    fn the_export_names_who_said_what() {
        let mut t = Transcript::default();
        t.append(vec![Entry::new(Kind::Person, "", "hi"), tool("Read a"), tool("Web search: b"), Entry::new(Kind::Message, "", "yes")]);
        assert_eq!(t.markdown("T", Some("yes")), "# T\n\n**You**\n\nhi\n\n_1 file read, 1 web lookup_\n\n**Agent**\n\nyes\n");
    }
}
