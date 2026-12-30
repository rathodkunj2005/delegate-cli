//! What the screen shows and what each key does. The model never blocks and never touches the terminal.
use super::catalog::{self, Launch, Place, Visit};
use super::input::{Editor, Key, Vim};
use super::library::Library;
use super::prefs::Preferences;
use super::review::Document;
use super::text::{flat, title};
use super::theme::{Accent, Depth, Paint, Theme, ACCENTS};
use super::transcript::Transcript;
use super::view;
use crate::protocol::*;
use crate::stream::Entry;
use crate::util::{now, plural};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

/// What a request was for, so its answer can be handled.
#[derive(Clone, Debug, PartialEq)]
pub enum Purpose {
    /// With the words that were typed, to give back when it fails.
    Create(Uuid, String), Side(Uuid, String), Batch(Uuid), Message(Uuid, String), Review(Uuid), Accept(Uuid), Answer(Uuid), Command, QueueReview(Uuid), Revision(Uuid, String),
    /// Reads a project's instructions to edit them.
    Instructions(Uuid),
    /// A new project, which becomes the current one.
    Project(Uuid),
}

/// Work the screen asks the outside world to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Send(Request, Purpose), Watch(Option<Uuid>), Copy(String), Save, Visit(Visit), Show(String),
    /// Opens the person's editor on the message being written, or on the instructions agents read.
    EditMessage(String), EditInstructions(String), EditProject(Uuid, String),
    ChangeDirectory(String), Reload, Export { path: String, text: String }, Bell, Pause, Quit,
    /// Finds out where a branch would go, then asks before anything leaves this computer.
    Publish { folder: String, branch: String, title: String, body: String, pull: bool },
}

