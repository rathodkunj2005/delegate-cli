//! Draws the model. Every row is made here; nothing else decides how things look.
use super::catalog;
use super::model::*;
use super::prose;
use super::review::Document;
use super::text::*;
use crate::protocol::*;
use crate::util::{now, plural};
use uuid::Uuid;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame { pub rows: Vec<Line>, pub cursor: Option<(usize, usize)> }
impl Frame { pub fn text(&self) -> String { self.rows.iter().map(|r| r.text().trim_end().to_string()).collect::<Vec<_>>().join("\n") } }

pub const GROUPS: [(Group, &str); 5] = [(Group::NeedsYou, "Needs you"), (Group::Working, "Running"), (Group::Review, "Review"), (Group::Todo, "Ready"), (Group::Done, "Done")];
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub const KEYS: [(&str, &str); 23] = [
    ("ctrl+b", "projects on the left: go there, then put them away"),
    ("ctrl+l", "what the open task changed, live, on the right"),
    ("ctrl+t", "a terminal in this folder, at the bottom"),
    ("ctrl+f", "jump to a task, project or action"),
    ("ctrl+v", "open the cross-project review queue"),
    ("enter", "start a task, send a message, or open the selected task"),
    ("ctrl+j", "new line (also option+enter)"),
    ("/", "commands"),
    ("@", "name a file in this project"),
    ("!", "run a command in your own shell"),
    ("↑ ↓", "choose a task, or scroll the open one"),
    ("page keys", "scroll by half a screen"),
    ("tab", "switch agent for new tasks"),
    ("shift+tab", "plan first: approve a plan before any edits"),
    ("ctrl+o", "all projects, or full tool output"),
    ("ctrl+r", "search what you typed before"),
    ("ctrl+y", "next waiting task across projects; drafts stay here"),
    ("ctrl+p / n", "earlier messages"),
    ("ctrl+g", "write the message in your editor"),
    ("esc", "back"),
    ("?", "these keys"),
    ("ctrl+z", "pause this screen"),
    ("ctrl+c", "clear, then leave. Agents keep working"),
];

pub fn keys() -> impl Iterator<Item = (&'static str, &'static str)> { KEYS.into_iter().map(|(k, h)| (if k == "ctrl+v" && crate::platform::terminal::PASTE_KEY_TAKEN { "/reviews" } else { k }, h)) }

pub fn render(model: &mut Model) -> Frame {
    model.relayout();
    let main = main(model);
    let parts = model.parts;
    if parts == Parts::default() { return main; }
    let (window, height) = (model.window.0, model.height);
    let edge = |focus: Focus| span("│", if model.focus == focus { ACCENT } else { FAINT });
    let mut left = if parts.sidebar > 0 { sidebar(model, parts.sidebar - 1, height) } else { vec![] }.into_iter();
    let mut right = if parts.changes > 0 { changes(model, parts.changes - 1, height) } else { vec![] }.into_iter();
    let mut rows: Vec<Line> = main.rows.into_iter().chain(std::iter::repeat(blank())).take(height).map(|row| {
        let mut made = blank();
        if parts.sidebar > 0 { made = left.next().unwrap_or_default().fitted(parts.sidebar - 1); made.spans.push(edge(Focus::Sidebar)); }
        if parts.changes == 0 { return made.plus(row); }
        made = made.plus(row.fitted(model.width));
        made.spans.push(edge(Focus::Changes));
        made.plus(right.next().unwrap_or_default().truncated(parts.changes - 1))
    }).collect();
    let mut cursor = main.cursor.filter(|_| model.focus == Focus::Main).map(|(r, c)| (r, c + parts.sidebar));
    if parts.shell > 0 {
        let on = model.focus == Focus::Shell;
        let place = model.shell_folder().map_or("Opening…".into(), |f| short(&f, &model.home));
        let name = row(vec![span("── ", if on { ACCENT } else { FAINT }), span("Terminal ", if on { HEAD } else { FAINT }), span(format!("{} ", title(&place)), FAINT)]);
        let hint = if on { " ctrl+t closes it" } else { " ctrl+t goes there" };
        let room = window.saturating_sub(name.width() + self::width(hint) + 1);
        rows.push(name.plus(line("─".repeat(room), if on { ACCENT } else { FAINT })).plus(line(hint, FAINT)).truncated(window));
        let view = model.shell.as_ref();
        if on && model.overlay.is_none() { cursor = view.and_then(|v| v.cursor).filter(|c| c.0 + 1 < parts.shell && c.1 < window).map(|(r, c)| (r + height + 1, c)); }
        rows.extend(view.into_iter().flat_map(|v| v.lines.iter().cloned()).chain(std::iter::repeat(blank())).take(parts.shell - 1).map(|l| l.truncated(window)));
    }
    Frame { rows, cursor }
}

