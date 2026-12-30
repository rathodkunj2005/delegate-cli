//! The interactive screen. Runs on the calling thread until the person leaves.
use super::catalog::Visit;
use super::input::KeyDecoder;
use super::intro::{FRAME, FRAMES};
use super::library::Library;
use super::link::{Inbox, Link};
use super::model::{Effect, Event, Model};
use super::prefs::Preferences;
use super::theme::{Depth, Paint};
use super::view::{render, window_title, Frame};
use crate::platform::{self, terminal};
use crate::protocol::{Access, Agent, Project};
use crate::util::{write_atomic, Result};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Default)]
pub struct Start { pub prompt: Option<String>, pub agent: Option<Agent>, pub model: Option<String>, pub access: Option<Access>, pub plan: bool, pub open: Option<Uuid>, pub project: Option<Project> }

/// Sends only the rows that changed.
#[derive(Default)]
pub struct Painter { shown: Option<(Frame, Paint)>, title: Option<String> }

impl Painter {
    pub fn update(&mut self, frame: Frame, paint: Paint, title: Option<String>) -> String {
        let mut out = String::new();
        if title.is_some() && title != self.title { out += &format!("\x1b]0;{}\x07", super::text::title(title.as_deref().unwrap_or(""))); self.title = title; }
        let old = self.shown.as_ref().filter(|s| s.1 == paint).map(|s| &s.0);
        if old == Some(&frame) { return out; }
        out += "\x1b[?2026h\x1b[?25l";
        if self.shown.is_none() { out += "\x1b[2J"; }
        for (n, row) in frame.rows.iter().enumerate() {
            if old.and_then(|o| o.rows.get(n)) != Some(row) { out += &format!("\x1b[{};1H\x1b[0m\x1b[2K{}", n + 1, row.paint(&paint)); }
        }
        if self.shown.as_ref().is_some_and(|s| s.0.rows.len() > frame.rows.len()) { out += &format!("\x1b[{};1H\x1b[0J", frame.rows.len() + 1); }
        if let Some((row, column)) = frame.cursor { out += &format!("\x1b[{};{}H\x1b[?25h", row + 1, column + 1); }
        self.shown = Some((frame, paint));
        out + "\x1b[?2026l"
    }
}

/// Leaves the terminal as it was on every way out.
struct Restore;
impl Drop for Restore { fn drop(&mut self) { terminal::restore(); } }

pub fn preferences_file() -> PathBuf { platform::data_dir().join("terminal.json") }

