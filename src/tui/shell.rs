//! A shell inside the screen. Its output is parsed into cells and drawn from those, so nothing it prints reaches the terminal itself.
use super::link::Inbox;
use super::model::{Event, ShellView};
use super::text::{Line, Raw, Span, Style, PLAIN};
use crate::util::Result;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

type Writer = Arc<Mutex<Box<dyn Write + Send>>>;

/// Answers what programs ask of a terminal. Windows starts nothing before it knows where the cursor is.
struct Answers(Writer);
impl vt100::Callbacks for Answers {
    fn unhandled_csi(&mut self, screen: &mut vt100::Screen, first: Option<u8>, _: Option<u8>, parameters: &[&[u16]], letter: char) {
        let asked = parameters.first().and_then(|p| p.first()).copied().unwrap_or(0);
        let answer = match (first, letter, asked) {
            (None, 'n', 6) => { let (row, column) = screen.cursor_position(); format!("\x1b[{};{}R", row + 1, column + 1) }
            (None, 'n', 5) => "\x1b[0n".into(),
            (None, 'c', 0) => "\x1b[?62;22c".into(),
            _ => return,
        };
        let mut writer = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writer.write_all(answer.as_bytes()).and_then(|()| writer.flush());
    }
}

pub struct Shell {
    parser: Arc<Mutex<vt100::Parser<Answers>>>, writer: Writer, master: Option<Box<dyn MasterPty + Send>>, killer: Box<dyn ChildKiller + Send + Sync>,
    /// Set from the first new output until the screen has drawn it.
    fresh: Arc<AtomicBool>, over: Arc<AtomicBool>, size: (u16, u16), held: Vec<u8>, pid: Option<u32>,
}

const PASTE_MARKS: [&[u8]; 2] = [b"\x1b[200~", b"\x1b[201~"];

fn cells(size: (usize, usize)) -> (u16, u16) { (size.0.clamp(2, 500) as u16, size.1.clamp(2, 1_000) as u16) }

fn whole(count: u16) -> NonZeroU16 { NonZeroU16::new(count).unwrap_or(NonZeroU16::MIN) }

impl Shell {
    /// `size` is rows, then columns.
    pub fn open(directory: &str, size: (usize, usize), inbox: Inbox) -> Result<Shell> {
        let mut command = CommandBuilder::new_default_prog();
        if cfg!(windows) { command = CommandBuilder::new("powershell.exe"); command.arg("-NoLogo"); }
        Shell::start(command, directory, size, inbox)
    }