/// Projects, each with its tasks that are not finished.
fn sidebar(model: &Model, width: usize, height: usize) -> Vec<Line> {
    let (rows, now, on) = (model.sides(), model.side(), model.focus == Focus::Sidebar);
    let mut made = vec![Line::justified(line(" Projects", if on { HEAD } else { FAINT }), line(if on { "enter opens " } else { "ctrl+b " }, FAINT), width), blank()];
    let room = height.saturating_sub(made.len());
    let tasks = |id: Option<Uuid>| model.tasks().iter().filter(move |t| t.project_id == id);
    let drawn: Vec<Line> = rows.iter().map(|side| {
        let chosen = Some(*side) == now;
        let text = match side {
            Side::Project(id) => {
                let name = model.board.iter().flat_map(|b| &b.projects).find(|p| Some(p.id) == *id).map_or("No project".into(), |p| title(&p.name));
                let waiting = tasks(*id).filter(|t| model.attention(t).is_some()).count();
                Line::justified(row(vec![span(" ◆ ", if id.is_some() { ACCENT } else { FAINT }), span(name, STRONG)]), if waiting > 0 { line(format!("{waiting} "), ink(Color::Yellow)) } else { blank() }, width)
            }
            Side::Task(id) => match model.tasks().iter().find(|t| t.id == *id) {
                Some(task) => row(vec![span("   ", PLAIN), span(format!("{} ", symbol(task, spin(model))), style(task)), span(title(&task.title), if Some(*id) == model.open { STRONG } else { PLAIN })]).truncated(width),
                None => blank(),
            },
        };
        if chosen { text.tinted(Tint::Selected, width) } else { text }
    }).collect();
    let at = rows.iter().position(|r| Some(*r) == now).unwrap_or(0);
    let first = at.saturating_sub(room / 2).min(drawn.len().saturating_sub(room));
    made.extend(drawn.into_iter().skip(first).take(room));
    made
}

/// What the open task changed so far.
fn changes(model: &Model, width: usize, height: usize) -> Vec<Line> {
    let on = model.focus == Focus::Changes;
    let working = model.task().is_some_and(Task::is_working);
    let shown = model.changes.as_ref().filter(|c| Some(c.task) == model.open);
    let head = |right: Line| Line::justified(line(" Changes", if on { HEAD } else { FAINT }), right.plus(line(" ", PLAIN)), width);
    let note = |text: &str| line(text, FAINT).wrapped(width.saturating_sub(2), "").into_iter().map(|l| l.after(span(" ", PLAIN))).collect::<Vec<_>>();
    let (heading, body) = match shown.map(|c| (&c.document, c.scroll)) {
        None => (head(blank()), note("Reading the files…")),
        Some((Err(why), _)) => (head(blank()), note(&title(why))),
        Some((Ok(document), _)) if document.files.is_empty() => (head(blank()), note(if working { "No files changed yet. They appear here while the agent works." } else { "No files changed." })),
        Some((Ok(document), scroll)) => (head(document.summary()), (scroll..document.count()).take(height.saturating_sub(2)).map(|n| document.line(n, width)).collect()),
    };
    let mut rows = vec![heading, blank()];
    rows.extend(body);
    rows.truncate(height.saturating_sub(1));
    rows.resize(height.saturating_sub(1), blank());
    rows.push(line(if on { " ↑ ↓ scroll · n p file · enter review · ctrl+l closes" } else { " ctrl+l goes there" }, FAINT));
    rows
}

fn main(model: &mut Model) -> Frame {
    if let Some(Overlay::Review { document, scroll, .. }) = &model.overlay { return review(model, document, *scroll); }
    let (mut bottom, mut cursor) = bottom(model);
    // On a very short window the message box wins over everything above it.
    if bottom.len() > model.height { let excess = bottom.len() - model.height; bottom.drain(..excess); cursor = cursor.and_then(|(r, c)| Some((r.checked_sub(excess)?, c))); }
    let room = model.height - bottom.len();
    let mut rows = header(model);
    rows.truncate(room);
    let space = room - rows.len();
    let mut body = if model.open.is_none() { home(model, space) } else { task(model, space) };
    body.resize(space, blank());
    rows.extend(body);
    if let Some(frame) = model.intro && rows.len() > 1 { super::intro::cover(&mut rows[1..], model.width, frame); }
    rows.extend(bottom);
    Frame { rows: rows.into_iter().map(|r| r.truncated(model.width)).collect(), cursor: cursor.map(|(r, c)| (r + room, c)) }
}

// MARK: Pieces

pub fn spin(model: &Model) -> &'static str { SPINNER[model.frame % SPINNER.len()] }
pub fn short(path: &str, home: &str) -> String { match path.strip_prefix(home) { Some("") => "~".into(), Some(rest) if rest.starts_with(['/', '\\']) => format!("~{rest}"), _ => path.into() } }

pub fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match s { 0..60 => format!("{s}s"), 60..3_600 if s % 60 == 0 => format!("{}m", s / 60), 60..3_600 => format!("{}m {}s", s / 60, s % 60), _ => format!("{}h {}m", s / 3_600, s % 3_600 / 60) }
}
pub fn age(date: f64) -> String {
    let s = (now() - date).max(0.0) as u64;
    match s { 0..60 => "now".into(), 60..3_600 => format!("{}m", s / 60), 3_600..86_400 => format!("{}h", s / 3_600), _ => format!("{}d", s / 86_400) }
}

