//! Everything that differs by operating system. No other file may ask which one it runs on.
pub mod terminal;

use crate::util::Result;
use interprocess::local_socket::{prelude::*, ListenerOptions, Stream};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Opens a folder in the system's file manager.
pub fn reveal(path: &Path) -> Result<()> {
    let program = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    if !path.is_dir() { return Err(format!("There is no folder at {}.", path.display())); }
    let program = which(program).ok_or(format!("{program} is not installed."))?;
    let mut child = Command::new(program).arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub const DATA_VARIABLE: &str = "DELEGATE_HOME";

pub fn home() -> PathBuf { std::env::home_dir().unwrap_or_else(|| PathBuf::from("/")) }

/// This tool's own folder. The Mac app's store is never opened.
pub fn data_dir() -> PathBuf {
    if let Some(path) = std::env::var_os(DATA_VARIABLE).filter(|v| !v.is_empty()) { return PathBuf::from(path); }
    #[cfg(target_os = "macos")]
    return home().join("Library/Application Support/delegate-cli");
    #[cfg(windows)]
    return std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData/Local")).join("delegate");
    #[cfg(not(any(target_os = "macos", windows)))]
    return std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/state")).join("delegate");
}

pub fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?; }
    Ok(())
}

// MARK: Talking to the background service

#[cfg(unix)]
fn socket_path(root: &Path) -> PathBuf {
    // A socket path may hold about 100 bytes, so a deep data folder uses a short one in the temporary folder.
    let direct = root.join("control.sock");
    if direct.as_os_str().len() < 100 { return direct; }
    let owner = unsafe { libc::getuid() };
    PathBuf::from(format!("/tmp/delegate-{owner}/{}.sock", &crate::util::sha256(root.as_os_str().as_encoded_bytes())[..24]))
}

#[cfg(unix)]
pub fn listen(root: &Path) -> Result<LocalSocketListener> {
    use interprocess::local_socket::GenericFilePath;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let path = socket_path(root);
    let folder = path.parent().ok_or("The socket has no folder.")?;
    private_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    if std::fs::symlink_metadata(folder).map_err(|e| e.to_string())?.uid() != unsafe { libc::getuid() } { return Err(format!("{} belongs to another account.", folder.display())); }
    // The caller holds the service lock, so a socket that is still here belongs to a service that ended.
    let _ = std::fs::remove_file(&path);
    let name = path.as_path().to_fs_name::<GenericFilePath>().map_err(|e| e.to_string())?;
    let listener = ListenerOptions::new().name(name).create_sync().map_err(|e| e.to_string())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    Ok(listener)
}

#[cfg(unix)]
pub fn connect(root: &Path) -> std::io::Result<Stream> {
    use interprocess::local_socket::GenericFilePath;
    Stream::connect(socket_path(root).as_path().to_fs_name::<GenericFilePath>()?)
}

#[cfg(windows)]
fn pipe_name(root: &Path) -> String { format!("delegate-{}", &crate::util::sha256(root.as_os_str().as_encoded_bytes())[..32]) }

#[cfg(windows)]
pub fn listen(root: &Path) -> Result<LocalSocketListener> {
    use interprocess::local_socket::GenericNamespaced;
    use interprocess::os::windows::{local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor};
    // Only the account that owns the pipe may open it. The default would let every account read.
    let owner_only = SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)")).map_err(|e| e.to_string())?;
    let name = pipe_name(root);
    ListenerOptions::new().name(name.as_str().to_ns_name::<GenericNamespaced>().map_err(|e| e.to_string())?)
        .security_descriptor(owner_only).create_sync().map_err(|e| e.to_string())
}

#[cfg(windows)]
pub fn connect(root: &Path) -> std::io::Result<Stream> {
    use interprocess::local_socket::GenericNamespaced;
    let name = pipe_name(root);
    Stream::connect(name.as_str().to_ns_name::<GenericNamespaced>()?)
}

/// The process on the other end. None when the system does not say.
pub fn peer_pid(stream: &Stream) -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::{AsFd, AsRawFd};
        let Stream::UdSocket(socket) = stream;
        let (mut pid, mut size) = (0i32, size_of::<i32>() as libc::socklen_t);
        let result = unsafe { libc::getsockopt(socket.as_fd().as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &raw mut size) };
        return (result == 0 && pid > 0).then_some(pid as u32);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::{AsFd, AsRawFd};
        let Stream::UdSocket(socket) = stream;
        let mut who = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut size = size_of::<libc::ucred>() as libc::socklen_t;
        let result = unsafe { libc::getsockopt(socket.as_fd().as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut who).cast(), &raw mut size) };
        return (result == 0 && who.pid > 0).then_some(who.pid as u32);
    }
    #[cfg(windows)]
    {
        let Stream::NamedPipe(pipe) = stream;
        return pipe.inner().client_process_id().ok();
    }
    #[allow(unreachable_code)]
    { let _ = stream; None }
}

