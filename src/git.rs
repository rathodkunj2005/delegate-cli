//! Worktrees, reviews, accepting and undoing. A review names one git tree, and accepting uses that tree or nothing.
use crate::platform;
use crate::util::{list, Result};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const NORMAL: Duration = Duration::from_secs(60);
/// Commit hooks may run a whole test suite.
const COMMIT: Duration = Duration::from_secs(900);
const LARGEST_SCANNED: u64 = 32 * 1_048_576;

pub struct Output { pub ok: bool, pub code: Option<i32>, pub stdout: Vec<u8>, pub stderr: String }

/// Runs a program to its end or its limit.
pub fn capture(command: &mut Command, limit: Duration) -> Result<Output> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{name} could not start: {e}"))?;
    let mut streams: Vec<Box<dyn Read + Send>> = vec![Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
    let mut readers = streams.drain(..).map(|mut s| std::thread::spawn(move || { let mut b = Vec::new(); let _ = s.read_to_end(&mut b); b })).collect::<Vec<_>>();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? { break status; }
        if started.elapsed() > limit { let _ = child.kill(); let _ = child.wait(); return Err(format!("{name} took too long.")); }
        std::thread::sleep(Duration::from_millis(4));
    };
    let stderr = readers.pop().unwrap().join().unwrap_or_default();
    let stdout = readers.pop().unwrap().join().unwrap_or_default();
    Ok(Output { ok: status.success(), code: status.code(), stdout, stderr: String::from_utf8_lossy(&stderr).trim().to_string() })
}

/// A checkout, or a plain folder whose history is kept somewhere the agent cannot write.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Repo { pub root: PathBuf, pub history: Option<PathBuf> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change { pub status: char, pub path: String }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point { pub head: String, pub tree: String }

pub struct Snapshot { pub point: Point, pub left_out: Vec<String> }

/// One file of a tree. The bytes stay in git.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stored { pub mode: String, pub blob: String }

/// One file that accepting changed in a plain folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Applied { pub path: String, pub before: Option<Stored>, pub after: Option<Stored> }

impl Repo {
    pub fn at(root: impl Into<PathBuf>) -> Repo { Repo { root: root.into(), history: None } }

    fn command(&self, args: &[&str], index: Option<&Path>) -> Command {
        let mut command = Command::new(platform::which("git").unwrap_or_else(|| "git".into()));
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE"] { command.env_remove(name); }
        command.current_dir(&self.root).env("GIT_TERMINAL_PROMPT", "0").env("GIT_LITERAL_PATHSPECS", "1").env("LC_ALL", "C");
        if let Some(index) = index { command.env("GIT_INDEX_FILE", index); }
        if let Some(history) = &self.history { command.arg("--git-dir").arg(history).arg("--work-tree").arg(&self.root); }
        command.args(["-c", "core.quotePath=false"]).args(args);
        command
    }

    fn bytes(&self, args: &[&str], index: Option<&Path>, limit: Duration) -> Result<Vec<u8>> {
        let out = capture(&mut self.command(args, index), limit)?;
        if out.ok { Ok(out.stdout) } else if out.stderr.is_empty() { Err(format!("git {} failed", args[0])) } else { Err(out.stderr) }
    }
    fn run(&self, args: &[&str]) -> Result<String> { self.text(args, None) }
    fn text(&self, args: &[&str], index: Option<&Path>) -> Result<String> { Ok(String::from_utf8_lossy(&self.bytes(args, index, NORMAL)?).into_owned()) }
    fn line(&self, args: &[&str]) -> Result<String> { Ok(self.run(args)?.trim().to_string()) }
    fn succeeds(&self, args: &[&str]) -> bool { capture(&mut self.command(args, None), NORMAL).is_ok_and(|o| o.ok) }
    fn names(&self, args: &[&str]) -> Result<Vec<String>> { Ok(self.run(args)?.split('\0').filter(|s| !s.is_empty()).map(Into::into).collect()) }