pub fn style(task: &Task) -> Style {
    match task.group() { Group::NeedsYou => ink(Color::Yellow), Group::Working if task.execution != Execution::Queued => ACCENT, Group::Review => PLAIN, _ => FAINT }
}
pub fn symbol(task: &Task, spinner: &'static str) -> &'static str {
    match task.group() {
        Group::NeedsYou => if task.execution == Execution::Failed { "✗" } else { "!" },
        Group::Working => if task.execution == Execution::Queued { "◌" } else { spinner },
        Group::Review => "✓", Group::Todo => "○", Group::Done => "·",
    }
}
pub fn headline(group: Group, count: usize) -> Line {
    let style = match group { Group::NeedsYou => Style { bold: true, ..ink(Color::Yellow) }, Group::Working => HEAD, Group::Review => STRONG, _ => FAINT };
    row(vec![span(format!("   {}", GROUPS.iter().find(|g| g.0 == group).map_or("", |g| g.1)), style), span(format!("  {count}"), FAINT)])
}

/// One task as a row: what it is on the left, who has it and where it stands on the right.
pub fn task_row(task: &Task, lead: Span, spinner: &'static str, selected: bool, place: bool, width: usize) -> Line {
    let place = if place { format!("{} · ", task.project.as_deref().map(title).unwrap_or_else(|| "Own folder".into())) } else { String::new() };
    let right = row(vec![span(format!("{place}{} · ", task.agent.map_or("Personal", Agent::name)), FAINT), span(task.status(), style(task)), span(format!(" · {}", age(task.updated_at)), FAINT)]);
    let left = row(vec![lead, span(format!("{} ", symbol(task, spinner)), style(task)), span(title(&task.title), if selected { STRONG } else { PLAIN })]);
    Line::justified(left, right, width)
}

fn folder(model: &Model) -> String {
    if !model.search.is_empty() { return format!("Tasks matching “{}” · esc to clear", title(&model.search)); }
    if model.shows_all { return "All projects".into(); }
    match &model.project {
        // The name is said only when the folder does not already say it.
        Some(p) => match p.folder() { Some(f) if f.rsplit(['/', '\\']).next() == Some(p.name.as_str()) => title(&short(f, &model.home)), Some(f) => format!("{}  {}", title(&p.name), title(&short(f, &model.home))), None => title(&p.name) },
        None => title(&short(&model.directory, &model.home)),
    }
}

/// Puts a dim dot between facts.
fn dotted(facts: Vec<Span>) -> Vec<Span> { facts.into_iter().enumerate().flat_map(|(n, f)| if n == 0 { vec![f] } else { vec![span(" · ", FAINT), f] }).collect() }

fn counts(model: &Model) -> (usize, usize) {
    let working = model.tasks().iter().filter(|t| model.group(t) == Group::Working).count();
    (working, model.tasks().iter().filter(|t| model.group(t) == Group::NeedsYou).count())
}
fn needs_you(count: usize) -> String { format!("{count} need{} you", if count == 1 { "s" } else { "" }) }

pub fn window_title(model: &Model) -> String {
    let (working, waiting) = counts(model);
    let facts: Vec<String> = [(waiting > 0).then(|| needs_you(waiting)), (working > 0).then(|| format!("{working} running"))].into_iter().flatten().collect();
    let place = model.task().map_or_else(|| folder(model), |t| title(&t.title).chars().take(60).collect());
    [(!facts.is_empty()).then(|| facts.join(" · ")), Some(place), Some("Delegate".into())].into_iter().flatten().collect::<Vec<_>>().join(" — ")
}

// MARK: Header

fn header(model: &Model) -> Vec<Line> {
    let width = model.width - 1;
    if let Some(task) = model.task() {
        let mut right = vec![span(format!("{} · ", task.agent.map_or("Personal", Agent::name)), FAINT), span(task.status(), style(task))];
        if task.is_working() { right.insert(0, span(format!("{} ", symbol(task, spin(model))), style(task))); }
        let place = [Some(task.project.clone().unwrap_or_else(|| "Own folder".into())), model.detail.as_ref().and_then(|d| d.branch.clone())].into_iter().flatten().map(|p| title(&p)).collect::<Vec<_>>().join(" · ");
        return vec![Line::justified(row(vec![span(" ‹ ", FAINT), span(title(&task.title), STRONG)]), row(right), width), line(format!("   {place}"), FAINT), blank()];
    }
    if model.open.is_some() { return vec![line(" ‹ Opening task…", FAINT), blank()]; }
    let (working, waiting) = counts(model);
    let mut right = vec![];
    if working > 0 { right.push(span(format!("{working} running"), ACCENT)); }
    if waiting > 0 { right.push(span(needs_you(waiting), ink(Color::Yellow))); }
    let mut right = dotted(right);
    if model.preferences.cat { right.push(span(format!("  {}", cat(model.frame, working, waiting)), FAINT)); }
    let mut rows = vec![Line::justified(row(vec![span(" ◆ ", HEAD), span("Delegate", STRONG), span(format!("  {}", folder(model)), FAINT)]), row(right), width)];
    if let Some(brief) = model.brief.as_ref().filter(|_| !model.tasks().is_empty()) {
        rows.push(row(vec![span(if brief.returning { "   SINCE LAST VISIT  " } else { "   AT OPEN  " }, HEAD), span(plural(brief.count, "task") + if brief.returning { " changed" } else { "" }, STRONG)]));
        if let Some(latest) = &brief.latest {
            let place = latest.project.as_ref().map(|p| format!("{} / ", title(p))).unwrap_or_default();
            rows.push(Line::justified(line(format!("   {place}{}", title(&latest.title)), PLAIN), line(latest.status(), style(latest)), width));
        }
    }
    rows.push(blank());
    rows
}

fn cat(frame: usize, working: usize, waiting: usize) -> &'static str {
    if waiting > 0 { ["=^o^=", "=^.^="][frame / 6 % 2] } else if working > 0 { ["=^.^= ~", "=^.^=  ~", "=^.^= ~", "=^-^=~"][frame / 4 % 4] } else { "=-.-= z" }
}

// MARK: Home

