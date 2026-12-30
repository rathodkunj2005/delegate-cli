//! Talks to the background service and starts it when needed.
use crate::daemon::{self, Presence};
use crate::platform;
use crate::protocol::*;
use crate::stream::Entry;
use crate::util::Result;
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub struct Client { pub root: PathBuf }

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Client {
        let root = platform::data_dir();
        Client { root: std::path::absolute(&root).unwrap_or(root) }
    }

    fn presence(&self) -> Option<Presence> { serde_json::from_slice(&std::fs::read(self.root.join("service.json")).ok()?).ok() }

    fn exchange(&self, request: &Request, limit: Duration) -> std::io::Result<Reply> {
        let stream = platform::connect(&self.root)?;
        let mut data = serde_json::to_vec(&serde_json::json!({ "version": VERSION, "request": request }))?;
        if data.len() >= MAXIMUM_MESSAGE { return Err(std::io::Error::other("That message is too large.")); }
        data.push(b'\n');
        let (send, receive) = mpsc::channel();
        // A read on a pipe has no time limit on every system, so another thread waits for it.
        std::thread::spawn(move || {
            let result = (&stream).write_all(&data).and_then(|()| {
                let mut line = Vec::new();
                BufReader::new(&stream).take(MAXIMUM_MESSAGE as u64 + 1).read_until(b'\n', &mut line)?;
                serde_json::from_slice(&line).map_err(|_| std::io::Error::other("The background service gave no answer that could be read."))
            });
            let _ = send.send(result);
        });
        receive.recv_timeout(limit).unwrap_or_else(|_| Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "The background service did not answer in time.")))
    }

    fn is_up(&self) -> bool { platform::connect(&self.root).is_ok() }

    /// Starts the service, or replaces one from another build. Agents that are working go on.
    pub fn ensure(&self) -> Result<()> {
        if self.is_up() {
            let Some(presence) = self.presence() else { return Ok(()) };
            let older = version(&presence.version) <= version(env!("CARGO_PKG_VERSION"));
            if presence.build == daemon::build() || !older || platform::is_agent(std::process::id()) { return Ok(()); }
            let _ = self.exchange(&Request::Shutdown {}, Duration::from_secs(10));
            let started = Instant::now();
            while platform::is_alive(presence.owner) && started.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(30)); }
        }
        // A service started by an agent would keep that agent's write limits.
        if platform::is_agent(std::process::id()) { return Err("Delegate is not running, and an agent cannot start it.".into()); }
        platform::private_dir(&self.root).map_err(|e| format!("{}: {e}", self.root.display()))?;
        let path = self.root.join("service.log");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_048_576) { let _ = std::fs::remove_file(&path); }
        let log = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| e.to_string())?;
        let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        command.arg(daemon::ARGUMENT).arg(&self.root).current_dir(&self.root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
        let mut child = platform::spawn_detached(&mut command).map_err(|e| format!("The background service could not start: {e}"))?;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(15) {
            if self.is_up() { return Ok(()); }
            // Ending at once with success means that another terminal started it first.
            if child.try_wait().ok().flatten().is_some_and(|s| !s.success()) { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        let log = std::fs::read_to_string(&path).unwrap_or_default();
        Err(format!("The background service did not start. {}", log.lines().last().unwrap_or("")))
    }

    pub fn call(&self, request: &Request, seconds: u64) -> Result<Reply> { self.exchange(request, Duration::from_secs(seconds)).map_err(|e| e.to_string()) }

    /// Sends a request that must not be lost. Creating is safe to repeat, because the task keeps its ID.
    pub fn deliver(&self, request: &Request) -> Result<Reply> {
        self.call(request, 60).or_else(|_| { self.ensure()?; self.call(request, 60) })
    }

    pub fn board(&self) -> Result<Board> {
        match self.call(&Request::Board {}, 30)? { Reply::Board { board } => Ok(board), Reply::Failed { message } => Err(message), _ => Err(UNEXPECTED.into()) }
    }
    pub fn detail(&self, id: Uuid) -> Result<Detail> {
        match self.call(&Request::Task { id }, 30)? { Reply::Task { detail } => Ok(*detail), Reply::Failed { message } => Err(message), _ => Err(UNEXPECTED.into()) }
    }
    pub fn review(&self, id: Uuid) -> Result<Review> {
        match self.call(&Request::Review { id }, 120)? { Reply::Review { review } => Ok(review), Reply::Failed { message } => Err(message), _ => Err(UNEXPECTED.into()) }
    }
    pub fn change(&self, request: &Request, seconds: u64) -> Result<String> {
        match self.call(request, seconds)? { Reply::Done { message } => Ok(message), Reply::Failed { message } => Err(message), _ => Err(UNEXPECTED.into()) }
    }
    pub fn text(&self, request: &Request) -> Result<(String, Vec<String>)> {
        match self.call(request, 30)? { Reply::Text { title, lines } => Ok((title, lines)), Reply::Failed { message } => Err(message), _ => Err(UNEXPECTED.into()) }
    }
}

/// Reads a transcript as it grows.
pub struct Feed { path: PathBuf, read: u64 }

impl Feed {
    pub fn open(path: &str) -> Feed { Feed { path: path.into(), read: 0 } }
    pub fn poll(&mut self) -> Vec<Entry> {
        let mut data = Vec::new();
        let Ok(mut file) = std::fs::File::open(&self.path) else { return vec![] };
        if file.seek(std::io::SeekFrom::Start(self.read)).is_err() || file.read_to_end(&mut data).is_err() { return vec![]; }
        let end = data.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        self.read += end as u64;
        String::from_utf8_lossy(&data[..end]).lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }
}

pub const UNEXPECTED: &str = "The background service gave an answer that does not fit. Run delegate shutdown, then try again.";

fn version(text: &str) -> Vec<u32> { text.split('.').map(|p| p.parse().unwrap_or(0)).collect() }