pub fn run(directory: String, start: Start) -> Result<()> {
    let mut input = terminal::Terminal::open().map_err(|e| format!("This terminal cannot show the screen: {e}"))?;
    let (file, visit_file) = (preferences_file(), platform::data_dir().join("visit"));
    let mut model = Model::new(directory, platform::home().to_string_lossy().into_owned());
    model.preferences = Preferences::load(&file);
    model.shows_tools = model.preferences.details;
    model.previous_visit = std::fs::read_to_string(&visit_file).ok().and_then(|t| t.trim().parse().ok()).filter(|v: &f64| v.is_finite());
    model.depth = Depth::detect(|name| std::env::var(name).ok());
    model.terminal = ["TERM_PROGRAM", "TERM"].iter().find_map(|n| std::env::var(n).ok()).unwrap_or_default();
    (model.agent, model.access, model.plan_first, model.first, model.open) = (start.agent, start.access, start.plan, start.prompt, start.open);
    if let Some(project) = start.project {
        if let Some(folder) = project.folder().filter(|f| Path::new(f).is_dir()) { model.directory = folder.into(); }
        (model.pinned, model.project) = (Some(project.id), Some(project));
    }
    if let (Some(agent), Some(name)) = (start.agent, start.model.clone()) { model.models.insert(agent, name); }
    let mut unplaced_model = start.model.filter(|_| start.agent.is_none());
    if let Some((width, height)) = terminal::size() { model.handle(Event::Resize(width, height)); }

    model.begin_intro();

    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| { terminal::restore(); hook(info); }));
    terminal::take();
    let _restore = Restore;
    let mut painter = Painter::default();
    // Drawn before anything is asked of the background service, so the screen is there at once.
    draw(&mut painter, &mut model);

    let (post, events) = channel();
    let inbox = Inbox(post);
    let link = Link::start(inbox.clone(), model.open);
    let load = |model: &Model| { let (inbox, folder, home) = (inbox.clone(), model.directory.clone(), PathBuf::from(&model.home)); std::thread::spawn(move || inbox.post(Event::Library(Box::new(Library::load(&folder, &home))))); };
    load(&model);
    let mut keys = KeyDecoder::default();
    let (mut ticked, mut glided, mut played) = (Instant::now(), Instant::now(), Instant::now());
    let mut dark = model.preferences.dark;
    let mut again: Vec<Event> = vec![];
    'screen: loop {
        let limit = if !again.is_empty() { Some(0) } else if model.is_gliding() { Some(12) } else if model.intro.is_some() { Some(FRAME.saturating_sub(played.elapsed().as_millis() as u64)) } else if keys.is_waiting() { Some(40) } else if model.is_animating() { Some(80) } else { None };
        let got = input.wait(limit.map(Duration::from_millis));
        if got.ended { break; }
        let mut queue = std::mem::take(&mut again);
        if got.resized && let Some((width, height)) = terminal::size() { painter = Painter::default(); queue.push(Event::Resize(width, height)); }
        queue.extend(events.try_iter());
        if !got.bytes.is_empty() { queue.extend(keys.feed(&got.bytes).into_iter().map(Event::Key)); } else if keys.is_waiting() && !model.is_gliding() { queue.extend(keys.flush().into_iter().map(Event::Key)); }
        if model.is_gliding() && glided.elapsed() >= Duration::from_millis(10) { glided = Instant::now(); queue.push(Event::Glide); }
        // By the clock, so a slow terminal skips frames instead of playing longer.
        while model.intro.is_some() && queue.iter().filter(|e| matches!(e, Event::Intro)).count() < FRAMES && played.elapsed() >= Duration::from_millis(FRAME) { played += Duration::from_millis(FRAME); queue.push(Event::Intro); }
        if ticked.elapsed() >= Duration::from_millis(80) { ticked = Instant::now(); queue.push(Event::Tick); }
        for event in queue {
            for effect in model.handle(event) {
                match effect {
                    Effect::Send(request, purpose) => link.send(request, purpose),
                    Effect::Watch(id) => link.watch(id),
                    Effect::Copy(text) => terminal::copy(&text),
                    Effect::Bell => terminal::send("\x07"),
                    Effect::Reload => load(&model),
                    Effect::Save => if let Err(error) = model.preferences.save(&file) { again.push(Event::Notice(format!("Your preferences could not be saved: {error}"), true)); },
                    Effect::ChangeDirectory(path) => {
                        if !Path::new(&path).is_dir() { again.push(Event::Notice(format!("There is no folder at {path}."), true)); continue; }
                        model.handle(Event::Directory(path));
                        load(&model);
                    }
                    Effect::Export { path, text } => again.push(export(&path, &text)),
                    Effect::Show(path) => again.push(match platform::reveal(Path::new(&path)) { Ok(()) => Event::Notice(format!("Opened {path}"), false), Err(error) => Event::Notice(error, true) }),
                    Effect::Visit(visit) => { if let Err(error) = hand_over(&visit) { again.push(Event::Notice(error, true)); } painter = Painter::default(); }
                    Effect::EditMessage(text) => { again.push(edit(&text)); painter = Painter::default(); }
                    Effect::EditInstructions(root) => { again.extend(edit_instructions(&root)); painter = Painter::default(); }
                    Effect::EditProject(id, text) => {
                        if let Some(event) = match edit(&text) { Event::Edited(new) if new == text.trim_end() => None, Event::Edited(new) => Some(Event::ProjectEdited(id, new)), other => Some(other) } { again.push(event); }
                        painter = Painter::default();
                    }
                    Effect::Pause => { terminal::pause(); painter = Painter::default(); }
                    Effect::Quit => break 'screen,
                }
            }
        }
        if let Some(agent) = model.agent && let Some(name) = unplaced_model.take() { model.models.insert(agent, name); }
        if model.preferences.dark != dark { dark = model.preferences.dark; let _ = model.preferences.save(&file); }
        draw(&mut painter, &mut model);
    }
    if let Some(newest) = model.tasks().iter().map(|t| t.updated_at).reduce(f64::max) && model.previous_visit.is_none_or(|v| newest > v) { let _ = write_atomic(&visit_file, newest.to_string().as_bytes()); }
    Ok(())
}