fn home(model: &Model, height: usize) -> Vec<Line> {
    if model.board.is_none() { return vec![line(format!("   {}", connection(model)), FAINT)]; }
    let scope = model.project.as_ref().map(|p| p.id);
    let tasks = model.visible();
    let (mut rows, mut selected): (Vec<Line>, (usize, usize)) = (vec![], (0, 0));
    for (group, _) in GROUPS {
        let members: Vec<&&Task> = tasks.iter().filter(|t| model.group(t) == group).collect();
        if members.is_empty() { continue; }
        if !rows.is_empty() { rows.push(blank()); }
        rows.push(headline(group, members.len()));
        for task in members {
            let (start, is_selected) = (rows.len(), Some(task.id) == model.selection);
            let mut block = vec![task_row(task, span(if is_selected { " ❯ " } else { "   " }, HEAD), spin(model), is_selected, model.shows_all || task.project_id != scope, model.width - 1)];
            if matches!(group, Group::Working | Group::NeedsYou) && let Some(activity) = task.activity.as_ref().filter(|a| !a.is_empty()) { block.push(line(format!("     ⎿ {}", title(activity)), FAINT).truncated(model.width - 1)); }
            if is_selected { block = block.into_iter().map(|l| l.tinted(Tint::Selected, model.width)).collect(); selected = (start, start + block.len()); }
            rows.extend(block);
        }
    }
    if rows.is_empty() { rows = welcome(model, height); }
    let hidden = model.hidden();
    if hidden > 0 { rows.extend([blank(), line(format!("   {hidden} more in other projects · ctrl+o to show"), FAINT)]); }
    if rows.len() > height {
        // Keep the selected task on screen, with its heading when there is room.
        let first = selected.0.saturating_sub(height / 2).min(rows.len() - height);
        rows = rows.split_off(first);
        rows.truncate(height);
    }
    rows
}

/// What a new person sees. It shrinks to one sentence when there is no room.
fn welcome(model: &Model, height: usize) -> Vec<Line> {
    if !model.search.is_empty() || model.width < 64 || height < 12 { return vec![line("   Nothing here yet. Describe what you want done and press enter.", FAINT)]; }
    let ready: Vec<&str> = model.usable().iter().map(|a| a.name()).collect();
    let agents = if !ready.is_empty() { row(vec![span("✓ ", ink(Color::Green)), span(format!("{} ready", ready.join(" and ")), FAINT)]) }
        else if model.is_looking() { line(format!("{} Checking which agents are ready…", spin(model)), FAINT) } else { line("No agent is signed in yet. Try /login", ink(Color::Yellow)) };
    let facts = [row(vec![span("Delegate", STRONG), span(format!(" {}", model.board.as_ref().map_or("", |b| &b.app_version)), FAINT)]), line("Hand work to agents. Review what comes back.", FAINT), agents, line("? shows the keys", FAINT)];
    let mut rows: Vec<Line> = ["  ▟▙  ", " ▟██▙ ", " ▜██▛ ", "  ▜▛  "].iter().zip(facts).map(|(art, fact)| fact.after(span(format!("  {art}   "), HEAD))).collect();
    rows.extend([blank(), line("   Try", FAINT)]);
    rows.extend([("fix the failing tests", "start a task here"), ("/both add a dark mode", "give it to every agent and compare"), ("/review", "find bugs in your changes"), ("/", "every command")]
        .map(|(typed, help)| row(vec![span("   › ", ACCENT), span(pad(typed, 26), PLAIN), span(help, FAINT)])));
    rows
}

fn connection(model: &Model) -> String { match &model.connection { Connection::Connecting(m) => format!("{} {m}", spin(model)), Connection::Lost(m) => m.clone(), Connection::Ready => String::new() } }

// MARK: Task

fn task(model: &mut Model, height: usize) -> Vec<Line> {
    let settled = model.transcript.layout(model.width - 1, model.shows_tools);
    let rest = task_state(model, settled > 0);
    let count = settled + rest.len();
    let end = count - (if model.scroll > 0 { model.scroll } else { model.unseen }).min(count.saturating_sub(height));
    (end.saturating_sub(height)..end).filter_map(|n| if n < settled { model.transcript.row(n) } else { rest.get(n - settled) }).map(|l| l.clone().after(span(" ", PLAIN))).collect()
}

pub fn maximum_scroll(model: &mut Model) -> usize {
    let room = model.height.saturating_sub(bottom(model).0.len() + header(model).len()).max(1);
    let settled = model.transcript.layout(model.width - 1, model.shows_tools);
    (settled + task_state(model, settled > 0).len()).saturating_sub(room)
}

/// A light that moves across the word, so a quiet agent still looks alive.
fn shimmer(text: &str, model: &Model) -> Vec<Span> {
    if !model.preferences.motion { return vec![span(text, FAINT)]; }
    let light = model.frame % (text.chars().count() + 8);
    text.chars().enumerate().map(|(n, c)| span(c, match n.abs_diff(light) { 0 => HEAD, 1 | 2 => ACCENT, _ => FAINT })).collect()
}

/// What stands under the transcript: a problem, the changed files, and what the agent is doing now.
fn task_state(model: &Model, has_transcript: bool) -> Vec<Line> {
    let Some(task) = model.task() else { return vec![] };
    let mut sections: Vec<Vec<Line>> = vec![];
    if let Some(detail) = &model.detail {
        if let Some(error) = detail.error.as_ref().filter(|e| !e.is_empty() && task.group() == Group::NeedsYou && !model.transcript.entries.iter().rev().take(3).any(|x| x.detail == **e)) {
            sections.push(row(vec![span("✗ ", ink(Color::Yellow)), span(title(error), PLAIN)]).wrapped(model.width - 2, "  "));
        }
        if task.state == State::Review && !detail.changed_files.is_empty() {
            let files = &detail.changed_files;
            let mut rows = vec![line(format!("{} changed", plural(files.len(), "file")), STRONG)];
            rows.extend(files.iter().take(8).map(|f| line(format!("  {}", title(f)), FAINT)));
            if files.len() > 8 { rows.push(line(format!("  … {} more", files.len() - 8), FAINT)); }
            sections.push(rows);
        }
        if detail.queued_messages > 0 { sections.push(vec![line(format!("{} waiting for the agent to finish this turn", plural(detail.queued_messages, "message")), FAINT)]); }
    }
    match task.execution {
        Execution::Running => {
            let elapsed = model.transcript.turn_start().map(|s| format!(" · {}", duration(now() - s))).unwrap_or_default();
            sections.push(vec![row([vec![span(format!("{} ", spin(model)), ACCENT)], shimmer("Working…", model), vec![span(format!("{elapsed} · /stop to stop"), FAINT)]].concat())]);
        }
        Execution::Queued => sections.push(vec![line(format!("◌ {}", queued(model, task)), FAINT)]),
        _ => {}
    }
    sections.into_iter().enumerate().flat_map(|(n, mut s)| { if n > 0 || has_transcript { s.insert(0, blank()); } s }).collect()
}