    pub fn toplevel(folder: &Path) -> Option<PathBuf> { Repo::at(folder).line(&["rev-parse", "--show-toplevel"]).ok().filter(|p| !p.is_empty()).map(PathBuf::from) }
    pub fn head(&self) -> Option<String> { self.line(&["rev-parse", "--verify", "-q", "HEAD"]).ok() }
    pub fn branch(&self) -> Option<String> { self.line(&["symbolic-ref", "--short", "-q", "HEAD"]).ok() }
    pub fn common_dir(&self) -> Option<PathBuf> { self.line(&["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok().map(PathBuf::from) }
    pub fn is_dirty(&self) -> bool { self.run(&["status", "--porcelain"]).is_ok_and(|s| !s.is_empty()) }

    /// Makes a separate checkout on a new branch at the project's current commit. Returns the branch.
    pub fn add_worktree(&self, path: &Path, branch: &str) -> Result<String> {
        if self.head().is_none() { return Err("This project has no commits yet. Make a first commit, then start the task.".into()); }
        if let Some(parent) = path.parent() { platform::private_dir(parent).map_err(|e| e.to_string())?; }
        let path = path.to_string_lossy();
        let mut name = branch.to_string();
        for suffix in 2..100 {
            if !self.succeeds(&["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")]) { break; }
            name = format!("{branch}-{suffix}");
        }
        self.bytes(&["worktree", "add", "-f", "-b", &name, &path, "HEAD"], None, COMMIT)?;
        Ok(name)
    }

    /// Removes the folder and keeps the branch. Fails when the folder holds changes.
    pub fn remove_worktree(&self, path: &Path) -> Result<()> { self.run(&["worktree", "remove", &path.to_string_lossy()]).map(drop) }

    /// Copies a folder without git into `copy` and records it as the starting point.
    pub fn copy_folder(source: Option<&Path>, copy: &Path, history: &Path) -> Result<Repo> {
        platform::private_dir(copy).map_err(|e| e.to_string())?;
        let mut budget = (20_000usize, 1u64 << 30);
        if let Some(source) = source { copy_tree(source, copy, &mut budget)?; }
        let repo = Repo { root: copy.into(), history: Some(history.into()) };
        // "init" does not take a work tree, so it gets the folder by name.
        let out = capture(Command::new(platform::which("git").ok_or("git is not installed.")?).args(["init", "-q", "--bare"]).arg(history), NORMAL)?;
        if !out.ok { return Err(out.stderr); }
        for (key, value) in [("core.bare", "false"), ("gc.auto", "0"), ("core.autocrlf", "false"), ("core.excludesFile", ""), ("user.name", "Delegate"), ("user.email", "delegate@localhost"), ("commit.gpgSign", "false"), ("core.hooksPath", "")] {
            repo.run(&["config", key, value])?;
        }
        // Files are kept byte for byte, whatever the folder's own attributes say.
        std::fs::create_dir_all(history.join("info")).and_then(|()| std::fs::write(history.join("info/attributes"), "* -text -filter -ident -working-tree-encoding\n")).map_err(|e| e.to_string())?;
        let empty = repo.line(&["write-tree"])?;
        let start = repo.line(&["commit-tree", &empty, "-m", "Empty"])?;
        repo.run(&["update-ref", "HEAD", &start])?;
        let snapshot = repo.snapshot()?;
        let start = repo.line(&["commit-tree", &snapshot.point.tree, "-m", "Before the task"])?;
        repo.run(&["update-ref", "HEAD", &start])?;
        Ok(repo)
    }

    /// What the folder holds now, as a git tree built in an index of its own. New files that look like secrets are left out and listed.
    pub fn snapshot(&self) -> Result<Snapshot> {
        let head = self.head().ok_or("The task folder has no commit.")?;
        let index = std::env::temp_dir().join(format!("delegate-index-{}", uuid::Uuid::new_v4()));
        let result = (|| {
            let all = self.history.is_some();
            self.text(&["read-tree", &head], Some(&index))?;
            self.text(&["add", "--update"], Some(&index))?;
            // Read with the new index: the real one may hold files the agent staged.
            let args: &[&str] = if all { &["ls-files", "--others", "-z"] } else { &["ls-files", "--others", "--exclude-standard", "-z"] };
            let new: Vec<String> = self.text(args, Some(&index))?.split('\0').filter(|s| !s.is_empty()).map(Into::into).collect();
            let (left_out, keep): (Vec<_>, Vec<_>) = new.into_iter().partition(|p| looks_secret(p, &self.root));
            for part in keep.chunks(200) {
                let mut args = vec!["add", "-f", "--"];
                args.extend(part.iter().map(String::as_str));
                self.text(&args, Some(&index))?;
            }
            Ok(Snapshot { point: Point { head: head.clone(), tree: self.text(&["write-tree"], Some(&index))?.trim().into() }, left_out })
        })();
        let _ = std::fs::remove_file(&index);
        let _ = std::fs::remove_file(index.with_extension("lock"));
        result
    }

    pub fn tree_of(&self, commit: &str) -> Result<String> { self.line(&["rev-parse", &format!("{commit}^{{tree}}")]) }

    pub fn changes(&self, from: &str, to: &str) -> Result<Vec<Change>> {
        let fields = self.names(&["diff-tree", "-r", "-z", "--no-renames", "--name-status", from, to])?;
        Ok(fields.chunks_exact(2).map(|c| Change { status: c[0].chars().next().unwrap_or('M'), path: c[1].clone() }).collect())
    }
    fn changed(&self, from: &str, to: &str) -> Vec<String> { self.changes(from, to).unwrap_or_default().into_iter().map(|c| c.path).collect() }

    pub fn diff(&self, from: &str, to: &str) -> Result<String> {
        let out = capture(&mut self.command(&["-c", "diff.external=", "diff", "--no-ext-diff", "--no-textconv", "--no-color", from, to], None), NORMAL)?;
        if out.ok { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(out.stderr) }
    }

    pub fn keep(&self, name: &str, object: &str) -> Result<()> { self.run(&["update-ref", &format!("refs/delegate/{name}"), object]).map(drop) }

    /// Commits exactly the reviewed tree and nothing else. The project's own hooks run. None when there was nothing to commit.
    pub fn commit_reviewed(&self, reviewed: &Point, message: &str) -> Result<Option<String>> {
        let now = self.snapshot()?;
        if &now.point != reviewed { return Err("The files changed after the review. Review them again.".into()); }
        let head = &reviewed.head;
        let paths = self.changed(head, &reviewed.tree);
        if paths.is_empty() { return Ok(None); }
        let index = PathBuf::from(self.line(&["rev-parse", "--path-format=absolute", "--git-path", "index"])?);
        let staging = std::fs::read(&index).ok();
        let result = (|| {
            for part in paths.chunks(200) {
                let mut args = vec!["add", "-A", "-f", "--"];
                args.extend(part.iter().map(String::as_str));
                self.run(&args)?;
            }
            if self.line(&["write-tree"])? != reviewed.tree { return Err("Files outside the review are already staged. Nothing was committed.".to_string()); }
            // A hook can fail or time out after the commit exists, so HEAD decides and not how the command ended.
            let mut command = self.command(&["commit", "-q", "-m", message], None);
            for (key, name, value) in [("user.name", "NAME", "Delegate"), ("user.email", "EMAIL", "delegate@localhost")] {
                if !self.succeeds(&["config", key]) { command.env(format!("GIT_AUTHOR_{name}"), value).env(format!("GIT_COMMITTER_{name}"), value); }
            }
            let ended = capture(&mut command, COMMIT);
            let made = self.head().unwrap_or_default();
            if &made == head {
                let out = ended?;
                return Err(if out.stderr.is_empty() { "Git made no commit.".into() } else { out.stderr });
            }
            Ok(made)
        })();
        let made = match result {
            Ok(made) => made,
            Err(error) => {
                if self.head().as_ref() == Some(head) { let _ = match staging { Some(data) => crate::util::write_atomic(&index, &data), None => std::fs::remove_file(&index) }; }
                return Err(error);
            }
        };
        let parents = self.line(&["show", "-s", "--format=%P", &made])?;
        let tree = self.tree_of(&made)?;
        if tree != reviewed.tree || &parents != head {
            let what = self.changed(&reviewed.tree, &tree);
            let what = if what.is_empty() { "made another commit".into() } else { format!("changed {}", list(&what, 8)) };
            return Err(format!("A commit hook {what} after you accepted. The commit {} stays on this computer and needs a new review.", &made[..10]));
        }
        if self.snapshot()?.point.tree != reviewed.tree { return Err("A commit hook changed files in the task folder after you accepted. They need a new review.".into()); }
        Ok(Some(made))
    }

    /// Puts a worktree back to where the task started. Refuses when that would lose anyone else's work.
    pub fn undo_run(&self, start: &Point, end: &Point, edited: &[String], branch: &str, keep_as: &str) -> Result<usize> {
        if self.branch().as_deref() != Some(branch) { return Err(format!("The task folder is no longer on the branch {branch}. Switch it back before undoing.")); }
        if !edited.is_empty() { return Err(format!("You changed {} between runs. Undoing the whole task would erase that, so nothing was changed.", list(edited, 6))); }
        let now = self.snapshot()?;
        if now.point.head != end.head { return Err(format!("The branch {branch} has new commits since the agent finished. Revert them yourself first.")); }
        if now.point.tree != end.tree { return Err(format!("You changed {} after the agent finished. Undo would erase that, so nothing was changed.", list(&self.changed(&end.tree, &now.point.tree), 6))); }
        if start.head != end.head && !self.succeeds(&["merge-base", "--is-ancestor", &start.head, &end.head]) { return Err("The branch no longer builds on the commit the task started from.".into()); }
        let changes = self.changes(&end.tree, &start.tree)?;
        self.keep(keep_as, &end.tree)?;
        if end.head != start.head { self.keep(&format!("{keep_as}-commits"), &end.head)?; }
        self.run(&["reset", "--hard", "-q", &start.head])?;
        for change in changes.iter().filter(|c| c.status == 'D') { remove_file(&self.root, &change.path)?; }
        if self.snapshot()?.point != *start { return Err("The folder could not be put back completely. The agent's version is saved in git.".into()); }
        Ok(changes.len())
    }

    /// Adds a commit that reverses an accepted one. History is not rewritten.
    pub fn undo_commit(&self, accepted: &str) -> Result<usize> {
        if !self.succeeds(&["merge-base", "--is-ancestor", accepted, "HEAD"]) { return Err("The accepted commit is not on this branch any more, so there is nothing here to revert.".into()); }
        let parent = format!("{accepted}^");
        let paths = self.changed(&parent, accepted);
        let shared = |others: Vec<String>| others.into_iter().filter(|p| paths.contains(p)).collect::<Vec<_>>();
        let later = shared(self.changed(accepted, "HEAD"));
        if !later.is_empty() { return Err(format!("Later commits changed {} too. A revert would undo those as well, so nothing was changed.", list(&later, 6))); }
        let head = self.head().unwrap_or_default();
        let dirty = shared(self.changed(&head, &self.snapshot()?.point.tree));
        if !dirty.is_empty() { return Err(format!("You have uncommitted edits in {}. Commit or discard them first.", list(&dirty, 6))); }
        if let Err(error) = self.run(&["revert", "--no-edit", accepted]) {
            let _ = self.run(&["revert", "--abort"]);
            return Err(format!("Git could not reverse the accepted change cleanly, so nothing was changed. {error}"));
        }
        Ok(paths.len())
    }

    // MARK: Plain folders

    fn stored(&self, tree: &str, path: &str) -> Result<Option<Stored>> {
        let out = self.run(&["ls-tree", "-z", tree, "--", path])?;
        Ok(out.split('\0').next().and_then(|l| l.split_once('\t')).map(|(meta, _)| { let mut f = meta.split(' '); Stored { mode: f.next().unwrap_or("").into(), blob: f.nth(1).unwrap_or("").into() } }))
    }

    /// The files that differ between two trees, and those in `folder` that are neither version.
    pub fn compare(&self, folder: &Path, from: &str, to: &str) -> Result<(Vec<Applied>, Vec<String>)> {
        let (mut files, mut conflicts) = (Vec::new(), Vec::new());
        for change in self.changes(from, to)? {
            let file = Applied { before: self.stored(from, &change.path)?, after: self.stored(to, &change.path)?, path: change.path };
            if !self.matches(folder, &file.path, &file.before)? && !self.matches(folder, &file.path, &file.after)? { conflicts.push(file.path.clone()); }
            files.push(file);
        }
        Ok((files, conflicts))
    }

    fn matches(&self, folder: &Path, path: &str, wanted: &Option<Stored>) -> Result<bool> {
        let full = inside(folder, path)?;
        let Ok(metadata) = std::fs::symlink_metadata(&full) else { return Ok(wanted.is_none()) };
        let Some(wanted) = wanted else { return Ok(false) };
        let blob = self.bytes(&["cat-file", "blob", &wanted.blob], None, NORMAL)?;
        if metadata.is_symlink() { return Ok(wanted.mode == "120000" && std::fs::read_link(&full).is_ok_and(|t| t.as_os_str().as_encoded_bytes() == blob)); }
        let same_mode = cfg!(windows) || (wanted.mode == "100755") == platform::is_executable_mode(&metadata);
        Ok(metadata.is_file() && wanted.mode != "120000" && same_mode && std::fs::read(&full).is_ok_and(|d| d == blob))
    }

    fn place(&self, folder: &Path, path: &str, wanted: &Option<Stored>) -> Result<()> {
        let Some(wanted) = wanted else { return remove_file(folder, path) };
        let full = inside(folder, path)?;
        let blob = self.bytes(&["cat-file", "blob", &wanted.blob], None, NORMAL)?;
        let write = || -> std::io::Result<()> {
            if let Some(parent) = full.parent() { std::fs::create_dir_all(parent)?; }
            if wanted.mode == "120000" {
                if std::fs::symlink_metadata(&full).is_ok() { std::fs::remove_file(&full)?; }
                return platform::symlink(Path::new(&*String::from_utf8_lossy(&blob)), &full);
            }
            crate::util::write_atomic(&full, &blob)?;
            #[cfg(unix)]
            { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&full, std::fs::Permissions::from_mode(if wanted.mode == "100755" { 0o755 } else { 0o644 }))?; }
            Ok(())
        };
        write().map_err(|e| format!("{path}: {e}"))
    }

    /// Moves every file from its earlier to its later version, or back. Changes nothing when one of them is neither.
    pub fn apply(&self, folder: &Path, files: &[Applied], back: bool) -> Result<()> {
        let sides = |f: &Applied| if back { (f.after.clone(), f.before.clone()) } else { (f.before.clone(), f.after.clone()) };
        let mut conflicts = Vec::new();
        for file in files { let (old, new) = sides(file); if !self.matches(folder, &file.path, &old)? && !self.matches(folder, &file.path, &new)? { conflicts.push(file.path.clone()); } }
        if !conflicts.is_empty() { return Err(format!("These files changed in your folder in the meantime: {}. Nothing was changed.", list(&conflicts, 8))); }
        for (done, file) in files.iter().enumerate() {
            if let Err(error) = self.place(folder, &file.path, &sides(file).1) {
                for earlier in &files[..done] { let _ = self.place(folder, &earlier.path, &sides(earlier).0); }
                return Err(format!("{error}. The files that were already changed were put back."));
            }
        }
        Ok(())
    }
}

/// The full path, refused when a link on the way leads out of the folder.
fn inside(folder: &Path, path: &str) -> Result<PathBuf> {
    let full = folder.join(path);
    let real = platform::resolve(folder);
    if Path::new(path).components().any(|c| !matches!(c, std::path::Component::Normal(_))) || !platform::resolve(full.parent().unwrap_or(folder)).starts_with(&real) { return Err(format!("{path} is outside the folder.")); }
    Ok(full)
}

fn remove_file(folder: &Path, path: &str) -> Result<()> {
    let full = inside(folder, path)?;
    match std::fs::remove_file(&full) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{path}: {e}")), _ => {} }
    let mut parent = full.parent();
    while let Some(folder_now) = parent.filter(|p| *p != folder && p.starts_with(folder)) {
        // Fails for a folder that still holds something, which is where this ends.
        if std::fs::remove_dir(folder_now).is_err() { break; }
        parent = folder_now.parent();
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path, budget: &mut (usize, u64)) -> Result<()> {
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        let metadata = std::fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if entry.file_name() == ".git" { return Err(format!("{} is a git project. Start the task inside it.", from.display())); }
        let size = if metadata.is_file() { metadata.len() } else { 0 };
        if budget.0 == 0 || budget.1 < size { return Err("This folder is too large to copy for a task: the limit is 20,000 files and 1 GB. Use a smaller folder, or run git init in this one.".into()); }
        *budget = (budget.0 - 1, budget.1 - size);
        let copied = if metadata.is_symlink() { std::fs::read_link(&path).and_then(|t| platform::symlink(&t, &target)) }
            else if metadata.is_dir() { std::fs::create_dir_all(&target).map_err(|e| e.to_string())?; copy_tree(&path, &target, budget)?; Ok(()) }
            else if metadata.is_file() { std::fs::copy(&path, &target).map(drop) }
            else { Ok(()) };
        copied.map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// True for a new file that must not go into git: its name or text looks like a secret, or it cannot be read.
fn looks_secret(path: &str, root: &Path) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let example = [".example", ".sample", ".template"].iter().any(|e| name.ends_with(e));
    if !example && (name == ".env" || name.starts_with(".env.") || name.ends_with(".env")
        || [".pem", ".key", ".p12", ".pfx", ".keystore", ".jks", ".mobileprovision"].iter().any(|e| name.ends_with(e))
        || ["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa", ".npmrc", ".netrc", ".pypirc", "credentials", "credentials.json", "secrets.json", "secrets.yaml", "secrets.yml"].contains(&name.as_str())) { return true; }
    let full = root.join(path);
    let Ok(metadata) = std::fs::symlink_metadata(&full) else { return true };
    if metadata.is_symlink() { return false; }
    if !metadata.is_file() || metadata.len() > LARGEST_SCANNED { return true; }
    std::fs::read(&full).map_or(true, |data| holds_secret(&data))
}

fn holds_secret(data: &[u8]) -> bool {
    let token = |start: &[u8], length: usize| data.windows(start.len() + length).any(|w| w.starts_with(start) && w[start.len()..].iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')));
    let words = |needle: &[u8]| data.windows(needle.len()).any(|w| w == needle);
    words(b"PRIVATE KEY-----") || token(b"AKIA", 16) || token(b"ghp_", 36) || token(b"github_pat_", 40) || token(b"sk-ant-", 20) || token(b"sk-proj-", 20) || token(b"xoxb-", 20) || token(b"xoxp-", 20)
}

pub fn slug(title: &str) -> String {
    let words: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let joined = words.split('-').filter(|w| !w.is_empty()).take(6).collect::<Vec<_>>().join("-");
    if joined.is_empty() { "task".into() } else { joined.chars().take(40).collect::<String>().trim_end_matches('-').into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, Repo) {
        let folder = tempfile::tempdir().unwrap();
        let repo = Repo::at(crate::platform::real(folder.path()).unwrap());
        for args in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "T"], &["config", "user.email", "t@example.com"], &["config", "commit.gpgSign", "false"], &["config", "core.autocrlf", "false"]] { repo.run(args).unwrap(); }
        write(&repo, "a.txt", "one\n");
        repo.run(&["add", "."]).unwrap();
        repo.run(&["commit", "-q", "-m", "start"]).unwrap();
        (folder, repo)
    }
    fn write(repo: &Repo, path: &str, text: &str) { std::fs::write(repo.root.join(path), text).unwrap(); }

    #[test]
    fn only_the_reviewed_tree_is_committed() {
        let (_folder, repo) = project();
        write(&repo, "a.txt", "two\n");
        write(&repo, "new.txt", "new\n");
        let review = repo.snapshot().unwrap().point;
        write(&repo, "a.txt", "three\n");
        assert!(repo.commit_reviewed(&review, "x").unwrap_err().contains("changed after the review"));
        write(&repo, "a.txt", "two\n");
        let made = repo.commit_reviewed(&review, "x").unwrap().unwrap();
        assert_eq!(repo.tree_of(&made).unwrap(), review.tree);
        assert_eq!(repo.undo_commit(&made).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(repo.root.join("a.txt")).unwrap(), "one\n");
    }

    #[test]
    fn a_staged_secret_stops_the_commit_and_leaves_staging_alone() {
        let (_folder, repo) = project();
        write(&repo, "a.txt", "two\n");
        write(&repo, ".env", "A=1\n");
        repo.run(&["add", ".env"]).unwrap();
        let review = repo.snapshot().unwrap();
        assert_eq!(review.left_out, [".env"]);
        assert!(repo.commit_reviewed(&review.point, "x").unwrap_err().contains("already staged"));
        assert_eq!(repo.run(&["diff", "--cached", "--name-only"]).unwrap().trim(), ".env");
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_that_changes_the_commit_is_reported() {
        let (_folder, repo) = project();
        let hook = repo.root.join(".git/hooks/pre-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\necho hooked > a.txt\ngit add a.txt\n").unwrap();
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        write(&repo, "a.txt", "two\n");
        let review = repo.snapshot().unwrap().point;
        assert!(repo.commit_reviewed(&review, "x").unwrap_err().starts_with("A commit hook changed a.txt"));
    }

    #[test]
    fn undoing_a_run_refuses_to_lose_later_edits() {
        let (folder, repo) = project();
        let path = crate::platform::real(folder.path()).unwrap().join("work/tree");
        let branch = repo.add_worktree(&path, "delegate/x").unwrap();
        let work = Repo::at(&path);
        let start = work.snapshot().unwrap().point;
        std::fs::create_dir(path.join("d")).unwrap();
        write(&work, "d/new.txt", "n\n");
        std::fs::remove_file(path.join("a.txt")).unwrap();
        let end = work.snapshot().unwrap().point;
        write(&work, "mine.txt", "mine\n");
        assert!(work.undo_run(&start, &end, &[], &branch, "t/1").unwrap_err().contains("mine.txt"));
        std::fs::remove_file(path.join("mine.txt")).unwrap();
        assert_eq!(work.undo_run(&start, &end, &[], &branch, "t/1").unwrap(), 2);
        assert!(path.join("a.txt").exists() && !path.join("d").exists());
        assert_eq!(repo.line(&["rev-parse", "refs/delegate/t/1"]).unwrap(), end.tree);
    }

    #[test]
    fn a_plain_folder_changes_only_on_accept_and_goes_back() {
        let folder = tempfile::tempdir().unwrap();
        let (source, copy, history) = (folder.path().join("s"), folder.path().join("c"), folder.path().join("h"));
        std::fs::create_dir(&source).unwrap();
        std::fs::write(source.join("a.txt"), "one\r\n").unwrap();
        std::fs::write(source.join(".gitignore"), "b.txt\n").unwrap();
        let repo = Repo::copy_folder(Some(&source), &copy, &history).unwrap();
        let before = repo.snapshot().unwrap().point.tree;
        assert_eq!(before, repo.tree_of("HEAD").unwrap());
        std::fs::write(copy.join("a.txt"), "two\r\n").unwrap();
        std::fs::write(copy.join("b.txt"), "b").unwrap();
        let after = repo.snapshot().unwrap().point.tree;
        let (files, conflicts) = repo.compare(&source, &before, &after).unwrap();
        assert_eq!((files.len(), conflicts.len()), (2, 0));
        std::fs::write(source.join("a.txt"), "mine").unwrap();
        assert!(repo.apply(&source, &files, false).unwrap_err().contains("a.txt"));
        assert!(!source.join("b.txt").exists());
        std::fs::write(source.join("a.txt"), "one\r\n").unwrap();
        repo.apply(&source, &files, false).unwrap();
        assert_eq!(std::fs::read(source.join("a.txt")).unwrap(), b"two\r\n");
        repo.apply(&source, &files, true).unwrap();
        assert!(std::fs::read(source.join("a.txt")).unwrap() == b"one\r\n" && !source.join("b.txt").exists());
    }

    #[test]
    fn secrets_are_recognised() {
        assert!(holds_secret(b"x -----BEGIN RSA PRIVATE KEY----- y"));
        assert!(!holds_secret(b"sk-ant-short"));
        assert_eq!(slug("Fix: the Login page, please do it now ok"), "fix-the-login-page-please-do");
        assert_eq!(slug("日本"), "task");
    }
}