pub enum Event {
    Key(Key), Resize(usize, usize), Connecting(String), Lost(String), Board(Box<Board>), Detail(Box<Detail>), Feed(Uuid, Vec<Entry>), Gone(Uuid, String),
    /// What an open task has changed so far. None when that cannot be read now, with the reason.
    Changes(Uuid, std::result::Result<Box<Review>, String>),
    /// The built-in terminal has something new to draw, or ended.
    Shell, Asked(Overlay),
    Reply(Reply, Purpose), Unconfirmed(NewTask, Purpose), Library(Box<Library>), Directory(String), Edited(String), ProjectEdited(Uuid, String), Notice(String, bool),
    /// One small step of a movement on screen.
    Glide,
    /// The next frame of the opening.
    Intro,
    Tick,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action { Run(String), Complete(String), File(String) }
/// One row of the list under the message box.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem { pub label: String, pub help: String, pub action: Action }

/// Walks the person through an agent's questions one at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Questions { pub token: String, pub all: Vec<Question>, pub index: usize, pub highlighted: usize, pub chosen: HashMap<String, Vec<String>>, pub written: HashMap<String, String> }

impl Questions {
    pub fn current(&self) -> &Question { &self.all[self.index] }
    pub fn is_chosen(&self, option: &str) -> bool { self.chosen.get(&self.current().id).is_some_and(|c| c.iter().any(|o| o == option)) }
    fn answers(&self) -> Vec<Answer> {
        self.all.iter().map(|q| Answer { question_id: q.id.clone(), option_ids: self.chosen.get(&q.id).cloned().unwrap_or_default(), text: self.written.get(&q.id).cloned().unwrap_or_default() })
            .filter(|a| !a.option_ids.is_empty() || !a.text.is_empty()).collect()
    }
    fn choose(&mut self, position: usize) {
        let (question, option) = (self.current().id.clone(), self.current().options[position].id.clone());
        if !self.current().allows_multiple { self.written.remove(&question); self.chosen.insert(question, vec![option]); return; }
        let chosen = self.chosen.entry(question).or_default();
        if let Some(at) = chosen.iter().position(|o| *o == option) { chosen.remove(at); } else { chosen.push(option); }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List { Agent, SwitchAgent, Model, Effort, Access, Theme, Accent, Config, Status, Resume, History, Skills, Jump, Projects, ProjectActions, MoveTo }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item { pub id: String, pub label: String, pub help: String, /** Set for lists where several things can be on. */ pub on: Option<bool> }
pub fn item(id: impl Into<String>, label: impl Into<String>, help: impl Into<String>) -> Item { Item { id: id.into(), label: label.into(), help: help.into(), on: None } }

/// A list to choose from. Typing narrows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Picker { pub list: List, pub title: String, pub items: Vec<Item>, pub query: String, pub index: usize }

impl Picker {
    /// Better matches first in the jump list; the other lists keep their order.
    pub fn matches(&self) -> Vec<&Item> {
        let query = self.query.to_lowercase();
        let terms: Vec<&str> = query.split_whitespace().collect();
        let mut found: Vec<(usize, &Item)> = self.items.iter().filter_map(|item| {
            let (name, help) = (item.label.to_lowercase(), item.help.to_lowercase());
            let mut rank = 0;
            for term in &terms {
                rank += if name == *term { 0 } else if name.starts_with(term) { 1 } else if name.contains(term) { 2 } else if help.contains(term) { 3 }
                    else if self.list == List::Jump && scattered(term, &name) { 4 } else { return None };
            }
            Some((if self.list == List::Jump { rank } else { 0 }, item))
        }).collect();
        found.sort_by_key(|f| f.0);
        found.into_iter().map(|f| f.1).collect()
    }
    pub fn current(&self) -> Option<&Item> { let matches = self.matches(); matches.get(self.index.min(matches.len().saturating_sub(1))).copied() }
    pub fn is_checklist(&self) -> bool { self.items.first().is_some_and(|i| i.on.is_some()) }
}

/// Every letter of `typed` appears in `name`, in order.
pub fn scattered(typed: &str, name: &str) -> bool { let mut letters = name.chars(); typed.chars().all(|t| letters.any(|l| l == t)) }

#[derive(Clone, Debug, PartialEq)]
pub enum Overlay {
    Help(usize), Info { title: String, lines: Vec<String>, scroll: usize }, Picker(Picker), Delete(Uuid),
    Review { id: Uuid, document: Box<Document>, scroll: usize }, Accept { id: Uuid, token: String, effects: Vec<String> }, Revision(Uuid, Editor),
    /// Something that needs a yes first.
    Confirm { question: String, lines: Vec<String>, yes: &'static str, then: Yes },
}

/// What a yes does.
#[derive(Clone, Debug, PartialEq)]
pub enum Yes { Send(Request), Visit(Visit) }

/// Which part of the window the keys go to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus { #[default] Main, Sidebar, Changes, Shell }

/// How the window is divided. Zero means that part is not on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts { pub sidebar: usize, pub changes: usize, pub shell: usize }

/// The changes panel: one task's files as they are now.
#[derive(Clone, Debug)]
pub struct Changes { pub task: Uuid, pub document: std::result::Result<Box<Document>, String>, pub scroll: usize }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellView { pub lines: Vec<super::text::Line>, pub cursor: Option<(usize, usize)> }

/// One row of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side { Project(Option<Uuid>), Task(Uuid) }

#[derive(Clone, Debug, PartialEq)]
pub enum Connection { Connecting(String), Ready, Lost(String) }
#[derive(Clone, Debug, PartialEq)]
pub struct Toast { pub text: String, pub error: bool, ticks: usize }
#[derive(Clone, Debug, PartialEq)]
pub struct Repeat { pub task: Uuid, pub text: String, pub every: f64, next: f64 }
#[derive(Clone, Debug)]
struct Batch { total: usize, remaining: usize, failures: usize, missing: bool, problem: Option<String> }
/// What changed since this screen was last open.
#[derive(Clone, Debug)]
pub struct Brief { pub returning: bool, pub count: usize, pub latest: Option<Task> }
#[derive(Clone, Debug)]
pub struct Queue { pub ids: Vec<Uuid>, pub index: usize, pub receipt: String }
impl Queue { pub fn current(&self) -> Uuid { self.ids[self.index] } }

pub struct Model {
    /** The main part of the window: the list or the open task. */ pub width: usize, pub height: usize, pub window: (usize, usize), pub parts: Parts,
    pub focus: Focus, pub side: Option<Side>, pub changes: Option<Changes>, pub shell_open: bool, pub shell: Option<ShellView>, pub directory: String, pub home: String,
    pub connection: Connection, pub board: Option<Board>, pub project: Option<Project>,
    /// A project chosen by name. New tasks go there wherever this screen was opened.
    pub pinned: Option<Uuid>,
    /// The task on screen, or None for the list.
    pub open: Option<Uuid>,
    pub detail: Option<Detail>, pub transcript: Transcript, pub editor: Editor, pub overlay: Option<Overlay>, pub toast: Option<Toast>,
    pub agent: Option<Agent>, pub models: HashMap<Agent, String>, pub efforts: HashMap<Agent, String>, /** For new tasks. None uses the setting. */ pub access: Option<Access>,
    pub plan_first: bool, pub shows_all: bool, pub library: Library, /** Limits the list to matching titles. */ pub search: String,
    pub file_matches: Vec<String>, pub shows_tools: bool, /** Rows scrolled up from the newest output. Zero follows new output. */ pub scroll: usize,
    pub selection: Option<Uuid>, pub menu_index: usize, pub question: Option<Questions>, pub in_flight: Option<Purpose>, pub frame: usize,
    pub preferences: Preferences, pub depth: Depth, pub terminal: String, pub vim: Vim, pub repeating: Option<Repeat>,
    pub brief: Option<Brief>, pub queue: Option<Queue>, pub previous_visit: Option<f64>,
    /// Typed on the command line, waiting for an agent to be ready.
    pub first: Option<String>,
    /// Rows of new output not slid into view yet.
    pub unseen: usize,
    /// The frame of the opening on screen, while it plays.
    pub intro: Option<usize>,
    /// A project just made here, entered when the board first shows it.
    arriving: Option<Uuid>,
    glide: i64, drafts: HashMap<Option<Uuid>, Editor>, history_index: Option<usize>, quit_armed: usize, answered: Option<String>, sent_answer: Option<Questions>,
    dismissed_approval: Option<Uuid>, dismissed_sharing: Option<String>, batch: Option<Batch>, unconfirmed: Vec<NewTask>, opened: f64,
}

pub type Effects = Vec<Effect>;
const BATCH_LIMIT: usize = 20;

impl Model {
    pub fn new(directory: String, home: String) -> Model {
        Model { width: 80, height: 24, window: (80, 24), parts: Parts::default(), focus: Focus::Main, side: None, changes: None, shell_open: false, shell: None, directory, home, connection: Connection::Connecting("Connecting to Delegate…".into()), board: None, project: None, pinned: None, open: None, detail: None, transcript: Transcript::default(),
            editor: Editor::default(), overlay: None, toast: None, agent: None, models: HashMap::new(), efforts: HashMap::new(), access: None, plan_first: false, shows_all: false, library: Library::default(), search: String::new(),
            file_matches: vec![], shows_tools: false, scroll: 0, selection: None, menu_index: 0, question: None, in_flight: None, frame: 0, preferences: Preferences::default(), depth: Depth::Basic, terminal: String::new(), vim: Vim::default(),
            repeating: None, brief: None, queue: None, previous_visit: None, first: None, unseen: 0, intro: None, arriving: None, glide: 0, drafts: HashMap::new(), history_index: None, quit_armed: 0, answered: None, sent_answer: None,
            dismissed_approval: None, dismissed_sharing: None, batch: None, unconfirmed: vec![], opened: now() }
    }

    // MARK: Parts of the window

    /// Shares the window out. Small windows show one thing at a time, as before.
    pub fn relayout(&mut self) {
        let (width, height) = self.window;
        // Reviewing and the opening get the whole window.
        let whole = self.intro.is_some() || self.queue.is_some() || matches!(self.overlay, Some(Overlay::Review { .. }));
        let sidebar = if whole || !self.preferences.sidebar || width < 116 { 0 } else { (width / 5).clamp(26, 36) };
        let left = width - sidebar;
        let changes = if whole || !self.preferences.changes || self.open.is_none() || left < 100 { 0 } else { left * 9 / 20 };
        let shell = if whole || !self.shell_open || height < 18 { 0 } else { (height * 2 / 5).max(8) };
        self.parts = Parts { sidebar, changes, shell };
        (self.width, self.height) = (left - changes, height - shell);
        if (self.focus == Focus::Sidebar && sidebar == 0) || (self.focus == Focus::Changes && changes == 0) || (self.focus == Focus::Shell && shell == 0) { self.focus = Focus::Main; }
    }

    /// Projects with their tasks, the newest first. Finished tasks stay on the main list.
    pub fn sides(&self) -> Vec<Side> {
        let Some(board) = &self.board else { return vec![] };
        let own = |id: Option<Uuid>| {
            let mut tasks: Vec<&Task> = board.tasks.iter().filter(|t| t.project_id == id && t.group() != Group::Done).collect();
            tasks.sort_by_key(|t| Group::ALL.iter().position(|g| *g == self.group(t)));
            tasks.into_iter().take(8).map(|t| Side::Task(t.id)).collect::<Vec<_>>()
        };
        let mut rows: Vec<Side> = board.projects.iter().flat_map(|p| std::iter::once(Side::Project(Some(p.id))).chain(own(Some(p.id)))).collect();
        let loose = own(None);
        if !loose.is_empty() { rows.push(Side::Project(None)); rows.extend(loose); }
        rows
    }
    /// The chosen row, or the one that matches what is open.
    pub fn side(&self) -> Option<Side> {
        let rows = self.sides();
        let here = self.open.map(Side::Task).filter(|s| rows.contains(s)).or_else(|| Some(Side::Project(self.project.as_ref().map(|p| p.id))));
        [self.side.filter(|_| self.focus == Focus::Sidebar), here].into_iter().flatten().find(|s| rows.contains(s)).or(rows.first().copied())
    }

    /// The task whose files the changes panel follows, and whether an agent is changing them now.
    pub fn followed(&self) -> Option<(Uuid, bool)> { (self.parts.changes > 0).then_some(())?; self.open.map(|id| (id, self.task().is_some_and(Task::is_working))) }

    /// The folder the terminal belongs to. None while an opened task has not said where it works.
    pub fn shell_folder(&self) -> Option<String> {
        if self.parts.shell == 0 { return None; }
        if self.open.is_none() { return Some(self.directory.clone()); }
        self.detail.as_ref().map(|d| d.workspace.clone().unwrap_or_else(|| self.directory.clone()))
    }
    /// Rows and columns inside the terminal part. One row is its heading.
    pub fn shell_size(&self) -> (usize, usize) { (self.parts.shell.saturating_sub(1), self.window.0) }

    /// The first press shows a part and goes there. From there, the same key puts it away.
    pub fn toggle_part(&mut self, part: Focus) -> Effects {
        let shown = match part { Focus::Sidebar => self.parts.sidebar, Focus::Changes => self.parts.changes, Focus::Shell => self.parts.shell, Focus::Main => return vec![] } > 0;
        if part == Focus::Changes && self.open.is_none() { self.show("Open a task first. Its changes show next to it."); return vec![]; }
        let on = !(shown && self.focus == part);
        match part { Focus::Sidebar => self.preferences.sidebar = on, Focus::Changes => self.preferences.changes = on, _ => self.shell_open = on }
        self.focus = if on { part } else { Focus::Main };
        self.relayout();
        if on && self.focus != part {
            match part {
                Focus::Changes => { self.preferences.changes = false; if self.preferences.sidebar && self.window.0 >= 100 { self.preferences.sidebar = false; self.preferences.changes = true; self.focus = part; self.relayout(); } else { self.show("This window is too narrow for that. /diff shows the changes in full."); } }
                Focus::Sidebar => self.show("This window is too narrow for the project list. ctrl+f jumps anywhere."),
                _ => { self.shell_open = false; self.show("This window is too short for a terminal."); }
            }
        }
        if part == Focus::Shell { vec![] } else { vec![Effect::Save] }
    }

    /// None hands the key to the main part. Typing always writes the message, whatever was chosen.
    fn part_key(&mut self, key: &Key) -> Option<Effects> {
        let page = self.height as i64 / 2;
        let step = match key { Key::Up => -1, Key::Down => 1, Key::PageUp => -page, Key::PageDown => page, Key::Home => i64::MIN / 2, Key::End => i64::MAX / 2, _ => 0 };
        if matches!(key, Key::Escape | Key::Tab) || (*key == Key::Right && self.focus == Focus::Sidebar) || (*key == Key::Left && self.focus == Focus::Changes) { self.focus = Focus::Main; return Some(vec![]); }
        match self.focus {
            Focus::Sidebar => {
                let (rows, now) = (self.sides(), self.side());
                if step != 0 {
                    let at = rows.iter().position(|r| Some(*r) == now).unwrap_or(0) as i64;
                    self.side = rows.get(at.saturating_add(step).clamp(0, rows.len().max(1) as i64 - 1) as usize).copied();
                    return Some(vec![]);
                }
                if *key != Key::Enter { self.focus = Focus::Main; return None; }
                self.focus = Focus::Main;
                Some(match now? { Side::Task(id) => self.go(Some(id)), Side::Project(Some(id)) => self.enter(id), Side::Project(None) => { let effects = self.go(None); self.shows_all = true; self.reselect(); effects } })
            }
            Focus::Changes => {
                let height = self.height;
                let Some(Changes { document: Ok(document), scroll, .. }) = &mut self.changes else { self.focus = Focus::Main; return None };
                let letter = if let Key::Text(t) = key { t.as_str() } else { "" };
                let last = document.count().saturating_sub(height.saturating_sub(2).max(1));
                match letter {
                    "n" => *scroll = document.files.iter().copied().find(|f| *f > *scroll).unwrap_or(*scroll),
                    "p" => *scroll = document.files.iter().copied().rev().find(|f| *f < *scroll).unwrap_or(0),
                    _ if step != 0 => *scroll = (*scroll as i64).saturating_add(step).clamp(0, last as i64) as usize,
                    _ => { self.focus = Focus::Main; if *key == Key::Enter { return Some(self.run("diff", "")); } return None; }
                }
                *scroll = (*scroll).min(last);
                Some(vec![])
            }
            _ => None,
        }
    }

    // MARK: Derived

    pub fn tasks(&self) -> &[Task] { self.board.as_ref().map_or(&[], |b| &b.tasks) }
    pub fn usable(&self) -> Vec<Agent> { self.board.iter().flat_map(|b| &b.agents).filter(|a| a.usable).map(|a| a.kind).collect() }
    /// A service that just started needs a moment to find its agents.
    pub fn is_looking(&self) -> bool { self.board.as_ref().is_none_or(|b| b.agents.is_empty()) && now() - self.opened < 20.0 }

    /// Work that needs the person is shown in every folder.
    pub fn attention(&self, task: &Task) -> Option<Group> {
        if self.board.as_ref().and_then(|b| b.approval.as_ref()).is_some_and(|a| a.task_id == task.id) { return Some(Group::NeedsYou); }
        Some(task.group()).filter(|g| matches!(g, Group::NeedsYou | Group::Review))
    }
    pub fn group(&self, task: &Task) -> Group { self.attention(task).unwrap_or(task.group()) }
    pub fn waiting(&self) -> Vec<&Task> { [Group::NeedsYou, Group::Review].iter().flat_map(|g| self.tasks().iter().filter(move |t| self.attention(t) == Some(*g))).collect() }

    fn matches(&self, task: &Task) -> bool {
        let text = [task.title.as_str(), task.project.as_deref().unwrap_or(""), task.agent.map_or("", Agent::name), task.short().as_str()].join("\n").to_lowercase();
        self.search.to_lowercase().split_whitespace().all(|w| text.contains(w))
    }

    /// Tasks in the order shown, limited to this folder unless the person asked for everything.
    pub fn visible(&self) -> Vec<&Task> {
        let scope = self.project.as_ref().map(|p| p.id);
        let shown: Vec<&Task> = self.tasks().iter().filter(|t| (self.shows_all || t.project_id == scope || self.attention(t).is_some()) && self.matches(t)).collect();
        Group::ALL.iter().flat_map(|group| {
            let mut members: Vec<&Task> = shown.iter().copied().filter(|t| self.group(t) == *group).collect();
            if *group == Group::Done && self.search.is_empty() { members.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at)); members.truncate(5); }
            members
        }).collect()
    }
    pub fn hidden(&self) -> usize {
        if self.shows_all || !self.search.is_empty() { return 0; }
        let scope = self.project.as_ref().map(|p| p.id);
        self.tasks().iter().filter(|t| t.project_id != scope && t.group() != Group::Done && self.attention(t).is_none()).count()
    }

    /// The faster-moving row from the board, or the one that came with the details.
    pub fn task(&self) -> Option<&Task> {
        let id = self.open?;
        self.tasks().iter().find(|t| t.id == id).or(self.detail.as_ref().map(|d| &d.task).filter(|t| t.id == id))
    }
    pub fn approval(&self) -> Option<&Approval> {
        let approval = self.board.as_ref()?.approval.as_ref().filter(|a| Some(a.id) != self.dismissed_approval)?;
        (self.open.is_none() || self.open == Some(approval.task_id)).then_some(approval)
    }
    pub fn sharing(&self) -> Option<&Sharing> {
        if self.approval().is_some() { return None; }
        self.board.as_ref()?.sharing.as_ref().filter(|s| Some(&s.id) != self.dismissed_sharing.as_ref())
    }
    /// A question put off with esc still holds the open task.
    pub fn is_put_off(&self) -> bool {
        let (Some(task), Some(board)) = (self.task(), &self.board) else { return false };
        if let Some(approval) = &board.approval { return Some(approval.id) == self.dismissed_approval && approval.task_id == task.id; }
        task.waiting.is_some() && board.sharing.as_ref().is_some_and(|s| Some(&s.id) == self.dismissed_sharing.as_ref())
    }
    fn bring_back(&mut self) { if self.is_put_off() { self.dismissed_approval = None; self.dismissed_sharing = None; } }
    fn put_off(&mut self) { self.show(if self.open.is_none() { "Put off. Open the waiting task to see the question again." } else { "Put off. Press enter to see the question again." }); }

    pub fn is_gliding(&self) -> bool { self.glide != 0 || self.unseen > 0 }
    pub fn is_animating(&self) -> bool {
        matches!(self.connection, Connection::Connecting(_)) || self.in_flight.is_some() || self.toast.is_some() || self.repeating.is_some() || self.first.is_some() || self.is_looking() || self.tasks().iter().any(Task::is_working)
    }
    /// An exclamation mark first means a command for the person's own shell.
    pub fn is_shell(&self) -> bool { self.editor.first() == Some("!") }
    pub fn model_name(&self, agent: Agent) -> Option<&str> { self.models.get(&agent).map(String::as_str).or_else(|| self.board.as_ref()?.agents.iter().find(|a| a.kind == agent)?.model.as_deref()) }

    /// The colors to draw with. A theme being looked at in the list is shown right away.
    pub fn paint(&self) -> Paint {
        let (mut theme, mut accent) = (self.preferences.theme.as_str(), self.preferences.accent.as_deref());
        if let Some(Overlay::Picker(picker)) = &self.overlay && let Some(item) = picker.current() {
            match picker.list { List::Theme => theme = &item.id, List::Accent => accent = Some(&item.id), _ => {} }
        }
        Paint { theme: Theme::named(theme, self.preferences.dark), accent: accent.and_then(accent_named), depth: self.depth }
    }

    /// Built-in names win, so a saved file can never change what /accept does.
    pub fn saved(&self) -> impl Iterator<Item = &super::library::Saved> { self.library.commands.iter().filter(|s| catalog::command(&s.name).is_none() && catalog::alias(&s.name).and_then(catalog::command).is_none()) }
    pub fn has_saved(&self, name: &str) -> bool { self.saved().any(|s| s.name == name) }

    pub fn menu(&self) -> Vec<MenuItem> {
        if !self.file_matches.is_empty() { return self.file_matches.iter().map(|f| MenuItem { label: f.clone(), help: String::new(), action: Action::File(f.clone()) }).collect(); }
        if self.editor.first() != Some("/") { return vec![]; }
        let text = self.editor.text();
        if text.contains(char::is_whitespace) { return vec![]; }
        let typed = text[1..].to_lowercase();
        let fits = |place: Place| place == Place::Both || (place == Place::Home) == self.open.is_none();
        let made = |name: &str, help: &str, waits: bool| MenuItem { label: format!("/{name}"), help: help.into(), action: if waits { Action::Complete(name.into()) } else { Action::Run(name.into()) } };
        let mut items: Vec<MenuItem> = catalog::COMMANDS.iter().filter(|c| fits(c.place)).map(|c| made(c.name, c.help, c.needs_text)).collect();
        items.extend(self.saved().filter(|s| !s.is_skill).map(|s| made(&s.name, &s.help, true)));
        items.extend(catalog::PROMPTS.iter().filter(|p| !self.has_saved(p.name)).map(|p| made(p.name, p.help, true)));
        if typed.is_empty() { return items; }
        // Other names for a command, and what the agents' own command lines offer, appear once something is typed.
        items.extend(self.saved().filter(|s| s.is_skill).map(|s| made(&s.name, &s.help, true)));
        items.extend(catalog::ALIASES.iter().filter(|(alias, name)| alias.starts_with(&typed) && !name.starts_with(&typed)).filter_map(|(alias, name)| catalog::command(name).filter(|c| fits(c.place)).map(|c| made(alias, c.help, c.needs_text))));
        items.extend(catalog::GUESTS.iter().filter(|g| !self.has_saved(g.name)).map(|g| made(g.name, &format!("{} · opens {}", g.help, g.agents().iter().map(|a| a.name()).collect::<Vec<_>>().join(" or ")), false)));
        let rank = |label: &str| { let name = &label[1..]; if name.starts_with(&typed) { Some(0) } else if name.contains(&typed) { Some(1) } else { (typed.len() > 2 && scattered(&typed, name)).then_some(2) } };
        let mut ranked: Vec<(i32, MenuItem)> = items.into_iter().filter_map(|i| rank(&i.label).map(|r| (r, i))).collect();
        ranked.sort_by_key(|r| r.0);
        ranked.into_iter().map(|r| r.1).collect()
    }

    // MARK: Events

    pub fn handle(&mut self, event: Event) -> Effects {
        match event {
            Event::Key(key) => return self.key(key),
            Event::Resize(width, height) => { self.window = (width.max(20), height.max(8)); self.relayout(); }
            Event::Changes(id, new) => if self.open == Some(id) {
                let scroll = self.changes.as_ref().filter(|c| c.task == id).map_or(0, |c| c.scroll);
                let document = new.map(|r| Box::new(Document::new(&r)));
                let last = document.as_ref().map_or(0, |d| d.count().saturating_sub(1));
                self.changes = Some(Changes { task: id, document, scroll: scroll.min(last) });
            },
            Event::Shell => {}
            Event::Asked(overlay) => if self.overlay.is_none() { self.overlay = Some(overlay); },
            Event::Connecting(message) => self.connection = Connection::Connecting(message),
            Event::Lost(message) => self.connection = Connection::Lost(message),
            Event::Board(board) => return self.update(*board),
            Event::Detail(detail) => self.update_detail(*detail),
            Event::Gone(id, message) => if self.open == Some(id) { self.show(&message); return self.go(None); },
            Event::Feed(id, entries) => if self.open == Some(id) {
                let first = self.transcript.entries.is_empty();
                let before = self.transcript.layout(self.width - 1, self.shows_tools);
                self.transcript.append(entries);
                let after = self.transcript.layout(self.width - 1, self.shows_tools);
                if self.scroll > 0 { self.scroll = (self.scroll + after).saturating_sub(before); }
                else if self.preferences.motion && !first && after > before { self.unseen = (self.unseen + after - before).min(self.height); }
            },
            Event::Reply(reply, purpose) => return self.reply(reply, purpose),
            Event::Unconfirmed(task, purpose) => {
                let message = format!("No receipt for {}. Use /recover to retry with the original ID.", task.id);
                if !self.unconfirmed.iter().any(|t| t.id == task.id) { self.unconfirmed.push(task); }
                if let (Purpose::Batch(_), Some(batch)) = (&purpose, &mut self.batch) { batch.missing = true; }
                return self.reply(Reply::failed(message), purpose);
            }
            Event::Library(library) => self.library = *library,
            Event::Directory(path) => {
                self.show(&format!("New tasks start in {}.", view::short(&path, &self.home)));
                if self.pinned_project().is_some_and(|p| p.path != path) { self.pinned = None; }
                self.directory = path;
                self.selection = None;
                self.find_project();
                self.reselect();
            }
            Event::Edited(text) => self.editor.set(&text),
            Event::ProjectEdited(id, text) => return self.start(Request::SaveProject { id, name: None, path: None, instructions: Some(text) }, Purpose::Command),
            Event::Notice(text, error) => if error { self.fail(&text) } else { self.show(&text) },
            Event::Intro => self.intro = self.intro.map(|f| f + 1).filter(|f| *f < super::intro::FRAMES),
            Event::Glide => {
                if self.glide != 0 {
                    let step = if self.glide.abs() < 4 { self.glide.signum() } else { self.glide / 4 };
                    self.glide -= step;
                    self.scroll_now(step);
                }
                if self.unseen > 0 { self.unseen -= (self.unseen / 4).max(1); }
            }
            Event::Tick => {
                self.frame += 1;
                self.quit_armed = self.quit_armed.saturating_sub(1);
                if let Some(toast) = &mut self.toast { toast.ticks -= 1; if toast.ticks == 0 { self.toast = None; } }
                return self.repeat_if_due();
            }
        }
        vec![]
    }

    fn pinned_project(&self) -> Option<&Project> { self.board.as_ref()?.projects.iter().find(|p| Some(p.id) == self.pinned) }
    /// Goes to a project's tasks, and to its folder when it has one.
    pub fn enter(&mut self, id: Uuid) -> Effects {
        let Some(project) = self.board.as_ref().and_then(|b| b.projects.iter().find(|p| p.id == id)).cloned() else { self.show("That project is no longer in Delegate."); return vec![] };
        (self.shows_all, self.search, self.pinned) = (false, String::new(), Some(id));
        let mut effects = self.go(None);
        self.find_project();
        self.selection = None;
        self.reselect();
        match project.folder().filter(|f| *f != self.directory) { Some(folder) => effects.push(Effect::ChangeDirectory(folder.into())), None => self.show(&format!("New tasks go to {}.", project.name)) }
        effects
    }

    fn find_project(&mut self) {
        if self.board.is_some() && self.pinned_project().is_none() { self.pinned = None; }
        if let Some(project) = self.pinned_project().cloned() { self.project = Some(project); return; }
        self.project = self.board.as_ref().and_then(|b| crate::daemon::containing(&crate::platform::resolve(Path::new(&self.directory)), &b.projects)).cloned(); }
    fn reselect(&mut self) {
        let visible: Vec<Uuid> = self.visible().iter().map(|t| t.id).collect();
        if self.selection.is_none_or(|s| !visible.contains(&s)) { self.selection = visible.first().copied(); }
    }

    fn update(&mut self, board: Board) -> Effects {
        if self.brief.is_none() {
            let changed: Vec<&Task> = board.tasks.iter().filter(|t| self.previous_visit.is_none_or(|v| t.updated_at > v)).collect();
            self.brief = Some(Brief { returning: self.previous_visit.is_some(), count: changed.len(), latest: changed.iter().max_by(|a, b| a.updated_at.total_cmp(&b.updated_at)).map(|t| (*t).clone()) });
        }
        let is_first = self.board.is_none();
        let quiet: HashSet<Uuid> = self.tasks().iter().filter(|t| !t.is_working() || t.waiting.is_some()).map(|t| t.id).collect();
        let finished = board.tasks.iter().any(|t| matches!(t.group(), Group::NeedsYou | Group::Review) && !quiet.contains(&t.id));
        let moved = self.board.as_ref().map(|b| &b.projects) != Some(&board.projects);
        self.board = Some(board);
        if moved { self.find_project(); }
        self.connection = Connection::Ready;
        if self.agent.is_none() { self.agent = self.usable().first().copied(); }
        self.reselect();
        let mut effects = if self.preferences.bell && !is_first && finished { vec![Effect::Bell] } else { vec![] };
        if let Some(id) = self.arriving.filter(|id| self.board.as_ref().is_some_and(|b| b.projects.iter().any(|p| p.id == *id))) { self.arriving = None; if self.open.is_none() { effects.extend(self.enter(id)); } }
        if self.open.is_none() && !self.is_looking() && let Some(text) = self.first.take() {
            effects.extend(self.send(&text, &text, None, None));
            if self.in_flight.is_none() { self.editor.set(&text); }
        }
        effects
    }

    fn update_detail(&mut self, new: Detail) {
        if self.open != Some(new.task.id) { return; }
        match new.question_token.clone().filter(|t| !new.questions.is_empty() && Some(t) != self.answered.as_ref()) {
            None => self.question = None,
            Some(token) if self.question.as_ref().is_none_or(|q| q.token != token) => self.question = Some(Questions { token, all: new.questions.clone(), index: 0, highlighted: 0, chosen: HashMap::new(), written: HashMap::new() }),
            _ => {}
        }
        self.detail = Some(new);
    }

    pub fn show(&mut self, text: &str) { self.toast = Some(Toast { text: title(text), error: false, ticks: 35 }); }
    pub fn fail(&mut self, text: &str) { self.toast = Some(Toast { text: title(text), error: true, ticks: 80 }); }

    pub fn go(&mut self, next: Option<Uuid>) -> Effects {
        if next == self.open { return vec![]; }
        self.queue = None;
        self.drafts.insert(self.open, std::mem::take(&mut self.editor));
        self.editor = self.drafts.remove(&next).unwrap_or_default();
        self.open = next;
        if next.is_some() { self.selection = next; }
        (self.overlay, self.question, self.sent_answer, self.detail, self.history_index) = (None, None, None, None, None);
        (self.glide, self.unseen, self.scroll, self.menu_index) = (0, 0, 0, 0);
        self.file_matches.clear();
        self.transcript = Transcript::default();
        self.changes = None;
        self.relayout();
        self.bring_back();
        vec![Effect::Watch(next)]
    }

    fn reply(&mut self, reply: Reply, purpose: Purpose) -> Effects {
        if self.in_flight.as_ref() == Some(&purpose) { self.in_flight = None; }
        if let (Reply::Done { .. }, Purpose::Batch(id) | Purpose::Create(id, _) | Purpose::Side(id, _)) = (&reply, &purpose) { self.unconfirmed.retain(|t| t.id != *id); }
        if let Purpose::Batch(_) = purpose { self.finish_one(reply); return vec![]; }
        let queued = |m: &Model, id: Uuid| m.open == Some(id) && m.queue.as_ref().is_some_and(|q| q.current() == id);
        match (purpose, reply) {
            (purpose, Reply::Failed { message }) => {
                self.fail(&message);
                // Give the words back rather than making the person type them again.
                match purpose {
                    Purpose::Create(_, text) => self.give_back(None, &text),
                    Purpose::Message(id, text) => self.give_back(Some(id), &text),
                    Purpose::Answer(_) => { self.answered = None; self.question = self.sent_answer.take(); }
                    Purpose::Revision(id, text) if queued(self, id) => self.overlay = Some(Overlay::Revision(id, Editor::new(&text))),
                    Purpose::Accept(_) | Purpose::QueueReview(_) => { self.overlay = None; self.queue = None; }
                    _ => {}
                }
            }
            (Purpose::QueueReview(id), Reply::Review { review }) if queued(self, id) => self.overlay = Some(Overlay::Review { id, document: Box::new(Document::new(&review)), scroll: 0 }),
            (Purpose::Review(id), Reply::Review { review }) if self.open == Some(id) => self.overlay = Some(Overlay::Review { id, document: Box::new(Document::new(&review)), scroll: 0 }),
            (Purpose::Accept(id) | Purpose::Revision(id, _), Reply::Done { message }) => {
                if !message.is_empty() { self.show(&message); }
                if queued(self, id) { return self.advance_queue(message); }
            }
            (Purpose::Create(id, _), Reply::Done { message }) => {
                if !message.is_empty() { self.show(&message); }
                if self.open.is_none() && self.editor.is_empty() { return self.go(Some(id)); }
            }
            (Purpose::Side(_, said), Reply::Done { message }) => self.show(if message.is_empty() { &said } else { &message }),
            (Purpose::Instructions(id), Reply::Text { mut lines, .. }) => return vec![Effect::EditProject(id, lines.pop().unwrap_or_default())],
            // The next board brings it, so it is only remembered here.
            (Purpose::Project(id), Reply::Done { message }) => { self.show(&message); let effects = self.go(None); (self.arriving, self.shows_all) = (Some(id), false); return effects; }
            (Purpose::Command, Reply::Done { message }) if self.open.is_some() && message.starts_with("Deleted.") => { self.show(&message); return self.go(None); }
            (_, Reply::Text { title, lines }) => self.overlay = Some(Overlay::Info { title, lines, scroll: 0 }),
            (_, Reply::Done { message }) if !message.is_empty() => self.show(&message),
            _ => {}
        }
        vec![]
    }

    fn give_back(&mut self, place: Option<Uuid>, text: &str) {
        let editor = if place == self.open { &mut self.editor } else { self.drafts.entry(place).or_default() };
        if editor.is_empty() { editor.set(text); }
    }

    fn finish_one(&mut self, reply: Reply) {
        let Some(batch) = &mut self.batch else { return };
        batch.remaining -= 1;
        if let Reply::Failed { message } = reply { batch.failures += 1; batch.problem = Some(message); }
        if batch.remaining > 0 { return; }
        self.in_flight = None;
        let Some(done) = self.batch.take() else { return };
        match done.problem {
            _ if done.missing => self.fail(&format!("{} of {} not confirmed. Use /recover to retry only missing receipts.", done.failures, done.total)),
            Some(problem) => self.fail(&format!("{} of {} did not start. {problem}", done.failures, done.total)),
            None => self.show(&format!("{} added. /next goes to the first one that needs you.", plural(done.total, "task"))),
        }
    }

    // MARK: Review queue

    pub fn begin_queue(&mut self) -> Effects {
        if self.in_flight.is_some() { self.show("Finish the pending request first."); return vec![]; }
        let mut ids: Vec<Uuid> = self.tasks().iter().filter(|t| t.group() == Group::Review).map(|t| t.id).collect();
        if let Some(at) = self.open.or(self.selection).and_then(|s| ids.iter().position(|i| *i == s)) { ids.rotate_left(at); }
        if ids.is_empty() { self.show("No changes are ready for review."); return vec![]; }
        self.load_queue(Queue { ids, index: 0, receipt: String::new() })
    }

    fn load_queue(&mut self, queue: Queue) -> Effects {
        let id = queue.current();
        let mut effects = self.go(Some(id));
        self.queue = Some(queue);
        effects.extend(self.start(Request::Review { id }, Purpose::QueueReview(id)));
        effects
    }

    fn advance_queue(&mut self, receipt: String) -> Effects {
        let Some(mut queue) = self.queue.take() else { return vec![] };
        while queue.index + 1 < queue.ids.len() {
            queue.index += 1;
            if self.tasks().iter().any(|t| t.id == queue.current() && t.group() == Group::Review) { queue.receipt = receipt; return self.load_queue(queue); }
        }
        self.show(&format!("Review queue finished. {receipt}"));
        self.go(None)
    }

    // MARK: Keys

    /// Plays the opening, unless the person turned it off, came for one task, or has no room for it.
    pub fn begin_intro(&mut self) {
        if self.preferences.intro && self.preferences.motion && self.depth != Depth::None && self.open.is_none() && self.first.is_none() && self.width >= 40 && self.height >= 16 { self.intro = Some(0); }
    }

    fn key(&mut self, key: Key) -> Effects {
        // Typing ends the opening at once. The terminal's own answers are not typing.
        if !matches!(key, Key::Reply(_)) { self.intro = None; }
        let empty = self.editor.is_empty();
        match key {
            Key::Control('c') => {
                if self.overlay.take().is_some() | self.queue.take().is_some() { return vec![]; }
                if !empty { self.clear(); self.quit_armed = 0; return vec![]; }
                if self.quit_armed > 0 { return vec![Effect::Quit]; }
                self.quit_armed = 20;
                self.show("Press ctrl+c again to leave. Agents keep working.");
                return vec![];
            }
            Key::Control('z') => return vec![Effect::Pause],
            Key::Reply(text) => { self.read_background(&text); return vec![]; }
            Key::Control('d') if empty => return vec![Effect::Quit],
            Key::Control('y') => { self.overlay = None; self.queue = None; return self.next(); }
            _ => {}
        }
        match key {
            Key::Control('b') => { self.overlay = None; return self.toggle_part(Focus::Sidebar); }
            Key::Control('l') => { self.overlay = None; return self.toggle_part(Focus::Changes); }
            Key::Control('t') => { self.overlay = None; return self.toggle_part(Focus::Shell); }
            _ => {}
        }
        if let Some(overlay) = self.overlay.take() { return self.overlay_key(key, overlay); }
        if self.queue.is_some() { if key == Key::Escape { return self.go(None); } return vec![]; }
        match key { Key::Control('f') => return self.pick(List::Jump, ""), Key::Control('v') => return self.begin_queue(), _ => {} }
        if self.focus != Focus::Main && let Some(effects) = self.part_key(&key) { return effects; }
        if empty && let Some(effects) = self.permission_key(&key) { return effects; }
        if let Some(effects) = self.menu_key(&key) { return effects; }
        match key {
            Key::Control('o') => { if self.open.is_none() { return self.run("all", ""); } return self.run("details", ""); }
            Key::Control('r') => return self.run("history", ""),
            Key::Control('g') => return vec![Effect::EditMessage(self.editor.text())],
            Key::Text(ref t) if t == "?" && empty && self.question.is_none() => return self.run("keys", ""),
            _ => {}
        }
        if self.preferences.vim && (!empty || self.vim.normal) {
            if self.vim.normal && let Key::Text(text) = &key {
                for c in text.chars() {
                    if !self.vim.normal { self.editor.insert(&c.to_string()); }
                    else if c == '/' && self.editor.is_empty() { self.vim.normal = false; self.editor.insert("/"); }
                    else { self.editor.command(c, &mut self.vim); }
                }
                return vec![];
            }
            if key == Key::Escape && !self.vim.normal { self.vim.normal = true; self.editor.command('h', &mut self.vim); return vec![]; }
        }
        if self.question.is_some() && let Some(effects) = self.question_key(&key) { return effects; }
        match key {
            Key::Enter => { if empty && self.is_put_off() { self.bring_back(); return vec![]; } return self.submit(); }
            Key::Escape => {
                if !empty { self.clear(); } else if self.open.is_some() { return self.go(None); } else if !self.search.is_empty() { self.find(""); }
            }
            Key::Tab => if self.open.is_none() {
                let usable = self.usable();
                if let Some(at) = usable.iter().position(|a| Some(*a) == self.agent) { self.agent = Some(usable[(at + 1) % usable.len()]); }
            },
            Key::ShiftTab => if self.open.is_none() { self.toggle_plan(); },
            Key::PageUp => self.move_by(-(self.height as i64 / 2), true),
            Key::PageDown => self.move_by(self.height as i64 / 2, true),
            Key::End if empty && self.open.is_some() => self.move_by(self.scroll as i64, true),
            Key::Home if empty && self.open.is_some() => self.scroll = view::maximum_scroll(self),
            Key::Up if empty => self.move_by(-1, false),
            Key::Down if empty => self.move_by(1, false),
            Key::Control('p') => self.recall(-1),
            Key::Control('n') => self.recall(1),
            key => {
                self.editor.handle(&key);
                if matches!(key, Key::Up | Key::Down) { return vec![]; }
                self.history_index = None;
                self.menu_index = 0;
                let word = self.editor.word();
                self.file_matches = word.strip_prefix('@').map(|w| self.library.matching(w)).unwrap_or_default();
            }
        }
        vec![]
    }

    fn clear(&mut self) { self.editor.set(""); self.file_matches.clear(); self.menu_index = 0; self.history_index = None; }

    fn move_by(&mut self, delta: i64, smoothly: bool) {
        if self.open.is_none() {
            let tasks: Vec<Uuid> = self.visible().iter().map(|t| t.id).collect();
            let at = tasks.iter().position(|t| Some(*t) == self.selection).unwrap_or(0) as i64;
            if !tasks.is_empty() { self.selection = Some(tasks[(at + delta).clamp(0, tasks.len() as i64 - 1) as usize]); }
        } else if smoothly && self.preferences.motion { let most = self.height as i64; self.glide = (self.glide + delta).clamp(-most, most); }
        else { self.glide = 0; self.scroll_now(delta); }
    }

    /// Positive moves toward the newest output, or toward the end of a change.
    fn scroll_now(&mut self, delta: i64) {
        let still = if let Some(Overlay::Review { document, scroll, .. }) = &mut self.overlay {
            let next = (*scroll as i64 + delta).clamp(0, view::review_scroll(document, self.height) as i64) as usize;
            std::mem::replace(scroll, next) == next
        } else {
            let next = (self.scroll as i64 - delta).clamp(0, view::maximum_scroll(self) as i64) as usize;
            std::mem::replace(&mut self.scroll, next) == next
        };
        if still { self.glide = 0; }
    }

    /// The answer looks like 11;rgb:1a1a/1b1b/2c2c.
    fn read_background(&mut self, reply: &str) {
        let Some(shades) = reply.strip_prefix("11;rgb:") else { return };
        let parts: Vec<f64> = shades.split('/').filter_map(|p| u8::from_str_radix(p.get(..2)?, 16).ok()).map(f64::from).collect();
        if let [r, g, b] = parts[..] { self.preferences.dark = Some(0.299 * r + 0.587 * g + 0.114 * b < 128.0); }
    }

    fn recall(&mut self, delta: i64) {
        let history = &self.preferences.history;
        if history.is_empty() || (!self.editor.is_empty() && self.history_index.is_none()) { return; }
        let next = self.history_index.unwrap_or(history.len()) as i64 + delta;
        if next < 0 { return; }
        let text = history.get(next as usize).cloned();
        self.history_index = text.is_some().then_some(next as usize);
        self.editor.set(&text.unwrap_or_default());
    }

    fn menu_key(&mut self, key: &Key) -> Option<Effects> {
        if !matches!(key, Key::Up | Key::Down | Key::Escape | Key::Tab | Key::Enter) { return None; }
        let menu = self.menu();
        if menu.is_empty() { return None; }
        let index = self.menu_index.min(menu.len() - 1);
        match key {
            Key::Up => self.menu_index = index.saturating_sub(1),
            Key::Down => self.menu_index = (index + 1).min(menu.len() - 1),
            Key::Escape if self.file_matches.is_empty() => return None,
            Key::Escape => self.file_matches.clear(),
            _ => {
                self.menu_index = 0;
                let enter = *key == Key::Enter;
                match &menu[index].action {
                    Action::File(path) => { self.editor.replace_word(&format!("@{path} ")); self.file_matches.clear(); }
                    Action::Run(name) if enter => return Some(self.run_typed(name, "").unwrap_or_default()),
                    // Enter on a name that is already complete runs it. Commands that need words ask for them.
                    Action::Complete(name) if enter && self.editor.text() == format!("/{name}") && catalog::command(name).is_none() && !catalog::prompt(name).is_some_and(|p| p.needs_text) && !self.saved().any(|s| s.name == *name && s.needs_text()) => return Some(self.run_typed(name, "").unwrap_or_default()),
                    Action::Run(name) | Action::Complete(name) => self.editor.set(&format!("/{name} ")),
                }
            }
        }
        Some(vec![])
    }

    /// The access question first, then the sharing question. Other keys that write go to the message.
    fn permission_key(&mut self, key: &Key) -> Option<Effects> {
        let (approval, sharing) = (self.approval().map(|a| a.id), self.sharing().map(|s| s.id.clone()));
        if approval.is_none() && sharing.is_none() { return None; }
        let answer = match key {
            Key::Text(t) if t.eq_ignore_ascii_case("y") => true,
            Key::Text(t) if t.eq_ignore_ascii_case("n") => false,
            Key::Escape => { if approval.is_some() { self.dismissed_approval = approval; } else { self.dismissed_sharing = sharing; } self.put_off(); return Some(vec![]); }
            Key::Enter => return Some(vec![]),
            _ => return None,
        };
        let request = match (approval, sharing) { (Some(id), _) => Request::Approval { id, allow: answer }, (_, id) => Request::Share { id: id.unwrap_or_default(), enabled: answer } };
        Some(self.start(request, Purpose::Command))
    }

    fn overlay_key(&mut self, key: Key, overlay: Overlay) -> Effects {
        let page = self.height / 2;
        let turned = |scroll: usize, last: usize| match key {
            Key::Up => Some(scroll.saturating_sub(1)), Key::Down => Some((scroll + 1).min(last)), Key::PageUp => Some(scroll.saturating_sub(page)),
            Key::PageDown => Some((scroll + page).min(last)), Key::Text(ref t) if t == " " => Some((scroll + page).min(last)), _ => None,
        };
        let is = |wanted: &str| matches!(&key, Key::Text(t) if t.eq_ignore_ascii_case(wanted));
        match overlay {
            Overlay::Help(scroll) => { let last = view::help(self).len().saturating_sub(view::help_room(self)); self.overlay = turned(scroll, last).map(Overlay::Help); }
            Overlay::Info { title, lines, scroll } => {
                let last = view::info_rows(&lines, self.width).len().saturating_sub(view::info_room(self));
                if let Some(scroll) = turned(scroll, last) { self.overlay = Some(Overlay::Info { title, lines, scroll }); }
            }
            Overlay::Picker(picker) => return self.picker_key(key, picker),
            Overlay::Confirm { question, lines, yes, then } => {
                if is("y") { return match then { Yes::Send(request) => self.start(request, Purpose::Command), Yes::Visit(visit) => vec![Effect::Visit(visit)] }; }
                if !is("n") && key != Key::Escape { self.overlay = Some(Overlay::Confirm { question, lines, yes, then }); }
            }
            Overlay::Delete(id) => {
                if is("y") { return self.start(Request::Delete { id }, Purpose::Command); }
                if !is("n") && key != Key::Escape { self.overlay = Some(Overlay::Delete(id)); }
            }
            Overlay::Review { id, document, scroll } => return self.review_key(&key, id, document, scroll),
            Overlay::Accept { id, token, effects } => {
                if is("y") { return self.start(Request::Accept { id, token }, Purpose::Accept(id)); }
                if is("n") || key == Key::Escape { self.queue = None; } else { self.overlay = Some(Overlay::Accept { id, token, effects }); }
            }
            Overlay::Revision(id, mut draft) => {
                if key == Key::Escape { self.queue = None; return vec![]; }
                if key != Key::Enter { draft.handle(&key); self.overlay = Some(Overlay::Revision(id, draft)); return vec![]; }
                let text = draft.text().trim().to_string();
                if text.is_empty() || text.len() > MAXIMUM_PROMPT { self.overlay = Some(Overlay::Revision(id, draft)); return vec![]; }
                if self.task().is_none_or(|t| t.group() != Group::Review) { self.queue = None; self.fail("Task is no longer in review. Nothing sent."); return vec![]; }
                let effects = self.start(Request::Send { id, text: text.clone() }, Purpose::Revision(id, text));
                if effects.is_empty() { self.overlay = Some(Overlay::Revision(id, draft)); }
                return effects;
            }
        }
        vec![]
    }

    fn review_key(&mut self, key: &Key, id: Uuid, document: Box<Document>, scroll: usize) -> Effects {
        let (last, page) = (view::review_scroll(&document, self.height), self.height.saturating_sub(5));
        let letter = if let Key::Text(t) = key { t.as_str() } else { "" };
        let mut to = scroll;
        match (key, letter) {
            (Key::Up, _) | (_, "k") => to = scroll.saturating_sub(1),
            (Key::Down, _) | (_, "j") => to = scroll + 1,
            (Key::PageUp, _) | (_, "b") => if self.preferences.motion { self.glide = -(page as i64); } else { to = scroll.saturating_sub(page); },
            (Key::PageDown, _) | (_, " ") => if self.preferences.motion { self.glide = page as i64; } else { to = scroll + page; },
            (Key::Tab, _) | (_, "n") => { self.glide = 0; to = document.files.iter().copied().find(|f| *f > scroll).unwrap_or(scroll); }
            (Key::ShiftTab, _) | (_, "p" | "N") => { self.glide = 0; to = document.files.iter().copied().rev().find(|f| *f < scroll).unwrap_or(0); }
            (Key::Home, _) | (_, "g") => to = 0,
            (Key::End, _) | (_, "G") => to = last,
            (Key::Escape, _) | (_, "q") => { self.glide = 0; if self.queue.is_some() { return self.go(None); } return vec![]; }
            (_, "r") if self.queue.is_some() => { self.overlay = Some(Overlay::Revision(id, Editor::default())); return vec![]; }
            (_, "a") if self.task().is_none_or(|t| t.state != State::Review) => self.fail("Only a task in review can be accepted."),
            (_, "a") => {
                let effects = document.warnings.iter().chain(document.effects.as_ref().or(self.detail.as_ref().map(|d| &d.accept_effects)).into_iter().flatten()).cloned().collect();
                self.overlay = Some(Overlay::Accept { id, token: document.token, effects });
                return vec![];
            }
            _ => {}
        }
        self.overlay = Some(Overlay::Review { id, document, scroll: to.min(last) });
        vec![]
    }

    fn question_key(&mut self, key: &Key) -> Option<Effects> {
        let mut flow = self.question.clone()?;
        let (count, multiple) = (flow.current().options.len(), flow.current().allows_multiple);
        if !self.editor.is_empty() {
            if *key != Key::Enter || self.editor.first() == Some("/") { return None; }
            if !flow.current().allows_custom_answer { self.fail("Choose one of the options for this question."); return Some(vec![]); }
            let id = flow.current().id.clone();
            if !multiple { flow.chosen.remove(&id); }
            flow.written.insert(id, self.editor.text().trim().into());
            self.editor.set("");
            return Some(self.advance(flow));
        }
        match key {
            Key::Up if count > 0 => flow.highlighted = flow.highlighted.saturating_sub(1),
            Key::Down if count > 0 => flow.highlighted = (flow.highlighted + 1).min(count - 1),
            Key::Left if flow.index > 0 => { flow.index -= 1; flow.highlighted = 0; }
            Key::Text(t) if t == " " && multiple && count > 0 => flow.choose(flow.highlighted),
            Key::Text(t) if t.parse::<usize>().is_ok_and(|n| (1..=count).contains(&n)) => {
                flow.highlighted = t.parse::<usize>().unwrap_or(1) - 1;
                flow.choose(flow.highlighted);
                if !multiple { return Some(self.advance(flow)); }
            }
            Key::Enter => {
                if count > 0 && !multiple { flow.choose(flow.highlighted); }
                let id = &flow.current().id;
                if flow.chosen.get(id).is_none_or(Vec::is_empty) && !flow.written.contains_key(id) { self.show(if count == 0 { "Type an answer first." } else { "Press space to choose, then enter." }); return Some(vec![]); }
                return Some(self.advance(flow));
            }
            _ => return None,
        }
        self.question = Some(flow);
        Some(vec![])
    }

    fn advance(&mut self, mut flow: Questions) -> Effects {
        if flow.index + 1 < flow.all.len() { flow.index += 1; flow.highlighted = 0; self.question = Some(flow); return vec![]; }
        let Some(id) = self.open else { return vec![] };
        let effects = self.start(Request::Answer { id, token: flow.token.clone(), answers: flow.answers() }, Purpose::Answer(id));
        if effects.is_empty() { self.question = Some(flow); } else { self.answered = Some(flow.token.clone()); self.sent_answer = Some(flow); self.question = None; }
        effects
    }

    // MARK: Sending

    /// One change at a time, so a repeated key press cannot send twice.
    pub fn start(&mut self, request: Request, purpose: Purpose) -> Effects {
        if self.in_flight.is_some() { self.show("Still working on the last request."); return vec![]; }
        self.in_flight = Some(purpose.clone());
        vec![Effect::Send(request, purpose)]
    }

    fn submit(&mut self) -> Effects {
        let text = self.editor.text().trim().to_string();
        self.file_matches.clear();
        if text.is_empty() { return match self.selection.filter(|s| self.open.is_none() && self.visible().iter().any(|t| t.id == *s)) { Some(id) => self.go(Some(id)), None => vec![] }; }
        if let Some(typed) = text.strip_prefix('/') {
            let (name, argument) = typed.split_once(char::is_whitespace).unwrap_or((typed, ""));
            // A path such as /etc/hosts is a message, not a mistyped command.
            if !name.contains('/') {
                let name = name.to_lowercase();
                if let Some(effects) = self.run_typed(&name, argument.trim()) { return effects; }
                let hint = self.closest(&name).map_or("Type / to see them all.".into(), |c| format!("Did you mean /{c}?"));
                self.fail(&format!("There is no /{name} command. {hint}"));
                return vec![];
            }
        }
        if let Some(command) = text.strip_prefix('!').map(str::trim) {
            if command.is_empty() { self.show("Type a shell command after the exclamation mark."); return vec![]; }
            let visit = Visit { arguments: crate::platform::terminal::shell(command), directory: self.directory.clone(), note: format!("$ {}", title(command)), waits: true, then: vec![] };
            self.remember(&text);
            self.editor.set("");
            return vec![Effect::Save, Effect::Visit(visit)];
        }
        self.send(&text, &text, None, None)
    }

    /// Starts a task on the list, or sends a message to the open one.
    pub fn send(&mut self, text: &str, typed: &str, title: Option<String>, access: Option<Access>) -> Effects {
        if text.len() > MAXIMUM_PROMPT { self.fail("That is too long to send as one message."); return vec![]; }
        let mut effects = match self.open {
            Some(id) => self.start(Request::Send { id, text: text.into() }, Purpose::Message(id, typed.into())),
            None => {
                let Some(agent) = self.ready_agent() else { return vec![] };
                if self.refuses_plan(&[agent]) { return vec![]; }
                let mut task = self.new_task(text, agent);
                task.title = title;
                task.access = access.or(task.access);
                let id = task.id;
                self.start(Request::Create { new: task }, Purpose::Create(id, typed.into()))
            }
        };
        if effects.is_empty() { return effects; }
        self.remember(typed);
        self.editor.set("");
        (self.scroll, self.glide) = (0, 0);
        effects.push(Effect::Save);
        effects
    }

    pub fn ready_agent(&mut self) -> Option<Agent> {
        let agent = self.agent.filter(|a| self.usable().contains(a));
        if agent.is_none() { self.fail(if self.board.is_none() { "Delegate is still connecting." } else if self.is_looking() { "Still checking which agents are ready. Try again in a moment." } else { "No agent is signed in. Run claude or codex once to sign in, then try again." }); }
        agent
    }

    pub fn remember(&mut self, text: &str) { self.preferences.remember(text); self.vim.normal = false; self.history_index = None; }

    pub fn usable_named(&self, name: &str) -> Option<Agent> {
        let wanted = name.to_lowercase();
        if wanted.is_empty() { return None; }
        self.usable().into_iter().find(|a| a.name().to_lowercase().starts_with(&wanted) || a.key().starts_with(&wanted) || Agent::parse(&wanted) == Some(*a))
    }

    pub fn new_task(&self, prompt: &str, agent: Agent) -> NewTask {
        NewTask { own_computer: None, id: Uuid::new_v4(), prompt: prompt.into(), agent, model: self.models.get(&agent).cloned(), directory: Some(self.directory.clone()), project_id: self.pinned, plan_first: self.plan_first, title: None, effort: self.efforts.get(&agent).cloned(), access: self.access }
    }

    /// Says why an agent cannot plan. A plan that was asked for is never dropped quietly, because the task would start editing.
    pub fn refuses_plan(&mut self, agents: &[Agent]) -> bool {
        let refused = self.plan_first && agents.contains(&Agent::Acp);
        if refused { self.fail("This agent has no plan mode. Choose another one, or press shift+tab to start without a plan."); }
        refused
    }
    pub fn toggle_plan(&mut self) { self.plan_first = !self.plan_first; }

    pub fn start_many(&mut self, tasks: Vec<NewTask>, typed: &str) -> Effects {
        if self.in_flight.is_some() { self.editor.set(typed); self.show("Still working on the last request."); return vec![]; }
        let Some(last) = tasks.last().map(|t| t.id) else { return vec![] };
        self.remember(typed);
        self.batch = Some(Batch { total: tasks.len(), remaining: tasks.len(), failures: 0, missing: false, problem: None });
        self.in_flight = Some(Purpose::Batch(last));
        tasks.into_iter().map(|new| { let id = new.id; Effect::Send(Request::Create { new }, Purpose::Batch(id)) }).chain([Effect::Save]).collect()
    }
    pub fn start_batch(&mut self, text: &str) -> Effects {
        let typed = format!("/batch {text}");
        let prompts = items_in(text);
        let Some(agent) = self.ready_agent() else { self.editor.set(&typed); return vec![] };
        if prompts.len() > BATCH_LIMIT { self.editor.set(&typed); self.fail(&format!("Start at most {BATCH_LIMIT} tasks at once.")); return vec![]; }
        let tasks = prompts.iter().map(|p| self.new_task(p, agent)).collect();
        self.start_many(tasks, &typed)
    }
    pub fn recover(&mut self) -> Effects {
        if self.unconfirmed.is_empty() { self.show("No unconfirmed submissions in this terminal."); return vec![]; }
        self.start_many(self.unconfirmed.clone(), "/recover")
    }

    pub fn find(&mut self, text: &str) {
        self.search = text.into();
        self.selection = None;
        self.reselect();
        if !text.is_empty() && self.visible().is_empty() { self.fail(&if self.shows_all { format!("No task matches “{text}”.") } else { format!("Nothing matches “{text}” in this folder. ctrl+o looks in every project.") }); }
    }
    pub fn toggle_all(&mut self) { self.shows_all = !self.shows_all; self.selection = None; self.reselect(); }
    pub fn toggle_tools(&mut self) { self.shows_tools = !self.shows_tools; (self.scroll, self.glide) = (0, 0); }

    pub fn next(&mut self) -> Effects {
        if let Some(sharing) = self.board.as_ref().and_then(|b| b.sharing.clone()) && self.dismissed_sharing.as_ref() == Some(&sharing.id) {
            self.dismissed_sharing = None;
            if self.sharing().is_some() { self.show("Answer the project sharing question with y or n."); return vec![]; }
        }
        if let Some(approval) = self.board.as_ref().and_then(|b| b.approval.clone()) && self.dismissed_approval == Some(approval.id) && self.open == Some(approval.task_id) { self.dismissed_approval = None; return vec![]; }
        let waiting: Vec<Uuid> = self.waiting().iter().map(|t| t.id).collect();
        let at = waiting.iter().position(|t| Some(*t) == self.open);
        match at.map(|a| waiting[(a + 1) % waiting.len()]).or(waiting.first().copied()).filter(|id| Some(*id) != self.open) {
            Some(id) => self.go(Some(id)),
            None => { self.show(if at.is_none() { "Nothing needs you right now." } else { "This is the only task that needs you." }); vec![] }
        }
    }

    // MARK: Repeating

    pub fn repeat(&mut self, argument: &str, task: Uuid) -> Effects {
        if ["stop", "off", "clear"].contains(&argument.to_lowercase().as_str()) { let was = self.repeating.take(); self.show(if was.is_none() { "Nothing is repeating." } else { "Stopped repeating." }); return vec![]; }
        let (first, rest) = argument.split_once(char::is_whitespace).unwrap_or((argument, ""));
        let scale = match first.chars().last() { Some('s') => 1.0, Some('m') => 60.0, Some('h') => 3_600.0, _ => 0.0 };
        let number = first.strip_suffix(['s', 'm', 'h']).and_then(|n| n.parse::<f64>().ok()).filter(|n| n.is_finite());
        let (every, text) = match number { Some(number) => (number * scale, rest.trim()), None => (600.0, argument) };
        if text.is_empty() { self.editor.set(&format!("/loop {argument} ")); self.fail("Say what to send each time."); return vec![]; }
        if every < 60.0 { self.editor.set(&format!("/loop {argument}")); self.fail("Wait at least one minute between messages. Each one uses the agent's limit."); return vec![]; }
        self.repeating = Some(Repeat { task, text: text.into(), every, next: now() });
        self.show(&format!("Repeating every {} while this stays open. /loop stop ends it.", view::duration(every)));
        self.repeat_if_due()
    }

    /// Sends the message when its time comes and the agent is free. Anything that needs the person ends it.
    fn repeat_if_due(&mut self) -> Effects {
        let Some(repeat) = self.repeating.clone().filter(|r| now() >= r.next && self.in_flight.is_none()) else { return vec![] };
        let Some(task) = self.tasks().iter().find(|t| t.id == repeat.task).cloned() else { return vec![] };
        if task.is_working() { return vec![]; }
        if task.group() != Group::Review && task.state != State::Todo { self.repeating = None; self.fail(&format!("Stopped repeating: “{}” is {}.", task.title, task.status().to_lowercase())); return vec![]; }
        if let Some(r) = &mut self.repeating { r.next = now() + r.every; }
        self.start(Request::Send { id: task.id, text: repeat.text }, Purpose::Command)
    }

    /// The agent's own command line, in this terminal.
    pub fn hand_over(&self, agent: Agent, arguments: Vec<String>, directory: &str, extra: &str, waits: bool) -> Effects {
        let opening = format!("Opening {} in {}.", agent.name(), view::short(directory, &self.home));
        let note = [opening.as_str(), if waits { "" } else { "Quit it to come back to Delegate." }, extra].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
        vec![Effect::Visit(Visit { arguments: [vec![agent.key().to_string()], arguments].concat(), directory: directory.into(), note, waits, then: vec![] })]
    }
    pub fn session(&self, agent: Agent) -> Option<(String, String)> {
        let task = self.task().filter(|t| t.agent == Some(agent) && !t.is_working())?;
        let detail = self.detail.as_ref().filter(|d| d.task.id == task.id)?;
        Some((detail.session_id.clone().filter(|s| !s.is_empty())?, detail.workspace.clone().unwrap_or_else(|| self.directory.clone())))
    }

    pub fn visit(&mut self, guest: &catalog::Guest, typed: &str, argument: &str) -> Effects {
        let mut words = super::library::split(argument);
        let agents = guest.agents();
        let installed: Vec<Agent> = self.board.iter().flat_map(|b| &b.agents).map(|a| a.kind).collect();
        let named = words.first().and_then(|w| Agent::parse(w)).filter(|a| agents.contains(a));
        if named.is_some() { words.remove(0); }
        let wanted = [named, self.task().and_then(|t| t.agent), self.agent].into_iter().flatten().find(|a| agents.contains(a));
        let Some(agent) = wanted.or(agents.iter().copied().find(|a| installed.contains(a))).or(agents.first().copied()) else { return vec![] };
        if !installed.contains(&agent) && !self.is_looking() { self.fail(&format!("/{typed} needs {}, which is not installed.", agent.name())); return vec![]; }
        let command = format!("/{}", [vec![guest.name.to_string()], words.clone()].concat().join(" "));
        let here = self.directory.clone();
        match guest.launch(agent) {
            Some(Launch::Arguments(arguments)) => self.hand_over(agent, arguments.iter().map(|a| a.to_string()).chain(words).collect(), &here, "", true),
            Some(Launch::Slash) => self.hand_over(agent, vec![command], &here, "", false),
            Some(Launch::Typed) => self.hand_over(agent, vec![], &here, &format!("Type {command} there."), false),
            Some(Launch::Session) => match self.session(agent) {
                Some((session, folder)) => self.hand_over(agent, vec!["--resume".into(), session, command], &folder, OWN_ACCESS, false),
                None => { self.fail(&format!("Open a {} task that is not working, then use /{typed}.", agent.name())); vec![] }
            },
            None => vec![],
        }
    }
}

pub const OWN_ACCESS: &str = "It runs with that tool's own permissions, not the access set in Delegate.";

pub fn accent_named(name: &str) -> Option<&'static Accent> { ACCENTS.iter().find(|a| a.name == name) }

/// One task per line, without list marks such as "- ", "* ", "1. " or "[ ] ".
pub fn items_in(text: &str) -> Vec<String> {
    text.lines().map(|l| {
        let mut l = l.trim();
        let digits = l.bytes().take_while(u8::is_ascii_digit).count();
        let numbered = (1..=3).contains(&digits).then(|| l[digits..].strip_prefix(['.', ')'])).flatten().filter(|r| r.starts_with(char::is_whitespace));
        if let Some(rest) = ["- ", "* ", "• "].iter().find_map(|m| l.strip_prefix(m)).or(numbered) { l = rest.trim_start(); }
        if let Some(rest) = ["[ ] ", "[x] ", "[X] ", "[] "].iter().find_map(|m| l.strip_prefix(m)) { l = rest.trim_start(); }
        flat(l)
    }).filter(|l| !l.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeating_ends_when_the_agent_fails() {
        let board = |execution: &str| -> Board { serde_json::from_value(serde_json::json!({ "appVersion": "1", "projects": [], "agents": [{ "kind": "claudeCode", "status": "", "usable": true }], "running": 0, "slots": 1, "access": "",
            "tasks": [{ "id": Uuid::from_u128(1), "title": "T", "state": "review", "execution": execution, "isPlanning": false, "agent": "claudeCode", "updatedAt": 0.0 }] })).expect("board") };
        let mut model = Model::new("/w".into(), "/h".into());
        model.handle(Event::Board(Box::new(board("idle"))));
        assert_eq!(model.repeat("1m go on", Uuid::from_u128(1)).len(), 1);
        model.in_flight = None;
        assert!(model.handle(Event::Tick).is_empty(), "sent before its time");
        model.handle(Event::Board(Box::new(board("failed"))));
        model.repeating.as_mut().expect("repeat").next = 0.0;
        assert!(model.handle(Event::Tick).is_empty() && model.repeating.is_none());
        assert!(model.toast.is_some_and(|t| t.error));
    }
}