fn queued(model: &Model, task: &Task) -> String {
    let Some(board) = &model.board else { return "Queued".into() };
    if let Some(paused) = &board.paused { return paused.clone(); }
    if task.waiting.is_some() { return "Waiting for your answer".into(); }
    if board.running >= board.slots { format!("Queued. {} of {} agent slots are busy", board.running, board.slots) } else { "Starting…".into() }
}

// MARK: Bottom

fn rule(width: usize) -> Line { line("─".repeat(width), FAINT) }

/// A panel between two rules, with what the keys do underneath.
fn panel(width: usize, body: Vec<Line>, keys: &str) -> Vec<Line> { [vec![rule(width)], body, vec![rule(width), line(format!(" {keys}"), FAINT)]].concat() }
fn paragraphs(lines: Vec<Line>, width: usize) -> Vec<Line> { lines.into_iter().flat_map(|l| l.wrapped(width - 3, "  ")).map(|l| l.after(span(" ", PLAIN))).collect() }
fn page(all: Vec<Line>, scroll: usize, room: usize) -> (Vec<Line>, &'static str) {
    let keys = if all.len() > room { "↑ ↓ scroll · any other key closes" } else { "Press any key to close" };
    let first = scroll.min(all.len().saturating_sub(room));
    (all.into_iter().skip(first).take(room).collect(), keys)
}

fn bottom(model: &Model) -> (Vec<Line>, Option<(usize, usize)>) {
    let width = model.width;
    match &model.overlay {
        Some(Overlay::Help(scroll)) => { let (rows, keys) = page(help(model), *scroll, help_room(model)); return (panel(width, rows, keys), None); }
        Some(Overlay::Info { title: heading, lines, scroll }) => {
            let (mut rows, keys) = page(info_rows(lines, width), *scroll, info_room(model));
            rows.insert(0, line(format!(" {}", title(heading)), HEAD));
            return (panel(width, rows, keys), None);
        }
        Some(Overlay::Picker(picker)) => return (picker_rows(model, picker), None),
        Some(Overlay::Revision(_, draft)) => {
            let (layout, room) = (draft.layout(width.saturating_sub(4)), (model.height / 3).max(1));
            let first = (layout.row + 1).saturating_sub(room);
            let mut rows = vec![line(" Request changes", STRONG)];
            rows.extend(model.toast.iter().filter(|t| t.error).map(|t| line(format!(" ! {}", t.text), PLAIN)));
            let at = rows.len() + 1 + layout.row - first;
            rows.extend(layout.rows.into_iter().skip(first).take(room).map(|r| line(format!("   {r}"), PLAIN)));
            return (panel(width, rows, "enter send feedback · esc cancel"), Some((at, 3 + layout.column)));
        }
        Some(Overlay::Accept { effects, .. }) => {
            let effects = if effects.is_empty() { vec!["Mark this task done".to_string()] } else { effects.clone() };
            let rows = std::iter::once(line("Accept this change?", STRONG)).chain(effects.iter().map(|e| line(format!("• {}", title(e)), PLAIN))).collect();
            return (panel(width, paragraphs(rows, width), "y accept · n cancel"), None);
        }
        Some(Overlay::Confirm { question, lines, yes, .. }) => {
            let rows = std::iter::once(line(title(question), STRONG)).chain(lines.iter().map(|l| line(format!("• {}", title(l)), PLAIN))).collect();
            return (panel(width, paragraphs(rows, width), &format!("y {yes} · n cancel")), None);
        }
        Some(Overlay::Delete(_)) => return (panel(width, paragraphs(vec![line("Delete this task and its transcript?", STRONG), line("This cannot be undone. A folder with uncommitted work and its branch stay where they are.", FAINT)], width), "y delete · n cancel"), None),
        _ => {}
    }
    if model.editor.is_empty() {
        if let Some(a) = model.approval() {
            let mut rows = vec![line(format!("{} will run with “{}”", a.agent.name(), a.access), STRONG), line("First run at this access level. Your answer is remembered for later tasks.", FAINT), line(format!("Can write: {}", title(&a.writes)), PLAIN)];
            rows.extend(a.gaps.iter().map(|g| line(format!("• {}", title(g)), FAINT)));
            return (panel(width, paragraphs(rows, width), "y allow · n cancel the task · esc decide later"), None);
        }
        if let Some(s) = model.sharing() {
            let rows = vec![line(format!("More than one agent is working in {}", title(&s.project)), STRONG), line("They can see what the others are working on, so they avoid doing it twice. Their access stays the same.", PLAIN), line("The new agent waits for your answer. You are asked once per project.", FAINT)];
            return (panel(width, paragraphs(rows, width), "y share · n work on their own · esc decide later"), None);
        }
    }
    composer(model)
}