    pub fn start(mut command: CommandBuilder, directory: &str, size: (usize, usize), inbox: Inbox) -> Result<Shell> {
        let (rows, cols) = cells(size);
        let failed = |e: &dyn std::fmt::Display| format!("The terminal could not start: {e}");
        let pair = native_pty_system().openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|e| failed(&e))?;
        command.cwd(Path::new(directory));
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let mut child = pair.slave.spawn_command(command).map_err(|e| failed(&e))?;
        drop(pair.slave);
        let (pid, killer) = (child.process_id(), child.clone_killer());
        let mut reader = pair.master.try_clone_reader().map_err(|e| failed(&e))?;
        let writer: Writer = Arc::new(Mutex::new(pair.master.take_writer().map_err(|e| failed(&e))?));
        let parser = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(whole(rows), whole(cols), 0, Answers(writer.clone()))));
        let (fresh, over) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        {
            let (parser, fresh, inbox) = (parser.clone(), fresh.clone(), inbox.clone());
            std::thread::spawn(move || {
                let mut buffer = [0u8; 16_384];
                while let Ok(count) = reader.read(&mut buffer) {
                    if count == 0 { break; }
                    parser.lock().unwrap_or_else(|e| e.into_inner()).process(&buffer[..count]);
                    // One event until it is drawn, so a flood of output cannot bury the keys.
                    if !fresh.swap(true, Ordering::SeqCst) { inbox.post(Event::Shell); }
                }
            });
        }
        let ended = over.clone();
        std::thread::spawn(move || { let _ = child.wait(); ended.store(true, Ordering::SeqCst); inbox.post(Event::Shell); });
        Ok(Shell { parser, writer, master: Some(pair.master), killer, fresh, over, size: (rows, cols), held: vec![], pid })
    }

    fn parser(&self) -> MutexGuard<'_, vt100::Parser<Answers>> { self.parser.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn is_over(&self) -> bool { self.over.load(Ordering::SeqCst) }
    pub fn pid(&self) -> Option<u32> { self.pid }

    pub fn resize(&mut self, size: (usize, usize)) {
        let size = cells(size);
        if size == self.size { return; }
        self.size = size;
        self.parser().screen_mut().set_size(whole(size.0), whole(size.1));
        if let Some(master) = &self.master { let _ = master.resize(PtySize { rows: size.0, cols: size.1, pixel_width: 0, pixel_height: 0 }); }
    }

    /// Passes on what was typed, the way the program in the shell asked to get it.
    pub fn send(&mut self, bytes: &[u8]) {
        let (arrows, pastes) = { let parser = self.parser(); (parser.screen().application_cursor(), parser.screen().bracketed_paste()) };
        let mut all = std::mem::take(&mut self.held);
        all.extend(bytes);
        let mut out = Vec::with_capacity(all.len());
        let mut at = 0;
        while at < all.len() {
            let rest = &all[at..];
            if !pastes && let Some(mark) = PASTE_MARKS.iter().find(|m| rest.starts_with(m)) { at += mark.len(); continue; }
            // The start of a mark that the next read finishes.
            if !pastes && rest.len() > 2 && PASTE_MARKS.iter().any(|m| m.starts_with(rest)) { self.held = rest.to_vec(); break; }
            if arrows && rest.len() >= 3 && rest[..2] == *b"\x1b[" && (b'A'..=b'D').contains(&rest[2]) { out.extend([0x1B, b'O', rest[2]]); at += 3; continue; }
            out.push(all[at]);
            at += 1;
        }
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writer.write_all(&out).and_then(|()| writer.flush());
    }

    /// What it shows now. The next output after this posts another event.
    pub fn view(&self) -> ShellView {
        self.fresh.store(false, Ordering::SeqCst);
        let parser = self.parser();
        let screen = parser.screen();
        let (rows, columns) = (screen.size().0.get(), screen.size().1.get());
        let lines = (0..rows).map(|row| {
            let mut spans: Vec<Span> = vec![];
            for column in 0..columns {
                let Some(cell) = screen.cell(row, column).filter(|c| !c.is_wide_continuation()) else { continue };
                let style = Style { bold: cell.bold(), italic: cell.italic(), underline: cell.underline(), dim: cell.dim(), raw: Some(Raw { front: color(cell.fgcolor()), back: color(cell.bgcolor()), inverse: cell.inverse() }), ..PLAIN };
                let text = if cell.has_contents() { super::text::flat(cell.contents()) } else { " ".into() };
                match spans.last_mut() { Some(last) if last.style == style => last.text.push_str(&text), _ => spans.push(super::text::span(text, style)) }
            }
            Line { spans }
        }).collect();
        let (row, column) = screen.cursor_position();
        ShellView { lines, cursor: (!screen.hide_cursor()).then_some((row.into(), column.into())) }
    }
}

fn color(color: vt100::Color) -> Option<super::text::Shade> {
    match color { vt100::Color::Default => None, vt100::Color::Idx(n) => Some(super::text::Shade::Indexed(n)), vt100::Color::Rgb(r, g, b) => Some(super::text::Shade::Full(r, g, b)) }
}

impl Drop for Shell {
    /// Ends the shell and what runs in it. Nothing stays behind.
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.pid.filter(|_| !self.is_over()) {
            // The shell leads its own session. What it started may have groups of its own, so each is asked to end.
            let mut groups: Vec<i32> = crate::platform::descendants(pid).into_iter().chain([pid]).map(|p| unsafe { libc::getpgid(p as i32) }).filter(|g| *g > 1).collect();
            groups.sort_unstable();
            groups.dedup();
            let own = unsafe { libc::getpgrp() };
            groups.retain(|g| *g != own);
            for signal in [libc::SIGHUP, libc::SIGKILL] {
                for group in &groups { unsafe { libc::kill(-group, signal); } }
                let asked = Instant::now();
                while !self.is_over() && asked.elapsed() < Duration::from_millis(300) { std::thread::sleep(Duration::from_millis(5)); }
            }
        }
        #[cfg(windows)]
        if let Some(pid) = self.pid.filter(|_| !self.is_over()) { crate::platform::end_family(pid); }
        let _ = self.killer.kill();
        let asked = Instant::now();
        while !self.is_over() && asked.elapsed() < Duration::from_millis(500) { std::thread::sleep(Duration::from_millis(5)); }
        // On Windows this waits for the reader, so it goes on its own thread.
        if let Some(master) = self.master.take() { std::thread::spawn(move || drop(master)); }
    }
}
