//! The saved tasks. One writer: the background service.
use crate::git::{Applied, Point, Repo};
use crate::protocol::{Access, Agent, Execution, Project, Question, State};
use crate::util::{now, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const SCHEMA_VERSION: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Plan { None, Planning, Ready, Building }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place { Worktree, Copy, Scratch }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub place: Place,
    pub repo: Repo,
    /// The project checkout of a worktree, or the folder that a copy came from.
    pub source: Option<PathBuf>,
    pub branch: Option<String>,
    pub start: Point,
    pub end: Option<Point>,
    /// What someone else changed between two turns. Undo must not erase it.
    pub edited: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Accepted { pub commit: Option<String>, pub files: Vec<Applied>, pub earlier: Point }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: Uuid, pub title: String, pub request: String, pub state: State, pub execution: Execution, pub agent: Agent,
    pub project: Option<Uuid>, pub created: f64, pub updated: f64,
    pub model: Option<String>, pub effort: Option<String>, pub access: Option<Access>,
    pub plan: Plan, pub workspace: Option<Workspace>, pub session: Option<String>,
    /// Counts turns. It names the folder of the current one.
    pub run: u32,
    /// Set from before a turn starts until its result is saved.
    pub running: bool,
    /// What the next turn, or the current one, was told.
    pub prompt: Option<String>,
    /// Goes up whenever what a person may have read is no longer current.
    pub cycle: u32,
    pub messages: Vec<String>, pub attachments: Vec<String>, pub summary: Option<String>, pub error: Option<String>,
    pub questions: Vec<Question>, pub evidence: Vec<String>, pub deliverables: Vec<String>, pub changed: Vec<String>,
    pub accepted: Option<Accepted>,
    /// Which project instructions the agent's session has read. Missing in tasks saved before projects had any.
    #[serde(default)]
    pub told: Option<String>,
    /// Queued, but not before this time: the agent's limit was used up.
    #[serde(default)]
    pub resume_at: Option<f64>,
    /// How often it waited since a turn last worked.
    #[serde(default)]
    pub waits: u32,
}

impl Record {
    pub fn new(id: Uuid, title: String, request: String, agent: Agent, project: Option<Uuid>) -> Record {
        Record { id, title, request, state: State::Todo, execution: Execution::Idle, agent, project, created: now(), updated: now(), model: None, effort: None, access: None,
            plan: Plan::None, workspace: None, session: None, run: 0, running: false, prompt: None, cycle: 0, messages: vec![], attachments: vec![], summary: None, error: None,
            questions: vec![], evidence: vec![], deliverables: vec![], changed: vec![], accepted: None, told: None, resume_at: None, waits: 0 }
    }
    pub fn is_working(&self) -> bool { matches!(self.execution, Execution::Queued | Execution::Running) }
}

pub struct Store { db: Connection }

fn text(error: rusqlite::Error) -> String { format!("The task store could not be used: {error}") }