fn composer(model: &Model) -> (Vec<Line>, Option<(usize, usize)>) {
    let width = model.width;
    let mut rows = vec![];
    if model.toast.is_some() || model.question.is_some() { rows.push(blank()); }
    if let Some(toast) = &model.toast {
        let made = if toast.error { row(vec![span(" ✗ ", ink(Color::Red)), span(&toast.text, PLAIN)]) } else { line(format!(" {}", toast.text), FAINT) };
        rows.extend(made.wrapped(width - 1, "   ").into_iter().take(4));
    }
    if let Some(flow) = &model.question { rows.extend(question_rows(flow, width)); }
    let (edge, label) = frame(model);
    let border = |left: &str, right: &str, text: &str| { let text: String = text.chars().take(width - 2).collect(); line(format!("{left}{text}{}{right}", "─".repeat(width - 2 - self::width(&text))), edge) };
    rows.push(border("╭", "╮", &label));
    let layout = model.editor.layout(width.saturating_sub(6));
    let visible = layout.rows.len().min((model.height / 3).clamp(1, 8));
    let first = (layout.row + 1).saturating_sub(visible).min(layout.rows.len() - visible);
    let cursor = (rows.len() + layout.row - first, (4 + layout.column).min(width - 1));
    let boxed = |content: Line| { let content = content.truncated(width - 2); let space = width - 2 - content.width(); content.after(span("│", edge)).plus(row(vec![span(" ".repeat(space), PLAIN), span("│", edge)])) };
    let lit = Style { color: edge.color.or(Some(Color::Accent)), ..STRONG };
    if model.editor.is_empty() { rows.push(boxed(row(vec![span(" › ", lit), span(placeholder(model), FAINT)]))); }
    else {
        for (n, text) in layout.rows[first..first + visible].iter().enumerate() {
            let is_first = n == 0 && first == 0;
            let name = if !is_first { 0 } else if model.is_shell() { 1 } else if text.starts_with('/') { text.find(' ').unwrap_or(text.len()) } else { 0 };
            rows.push(boxed(row(vec![span(if is_first { " › " } else { "   " }, lit), span(&text[..name], lit), span(&text[name..], PLAIN)])));
        }
    }
    rows.push(border("╰", "╯", ""));
    let menu = model.menu();
    if menu.is_empty() { rows.push(footer(model)); return (rows, Some(cursor)); }
    let (index, room) = (model.menu_index.min(menu.len() - 1), menu.len().min(model.height / 3).max(3));
    let column = (menu.iter().map(|m| self::width(&m.label)).max().unwrap_or(0) + 2).clamp(12, 24);
    for (n, item) in menu.iter().enumerate().skip((index + 1).saturating_sub(room)).take(room) { rows.push(choice(&title(&item.label), &item.help, n == index, column, width)); }
    (rows, Some(cursor))
}

/// One row of a list: a name, then what it is.
fn choice(name: &str, help: &str, selected: bool, column: usize, width: usize) -> Line {
    let name = pad(name, column.max(self::width(name) + 1));
    let made = row(vec![span(if selected { " ❯ " } else { "   " }, HEAD), span(name, if selected { STRONG } else { PLAIN }), span(help, FAINT)]).truncated(width);
    if selected { made.tinted(Tint::Selected, width) } else { made }
}

/// The box around the message shows what enter will do.
fn frame(model: &Model) -> (Style, String) {
    if model.is_shell() { return (STRONG, "─ your shell ".into()); }
    if model.preferences.vim && model.vim.normal { return (ink(Color::Cyan), "─ normal ".into()); }
    if model.open.is_none() && model.plan_first { return (ink(Color::Magenta), "─ plan first ".into()); }
    if let Some(repeat) = model.repeating.as_ref().filter(|r| Some(r.task) == model.open) { return (ink(Color::Cyan), format!("─ repeats every {} ", duration(repeat.every))); }
    (if model.editor.is_empty() { FAINT } else { ACCENT }, String::new())
}

fn picker_rows(model: &Model, picker: &Picker) -> Vec<Line> {
    let (items, width, checklist) = (picker.matches(), model.width, picker.is_checklist());
    let index = picker.index.min(items.len().saturating_sub(1));
    let room = items.len().min(model.height / 2).min(model.height.saturating_sub(5)).max(1);
    let start = index.saturating_sub(room / 2).min(items.len().saturating_sub(room));
    let column = (picker.items.iter().take(400).map(|i| self::width(&i.label) + if checklist { 4 } else { 0 }).max().unwrap_or(0) + 2).clamp(10, (width / 2).max(16));
    let position = if items.len() > room { format!("{} of {}", index + 1, items.len()) } else { String::new() };
    let mut rows = vec![Line::justified(row(vec![span(format!(" {}", title(&picker.title)), HEAD), span(if picker.query.is_empty() { String::new() } else { format!("  {}", picker.query) }, STRONG)]), line(position, FAINT), width - 1)];
    if items.is_empty() { rows.push(line("   Nothing matches", FAINT)); }
    for (n, item) in items.iter().enumerate().skip(start).take(room) {
        let mark = match item.on { Some(true) => "[x] ", Some(false) => "[ ] ", None => "" };
        rows.push(choice(&line(format!("{mark}{}", item.label), PLAIN).truncated(column - 1).text(), &item.help, n == index, column, width));
    }
    panel(width, rows, if checklist { "space turns on or off · esc close" } else { "type to search · enter choose · esc close" })
}