// MARK: Processes

/// A process ID alone can be reused. With the start time it names one process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity { pub pid: u32, pub started: u64 }

fn inspect(pids: &[Pid], commands: bool) -> System {
    let mut system = System::new();
    let kind = if commands { ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always) } else { ProcessRefreshKind::nothing() };
    system.refresh_processes_specifics(ProcessesToUpdate::Some(pids), true, kind);
    system
}

/// Linux gives the start in clock ticks after boot. A date worked out from it can move by a second between two reads.
#[cfg(target_os = "linux")]
pub fn identity(pid: u32) -> Option<Identity> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name is in brackets and may itself hold spaces and brackets.
    let fields: Vec<&str> = stat[stat.rfind(')')? + 1..].split_whitespace().collect();
    if matches!(*fields.first()?, "Z" | "X") { return None; }
    Some(Identity { pid, started: fields.get(19)?.parse().ok()? })
}

#[cfg(not(target_os = "linux"))]
pub fn identity(pid: u32) -> Option<Identity> {
    let pid = Pid::from_u32(pid);
    inspect(&[pid], false).process(pid).map(|p| Identity { pid: pid.as_u32(), started: p.start_time() })
}

pub fn is_alive(id: Identity) -> bool { identity(id.pid) == Some(id) }

/// True when the process or one of its parents is a runner, which means an agent asked.
pub fn is_agent(mut pid: u32) -> bool {
    for _ in 0..64 {
        let key = Pid::from_u32(pid);
        let system = inspect(&[key], true);
        let Some(process) = system.process(key) else { return false };
        if process.cmd().get(1).is_some_and(|a| a == crate::runner::ARGUMENT) { return true; }
        match process.parent() { Some(parent) if parent.as_u32() > 1 && parent != key => pid = parent.as_u32(), _ => return false }
    }
    false
}

/// Starts a process that keeps running when this one or its terminal ends.
pub fn spawn_detached(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe { command.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }); }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
        // Otherwise the new process keeps this one's output open, and whoever reads it waits for the end forever.
        for name in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] { unsafe { SetHandleInformation(GetStdHandle(name), HANDLE_FLAG_INHERIT, 0); } }
        command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    command.spawn()
}

/// An agent and every process it starts.
pub struct Tree {
    pub child: Child,
    #[cfg(windows)]
    job: std::os::windows::io::OwnedHandle,
}

impl Tree {
    #[cfg(unix)]
    pub fn spawn(command: &mut Command) -> std::io::Result<Tree> {
        use std::os::unix::process::CommandExt;
        Ok(Tree { child: command.process_group(0).spawn()? })
    }

    #[cfg(windows)]
    pub fn spawn(command: &mut Command) -> std::io::Result<Tree> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        let job = unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() { return Err(std::io::Error::last_os_error()); }
            OwnedHandle::from_raw_handle(handle)
        };
        let mut child = command.spawn()?;
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let error = std::io::Error::last_os_error();
            let _ = child.kill();
            return Err(error);
        }
        Ok(Tree { child, job })
    }

    /// Asks politely where the system can, or ends everything at once.
    pub fn end(&mut self, force: bool) {
        #[cfg(unix)]
        signal_group(self.child.id(), if force { libc::SIGKILL } else { libc::SIGTERM });
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            let _ = force;
            unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job.as_raw_handle(), 1); }
        }
    }
}

#[cfg(unix)]
fn signal_group(leader: u32, signal: i32) {
    if leader > 1 { unsafe { libc::kill(-(leader as i32), signal); } }
}

/// Ends an agent whose runner is gone. Does nothing when the ID now belongs to another process.
pub fn end_leftover(id: Identity) {
    if !is_alive(id) { return; }
    #[cfg(unix)]
    signal_group(id.pid, libc::SIGKILL);
    #[cfg(windows)]
    { let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &id.pid.to_string()]).output(); }
}