fn draw(painter: &mut Painter, model: &mut Model) {
    let title = model.preferences.title.then(|| window_title(model));
    let out = painter.update(render(model), model.paint(), title);
    if !out.is_empty() { terminal::send(&out); }
}

/// Gives the terminal to another program and takes it back when that ends.
fn hand_over(visit: &Visit) -> Result<()> {
    let name = &visit.arguments[0];
    let program = if Path::new(name).is_absolute() { PathBuf::from(name) } else { platform::which(name).ok_or(format!("{name} is not installed."))? };
    terminal::restore();
    if !visit.note.is_empty() { println!("\n{}\n", super::text::flat(&visit.note)); }
    let result = terminal::visit(&program, &visit.arguments[1..], &visit.directory);
    if visit.waits || result.as_ref().is_ok_and(|c| *c != 0) {
        let ended = match &result { Ok(0) | Err(_) => String::new(), Ok(code) => format!("It ended with code {code}. ") };
        terminal::send(&format!("\n{ended}Press enter to go back to Delegate."));
        terminal::wait_for_enter();
    }
    terminal::take();
    result.map(drop).map_err(|e| format!("{name} could not start: {e}"))
}

fn editor(path: &Path, directory: &str) -> Result<()> { hand_over(&Visit { arguments: terminal::editor(&path.to_string_lossy()), directory: directory.into(), note: String::new(), waits: false }) }

fn edit(text: &str) -> Event {
    // In the tool's own folder, which only its owner can open.
    let path = platform::data_dir().join(format!("message-{}.md", Uuid::new_v4()));
    let result = std::fs::write(&path, text).map_err(|e| e.to_string()).and_then(|()| editor(&path, &platform::home().to_string_lossy())).and_then(|()| std::fs::read_to_string(&path).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&path);
    match result { Ok(new) => Event::Edited(new.trim_end_matches(['\n', '\r']).into()), Err(error) => Event::Notice(format!("The message could not be edited: {error}"), true) }
}

fn edit_instructions(root: &str) -> Option<Event> {
    let names = ["AGENTS.md", "CLAUDE.md"].map(|n| Path::new(root).join(n));
    let path = names.iter().find(|p| p.exists()).unwrap_or(&names[0]);
    if let Err(error) = editor(path, root) { return Some(Event::Notice(error, true)); }
    path.exists().then(|| Event::Notice(format!("Tasks read {} from your last commit, so commit it to use it.", path.display()), false))
}

fn export(path: &str, text: &str) -> Event {
    use std::io::Write;
    let made = std::fs::OpenOptions::new().write(true).create_new(true).open(path).and_then(|mut f| f.write_all(text.as_bytes()));
    match made {
        Ok(()) => Event::Notice(format!("Saved {path}"), false),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Event::Notice(format!("{path} already exists. Name another file."), true),
        Err(e) => Event::Notice(format!("{path}: {e}"), true),
    }
}