pub fn info_rows(lines: &[String], width: usize) -> Vec<Line> {
    // A panel where every line is “name: fact” reads as a table.
    let facts: Vec<Option<(String, String)>> = lines.iter().map(|l| l.split_once(": ").map(|(a, b)| (title(a), title(b))).filter(|f| self::width(&f.0) <= 24)).collect();
    let made: Vec<Line> = if lines.len() > 1 && width >= 50 && facts.iter().all(Option::is_some) {
        let column = facts.iter().flatten().map(|f| self::width(&f.0)).max().unwrap_or(0) + 2;
        facts.into_iter().flatten().flat_map(|(a, b)| row(vec![span(pad(&a, column), FAINT), span(b, PLAIN)]).wrapped(width - 3, &" ".repeat(column))).collect()
    } else {
        lines.iter().flat_map(|l| {
            let text = flat(l);
            let mark = [("✓ ", ink(Color::Green)), ("✗ ", ink(Color::Red))].into_iter().find(|m| text.starts_with(m.0));
            match mark {
                Some((mark, style)) => vec![row(vec![span(mark, style), span(&text[mark.len()..], PLAIN)])],
                None => prose::lines(l, PLAIN, width - 3),
            }
        }).flat_map(|l| l.wrapped(width - 3, "  ")).collect()
    };
    made.into_iter().map(|l| l.after(span(" ", PLAIN)).truncated(width)).collect()
}
pub fn info_room(model: &Model) -> usize { model.height.saturating_sub(5).max(1) }
pub fn help_room(model: &Model) -> usize { model.height.saturating_sub(4).max(3) }

fn placeholder(model: &Model) -> &'static str {
    if let Some(flow) = &model.question { return if flow.current().options.is_empty() { "Type your answer" } else if flow.current().allows_custom_answer { "Choose above, or type your own answer" } else { "Choose an option above" }; }
    let Some(task) = model.task() else { return if model.open.is_none() { "What should get done?" } else { "" } };
    if model.is_put_off() { return "Press enter to see the question again"; }
    if model.detail.as_ref().is_some_and(|d| d.plan_ready) { return "/accept to start building, or say what to change in the plan"; }
    match task.group() {
        Group::Review => "/diff to review, /accept, or say what to change",
        Group::Working => "Send a message. The agent reads it after this turn",
        Group::Todo => "/start to run this, or add instructions and press enter",
        Group::NeedsYou if matches!(task.execution, Execution::Failed | Execution::Interrupted | Execution::Blocked) => "/start to try again, or say what to do differently",
        Group::NeedsYou if task.waiting.is_some() => "Answer the question first, or send a message for later",
        Group::NeedsYou => "Reply to the agent",
        Group::Done => "Ask for a follow-up",
    }
}

fn footer(model: &Model) -> Line {
    if model.board.is_some() && model.connection != Connection::Ready { return line(format!(" ! {}", connection(model)), PLAIN); }
    let shows = |item: &str| model.preferences.status.iter().any(|s| s == item);
    let mut facts: Vec<Span> = vec![];
    let mut add = |item: &str, text: Option<String>, style: Style| if let Some(text) = text.filter(|t| shows(item) && !t.is_empty()) { facts.push(span(title(&text), style)); };
    let waiting = !model.waiting().is_empty();
    let right = if let Some(id) = model.open {
        let detail = model.detail.as_ref().filter(|d| d.task.id == id);
        add("agent", model.task().and_then(|t| t.agent).map(|a| a.name().into()), PLAIN);
        add("model", Some(detail.and_then(|d| d.model.clone()).unwrap_or("default model".into())), FAINT);
        add("effort", detail.and_then(|d| d.effort.as_ref()).map(|e| format!("{e} effort")), FAINT);
        add("access", detail.map(|d| d.access.clone()), FAINT);
        add("folder", detail.and_then(|d| d.branch.clone()), FAINT);
        if model.scroll > 0 { "end newest output · esc back" } else if waiting { "ctrl+y next waiting · esc back" } else if model.shows_tools { "esc back · ctrl+o hide details · / commands" } else { "esc back · ctrl+o show details · / commands" }
    } else {
        if let Some(agent) = model.agent {
            add("agent", Some(agent.name().into()), PLAIN);
            add("model", Some(model.model_name(agent).unwrap_or("default model").into()), FAINT);
            add("effort", model.efforts.get(&agent).map(|e| format!("{e} effort")), FAINT);
        } else if model.board.is_some() { facts.push(if model.is_looking() { span("Checking agents…", FAINT) } else { span("No agent signed in", ink(Color::Yellow)) }); }
        let mut add = |item: &str, text: Option<String>| if let Some(text) = text.filter(|_| shows(item)) { facts.push(span(title(&text), FAINT)); };
        add("access", model.access.map(|a| a.title().into()).or(model.board.as_ref().map(|b| b.access.clone())));
        add("folder", Some(short(&model.directory, &model.home)));
        match (waiting, crate::platform::terminal::PASTE_KEY_TAKEN) { (true, false) => "ctrl+f jump · ctrl+v reviews · ctrl+y next waiting", (true, true) => "ctrl+f jump · /reviews · ctrl+y next waiting", (false, false) => "ctrl+f jump · ctrl+v reviews · / commands", (false, true) => "ctrl+f jump · /reviews · / commands" }
    };
    let mut left = vec![span(" ", PLAIN)];
    if model.in_flight.is_some() || model.first.is_some() { left.push(span(format!("{} ", spin(model)), ACCENT)); }
    left.extend(dotted(facts));
    let left = row(left);
    // The hints give way first, one at a time: what the agent may do matters more.
    let mut right = right;
    while model.scroll == 0 && !right.is_empty() && left.width() + self::width(right) + 2 >= model.width { right = right.split_once(" · ").map_or("", |r| r.1); }
    let right = if shows("hints") || model.scroll > 0 { line(right, FAINT) } else { blank() };
    Line::justified(left, right, model.width - 1)
}