/// Everything a program started, and what those started.
#[cfg(unix)]
pub fn descendants(pid: u32) -> Vec<u32> {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut found = vec![pid];
    let mut at = 0;
    while at < found.len() {
        let parent = Pid::from_u32(found[at]);
        found.extend(system.processes().values().filter(|p| p.parent() == Some(parent) && p.thread_kind().is_none()).map(|p| p.pid().as_u32()));
        at += 1;
    }
    found.split_off(1)
}
/// Ends a program and everything it started.
#[cfg(windows)]
pub fn end_family(pid: u32) { let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).output(); }

#[cfg(unix)]
pub fn killed_by_signal(status: &std::process::ExitStatus) -> bool { use std::os::unix::process::ExitStatusExt; status.signal().is_some() }
#[cfg(windows)]
pub fn killed_by_signal(_: &std::process::ExitStatus) -> bool { false }

// MARK: Files

pub fn is_executable_mode(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; metadata.permissions().mode() & 0o111 != 0}
    #[cfg(windows)]
    { let _ = metadata; false }
}

pub fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return if link.parent().is_some_and(|p| p.join(target).is_dir()) { std::os::windows::fs::symlink_dir(target, link) } else { std::os::windows::fs::symlink_file(target, link) };
}

pub fn which(name: &str) -> Option<PathBuf> {
    let mut folders: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    folders.push(home().join(".local/bin"));
    #[cfg(unix)]
    folders.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    #[cfg(windows)]
    {
        if let Some(roaming) = std::env::var_os("APPDATA") { folders.push(PathBuf::from(roaming).join("npm")); }
        return folders.iter().flat_map(|f| [".exe", ".cmd", ".bat"].map(|e| f.join(format!("{name}{e}")))).find(|p| p.is_file());
    }
    #[cfg(unix)]
    folders.iter().filter(|f| f.is_absolute()).map(|f| f.join(name)).find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && is_executable_mode(&m)))
}

/// Puts this program on the PATH. Returns the installed path and its folder.
pub fn install(force: bool) -> Result<(PathBuf, PathBuf)> {
    let program = std::env::current_exe().and_then(|p| real(&p)).map_err(|e| e.to_string())?;
    let folder = home().join(".local/bin");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        let link = folder.join("delegate");
        if let Ok(existing) = std::fs::read_link(&link) {
            if existing != program && !force { return Err(format!("{} already points to {}. Use --force to replace it.", link.display(), existing.display())); }
            std::fs::remove_file(&link).map_err(|e| e.to_string())?;
        } else if link.exists() { return Err(format!("{} already exists and is not a link. Move it first.", link.display())); }
        symlink(&program, &link).map_err(|e| e.to_string())?;
        Ok((link, folder))
    }
    #[cfg(windows)]
    {
        // Links need a special right on Windows, so this is a copy. Run install again after an update.
        let copy = folder.join("delegate.exe");
        if copy.exists() && !force { return Err(format!("{} already exists. Use --force to replace it.", copy.display())); }
        std::fs::copy(&program, &copy).map_err(|e| e.to_string())?;
        Ok((copy, folder))
    }
}

// MARK: Keeping writes inside a list of folders

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteLimit { pub folders: Vec<PathBuf>, pub files: Vec<PathBuf> }

pub const SANDBOX_ARGUMENT: &str = "__limit-writes";

/// What keeps an agent's writes inside its folders here, in words. None when nothing does.
#[cfg(target_os = "macos")]
pub fn write_limit_name() -> Option<&'static str> { Path::new("/usr/bin/sandbox-exec").exists().then_some("macOS Seatbelt (sandbox-exec)") }
#[cfg(target_os = "linux")]
pub fn write_limit_name() -> Option<&'static str> {
    // Asking for the newest rules on a copy of nothing tells whether the kernel has Landlock, without limiting this process.
    let version = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<u8>(), 0usize, 1u32) };
    // Version 3 is the first that also covers truncating a file.
    (version >= 3).then_some("Linux Landlock")
}
#[cfg(windows)]
pub fn write_limit_name() -> Option<&'static str> { None }