impl Store {
    pub fn open(root: &Path) -> Result<Store> {
        let db = Connection::open(root.join("tasks.sqlite")).map_err(text)?;
        db.busy_timeout(std::time::Duration::from_secs(5)).map_err(text)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(text)?;
        if version > SCHEMA_VERSION { return Err("These tasks were saved by a newer delegate. Update this one first.".into()); }
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;").map_err(text)?;
        // Version 1 demanded a folder for every project.
        if version == 1 {
            db.execute_batch("BEGIN IMMEDIATE;
                CREATE TABLE projects_2 (id TEXT PRIMARY KEY, path TEXT UNIQUE, name TEXT NOT NULL, instructions TEXT NOT NULL DEFAULT '');
                INSERT INTO projects_2 (id, path, name) SELECT id, path, name FROM projects;
                DROP TABLE projects;
                ALTER TABLE projects_2 RENAME TO projects;
                PRAGMA user_version = 2;
                COMMIT;").map_err(text)?;
        }
        db.execute_batch(&format!("
            CREATE TABLE IF NOT EXISTS tasks (id TEXT PRIMARY KEY, data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, path TEXT UNIQUE, name TEXT NOT NULL, instructions TEXT NOT NULL DEFAULT '');
            CREATE TABLE IF NOT EXISTS memories (project TEXT NOT NULL, text TEXT NOT NULL, created REAL NOT NULL);
            CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            PRAGMA user_version = {SCHEMA_VERSION};")).map_err(text)?;
        Ok(Store { db })
    }

    pub fn tasks(&self) -> Result<Vec<Record>> {
        let mut statement = self.db.prepare("SELECT data FROM tasks").map_err(text)?;
        let rows = statement.query_map([], |r| r.get::<_, String>(0)).map_err(text)?;
        rows.map(|row| serde_json::from_str(&row.map_err(text)?).map_err(|e| format!("A saved task could not be read: {e}"))).collect()
    }
    pub fn save(&self, task: &Record) -> Result<()> {
        let data = serde_json::to_string(task).map_err(|e| e.to_string())?;
        self.db.execute("INSERT INTO tasks VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET data = ?2", params![task.id.to_string(), data]).map(drop).map_err(text)
    }
    pub fn delete(&self, id: Uuid) -> Result<()> { self.db.execute("DELETE FROM tasks WHERE id = ?1", [id.to_string()]).map(drop).map_err(text) }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut statement = self.db.prepare("SELECT id, name, COALESCE(path, '') FROM projects ORDER BY name COLLATE NOCASE, path").map_err(text)?;
        let rows = statement.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))).map_err(text)?;
        rows.map(|row| { let (id, name, path) = row.map_err(text)?; Ok(Project { id: Uuid::parse_str(&id).map_err(|e| e.to_string())?, name, path }) }).collect()
    }
    pub fn save_project(&self, project: &Project, instructions: Option<&str>) -> Result<()> {
        self.db.execute("INSERT INTO projects (id, path, name, instructions) VALUES (?1, ?2, ?3, COALESCE(?4, '')) ON CONFLICT (id) DO UPDATE SET path = ?2, name = ?3, instructions = COALESCE(?4, instructions)",
            params![project.id.to_string(), project.folder(), project.name, instructions]).map(drop).map_err(text)
    }
    pub fn instructions(&self, project: Uuid) -> String { self.db.query_row("SELECT instructions FROM projects WHERE id = ?1", [project.to_string()], |r| r.get(0)).optional().ok().flatten().unwrap_or_default() }

    /// Forgets the project, its notes and its sharing answer, and leaves `tasks` without one. All of it or nothing.
    pub fn remove_project(&self, project: Uuid, tasks: &[Record]) -> Result<()> {
        let change = self.db.unchecked_transaction().map_err(text)?;
        let id = project.to_string();
        change.execute("DELETE FROM projects WHERE id = ?1", [&id]).map_err(text)?;
        change.execute("DELETE FROM memories WHERE project = ?1", [&id]).map_err(text)?;
        change.execute("DELETE FROM settings WHERE key = ?1", [format!("share.{project}")]).map_err(text)?;
        for task in tasks { self.save(task)?; }
        change.commit().map_err(text)
    }

    /// An empty project means every project.
    pub fn remember(&self, project: Option<Uuid>, note: &str) -> Result<()> {
        self.db.execute("INSERT INTO memories VALUES (?1, ?2, ?3)", params![project.map(|p| p.to_string()).unwrap_or_default(), note, now()]).map(drop).map_err(text)
    }
    pub fn memories(&self, project: Option<Uuid>) -> Result<Vec<String>> {
        let mut statement = self.db.prepare("SELECT text FROM memories WHERE project = '' OR project = ?1 ORDER BY created").map_err(text)?;
        statement.query_map([project.map(|p| p.to_string()).unwrap_or_default()], |r| r.get(0)).map_err(text)?.collect::<rusqlite::Result<_>>().map_err(text)
    }

    pub fn setting(&self, key: &str) -> Option<String> { self.db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten() }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        if value.is_empty() { return self.db.execute("DELETE FROM settings WHERE key = ?1", [key]).map(drop).map_err(text); }
        self.db.execute("INSERT INTO settings VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", [key, value]).map(drop).map_err(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_survive_reopening_and_newer_stores_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let task = Record::new(Uuid::new_v4(), "t".into(), "r".into(), Agent::Codex, None);
        let store = Store::open(folder.path()).unwrap();
        store.save(&task).unwrap();
        drop(store);
        let store = Store::open(folder.path()).unwrap();
        assert_eq!(store.tasks().unwrap(), [task]);
        store.db.execute_batch("PRAGMA user_version = 99").unwrap();
        assert!(Store::open(folder.path()).err().unwrap().contains("newer"));
    }

    #[test]
    fn a_store_from_before_keeps_its_projects() {
        let folder = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let old = Connection::open(folder.path().join("tasks.sqlite")).unwrap();
        old.execute_batch(&format!("CREATE TABLE projects (id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, name TEXT NOT NULL); INSERT INTO projects VALUES ('{id}', '/a', 'A'); PRAGMA user_version = 1;")).unwrap();
        drop(old);
        for _ in 0..2 {
            let store = Store::open(folder.path()).unwrap();
            assert_eq!(store.projects().unwrap(), [Project { id, name: "A".into(), path: "/a".into() }]);
        }
        let store = Store::open(folder.path()).unwrap();
        for name in ["one", "two"] { store.save_project(&Project { id: Uuid::new_v4(), name: name.into(), path: String::new() }, Some("Be kind")).unwrap(); }
        assert_eq!(store.projects().unwrap().iter().filter(|p| p.folder().is_none()).count(), 2);
        store.save_project(&Project { id, name: "B".into(), path: "/b".into() }, None).unwrap();
        assert_eq!(store.instructions(id), "");
    }

    #[test]
    fn a_task_saved_before_instructions_still_loads() {
        let mut saved = serde_json::to_value(Record::new(Uuid::new_v4(), "t".into(), "r".into(), Agent::Codex, None)).unwrap();
        saved.as_object_mut().unwrap().remove("told");
        assert_eq!(serde_json::from_value::<Record>(saved).unwrap().told, None);
    }
}