fn question_rows(flow: &Questions, width: usize) -> Vec<Line> {
    let question = flow.current();
    let heading = if flow.all.len() > 1 { format!(" Question {} of {}", flow.index + 1, flow.all.len()) } else { " The agent needs your answer".into() };
    let mut rows = vec![line(heading, Style { bold: true, ..ink(Color::Yellow) })];
    let prompt: Vec<Line> = prose::lines(&question.prompt, PLAIN, width - 3).into_iter().flat_map(|l| l.wrapped(width - 3, "")).collect();
    let more = prompt.len() > 8;
    rows.extend(prompt.into_iter().take(8).map(|l| l.after(span(" ", PLAIN))));
    if more { rows.push(line(" … /recap shows the full question", FAINT)); }
    for (n, option) in question.options.iter().enumerate() {
        let (chosen, lit) = (flow.is_chosen(&option.id), n == flow.highlighted);
        let mark = if !question.allows_multiple { format!("{}. ", n + 1) } else if chosen { "[x] ".into() } else { "[ ] ".into() };
        rows.push(row(vec![span(if lit { " ❯ " } else { "   " }, HEAD), span(format!("{mark}{}", title(&option.label)), if lit || chosen { STRONG } else { PLAIN }), span(if option.detail.is_empty() { String::new() } else { format!("  {}", title(&option.detail)) }, FAINT)]).truncated(width - 1));
    }
    if question.allows_multiple && !question.options.is_empty() { rows.push(line("   space choose · enter continue", FAINT)); }
    rows
}

pub fn help(model: &Model) -> Vec<Line> {
    let entry = |name: &str, help: &str| row(vec![span(format!("   {}", pad(name, 17.max(self::width(name) + 1))), PLAIN), span(help, FAINT)]).truncated(model.width - 1);
    let mut rows = vec![];
    let mut section = |heading: &str, lines: Vec<Line>| { rows.push(line(format!(" {heading}"), HEAD)); rows.extend(lines); rows.push(blank()); };
    for (group, name) in catalog::Group::ALL { section(name, catalog::COMMANDS.iter().filter(|c| c.group == group).map(|c| entry(&format!("/{}", c.name), c.help)).collect()); }
    section("Ready-made tasks", catalog::PROMPTS.iter().map(|p| entry(&format!("/{}", p.name), p.help)).collect());
    let skills = model.saved().filter(|s| s.is_skill).count();
    section("Yours", vec![entry("/<yours>", &format!("{} prompts from .delegate/commands, .claude/commands or ~/.codex/prompts", model.saved().count() - skills)), entry("/skills", &format!("{skills} skills, usable with every agent"))]);
    section("Open the agent's own command line", catalog::GUESTS.iter().map(|g| entry(&format!("/{}", g.name), &format!("{} · {}", g.help, g.agents().iter().map(|a| a.name()).collect::<Vec<_>>().join(", ")))).collect());
    section("Keys", keys().map(|(k, h)| entry(k, h)).collect());
    rows
}

// MARK: Review

pub fn review_scroll(document: &Document, height: usize) -> usize { document.count().saturating_sub(height.saturating_sub(4).max(1)) }

fn review(model: &Model, document: &Document, scroll: usize) -> Frame {
    let (width, room, count) = (model.width, model.height.saturating_sub(4).max(1), document.count());
    let first = scroll.min(count.saturating_sub(room));
    let queue = model.queue.as_ref();
    let rail = if width >= 132 && queue.is_some() { (width / 3).min(54) } else { 0 };
    let mut shown: Vec<Line> = (first..count.min(first + room)).map(|n| document.line(n, width - rail)).collect();
    shown.resize(room, blank());
    if let Some(queue) = queue.filter(|_| rail > 0) {
        let mut order = vec![line("  REVIEW ORDER", HEAD)];
        for (n, id) in queue.ids.iter().enumerate().skip(queue.index).take(((room - 1) / 2).max(1)) {
            let Some(task) = model.tasks().iter().find(|t| t.id == *id) else { continue };
            order.push(if n == queue.index { row(vec![span("❯ ", HEAD), span(title(&task.title), STRONG)]) } else { line(format!("  {}", title(&task.title)), PLAIN) });
            order.push(line(format!("  {}", task.project.as_deref().map(title).unwrap_or_else(|| "Own folder".into())), FAINT));
        }
        for (made, next) in shown.iter_mut().zip(order.into_iter().chain(std::iter::repeat(blank()))) {
            let left = std::mem::take(made);
            let space = (width - rail).saturating_sub(left.width());
            *made = left.plus(line(" ".repeat(space), PLAIN)).plus(line("│ ", FAINT)).plus(next.truncated(rail - 2));
        }
    }
    let place = model.task().map(|t| [t.project.clone(), Some(t.title.clone())].into_iter().flatten().map(|p| title(&p)).collect::<Vec<_>>().join(" / ")).unwrap_or_default();
    let heading = row(vec![span(queue.map_or(" Review ".into(), |q| format!(" Review {}/{}  ", q.index + 1, q.ids.len())), HEAD), span(place, STRONG)]);
    let mut keys = vec![];
    if model.task().is_some_and(|t| t.state == State::Review) { keys.push("a accept".into()); }
    if queue.is_some() { keys.push("r request changes".into()); }
    keys.push("esc close".into());
    if count > room { keys.push(format!("{}%", count.min(first + room) * 100 / count)); }
    if document.files.len() > 1 { keys.push("n p file".into()); }
    keys.push("↑ ↓ scroll".into());
    let notice = model.toast.as_ref().filter(|t| t.error).map(|t| row(vec![span(" ✗ ", ink(Color::Red)), span(&t.text, PLAIN)]));
    let receipt = queue.filter(|q| !q.receipt.is_empty()).map(|q| row(vec![span(" ✓ ", ink(Color::Green)), span(title(&q.receipt), PLAIN)]));
    let mut rows = vec![Line::justified(heading, document.summary(), width - 1), rule(width)];
    rows.extend(shown);
    rows.extend([notice.or(receipt).unwrap_or_else(|| rule(width)), line(format!(" {}", keys.join(" · ")), FAINT)]);
    Frame { rows: rows.into_iter().take(model.height).map(|r| r.truncated(width)).collect(), cursor: None }
}