/// The command that runs `program` with its writes limited.
#[cfg(target_os = "macos")]
pub fn limited(program: &Path, limit: &WriteLimit, _run: &Path) -> Result<(PathBuf, Vec<String>)> {
    let quote = |p: &Path| format!("\"{}\"", p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\""));
    let folders: String = limit.folders.iter().map(|p| format!("  (subpath {})\n", quote(&resolve(p)))).collect();
    // Claude Code replaces its settings file through a neighbour with the same start of the name.
    let files: String = limit.files.iter().map(|p| {
        let escaped: String = resolve(p).to_string_lossy().chars().flat_map(|c| if ".^$*+?()[]{}|\\".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
        format!("  (regex #\"^{escaped}\")\n")
    }).collect();
    let profile = format!("(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write*\n{folders}{files})\n");
    Ok((PathBuf::from("/usr/bin/sandbox-exec"), vec!["-p".into(), profile, program.to_string_lossy().into_owned()]))
}
#[cfg(target_os = "linux")]
pub fn limited(program: &Path, limit: &WriteLimit, run: &Path) -> Result<(PathBuf, Vec<String>)> {
    let file = run.join("limit.json");
    std::fs::write(&file, serde_json::to_vec(limit).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok((std::env::current_exe().map_err(|e| e.to_string())?, vec![SANDBOX_ARGUMENT.into(), file.to_string_lossy().into_owned(), program.to_string_lossy().into_owned()]))
}
#[cfg(windows)]
pub fn limited(_: &Path, _: &WriteLimit, _: &Path) -> Result<(PathBuf, Vec<String>)> { Err("Windows has no write limit here.".into()) }

/// Limits this process and then becomes the program. Returns only when that failed.
#[cfg(target_os = "linux")]
pub fn become_limited(arguments: &[String]) -> String {
    use landlock::{AccessFs, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus, ABI};
    use std::os::unix::process::CommandExt;
    let attempt = || -> std::result::Result<(), Box<dyn std::error::Error>> {
        let limit: WriteLimit = serde_json::from_slice(&std::fs::read(&arguments[0])?)?;
        let writes = AccessFs::from_write(ABI::V3);
        let mut rules = Ruleset::default().handle_access(writes)?.create()?;
        for path in &limit.folders { if path.is_dir() { rules = rules.add_rule(PathBeneath::new(PathFd::new(path)?, writes))?; } }
        for path in &limit.files { if path.is_file() { rules = rules.add_rule(PathBeneath::new(PathFd::new(path)?, writes & AccessFs::from_file(ABI::V3)))?; } }
        if rules.restrict_self()?.ruleset != RulesetStatus::FullyEnforced { return Err("This Linux kernel cannot enforce the write limit.".into()); }
        Ok(())
    };
    if arguments.len() < 2 { return "Nothing to run.".into(); }
    if let Err(error) = attempt() { return error.to_string(); }
    Command::new(&arguments[1]).args(&arguments[2..]).exec().to_string()
}
#[cfg(not(target_os = "linux"))]
pub fn become_limited(_: &[String]) -> String { "This system does not use this step.".into() }

/// Folders and files a coding agent needs besides the task folder.
pub fn agent_state() -> WriteLimit {
    let home = home();
    #[cfg(target_os = "macos")]
    return WriteLimit {
        folders: [".claude", "Library/Caches", "Library/Keychains", ".cache", ".local/state", ".local/share"].iter().map(|p| home.join(p))
            .chain(["/private/tmp", "/private/var/folders", "/dev"].map(PathBuf::from)).collect(),
        files: vec![home.join(".claude.json")],
    };
    #[cfg(not(target_os = "macos"))]
    return WriteLimit {
        folders: [".claude", ".cache", ".local/state", ".local/share"].iter().map(|p| home.join(p))
            .chain(["/tmp", "/var/tmp", "/dev"].map(PathBuf::from)).collect(),
        files: vec![],
    };
}

/// On Linux a rule covers a folder, not one file that is replaced. This keeps Claude Code's settings file inside its own folder,
/// next to the sign-in it already keeps there.
pub fn agent_environment() -> Vec<(String, String)> {
    if cfg!(target_os = "linux") && std::env::var_os("CLAUDE_CONFIG_DIR").is_none() { vec![("CLAUDE_CONFIG_DIR".into(), home().join(".claude").to_string_lossy().into_owned())] } else { vec![] }
}

/// The path with links followed. Windows spells these \\\\?\\C:\\…, which git and most programs refuse.
pub fn real(path: &Path) -> std::io::Result<PathBuf> {
    let found = path.canonicalize()?;
    let plain = found.to_str().and_then(|p| p.strip_prefix(r"\\?\")).filter(|p| p.as_bytes().get(1) == Some(&b':')).map(PathBuf::from);
    Ok(plain.unwrap_or(found))
}

/// The path with links followed, also when its last parts do not exist yet.
pub fn resolve(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut current = path;
    loop {
        if let Ok(real) = real(current) { return missing.iter().rev().fold(real, |p, n| p.join(n)); }
        let (Some(name), Some(parent)) = (current.file_name(), current.parent()) else { return path.to_path_buf() };
        missing.push(name.to_os_string());
        current = parent;
    }
}
