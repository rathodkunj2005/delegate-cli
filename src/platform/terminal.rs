//! The person's terminal: raw keys in, sizes, and a way for other threads to wake the screen.
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use system::*;

/// Terminals on Windows use ctrl+v to paste, so it never arrives here.
pub const PASTE_KEY_TAKEN: bool = cfg!(windows);
static ACTIVE: AtomicBool = AtomicBool::new(false);
// Saves the window title, turns the mouse wheel into arrow keys on this screen, and asks for the background color.
const ENTER: &str = "\x1b[?1049h\x1b[22;0t\x1b[?1007s\x1b[?1007h\x1b[?2004h\x1b]11;?\x07";
const LEAVE: &str = "\x1b[?2026l\x1b[?2004l\x1b[?25h\x1b[0m\x1b[23;0t\x1b[?1007r\x1b[?1049l";

#[derive(Debug, Default)]
pub struct Input { pub bytes: Vec<u8>, pub resized: bool, /** The terminal went away, or something asked this program to end. */ pub ended: bool }

pub fn send(text: &str) { use std::io::Write; let mut out = std::io::stdout().lock(); let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush()); }

/// Puts the terminal back. Safe to call twice.
pub fn restore() { if ACTIVE.swap(false, Ordering::SeqCst) { send(LEAVE); set_raw(false); } }
pub fn take() { set_raw(true); ACTIVE.store(true, Ordering::SeqCst); send(ENTER); }

/// Runs another program in this terminal and gives its exit code.
pub fn visit(program: &std::path::Path, arguments: &[String], directory: &str) -> std::io::Result<i32> {
    let _quiet = ignore_interrupts();
    let status = Command::new(program).args(arguments).current_dir(directory).status()?;
    Ok(status.code().unwrap_or(128))
}

/// Forgets what was typed at the other program first.
pub fn wait_for_enter() { forget_typed(); let _ = std::io::stdin().read_line(&mut String::new()); }

/// Over SSH the clipboard belongs to the terminal at the other end, which most terminals accept as a code.
pub fn copy(text: &str) {
    let local = std::env::var_os("SSH_CONNECTION").is_none() && CLIPBOARDS.iter().any(|(name, arguments)| {
        let Some(path) = super::which(name) else { return false };
        let Ok(mut child) = Command::new(path).args(*arguments).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
        let sent = child.stdin.take().is_some_and(|mut pipe| { use std::io::Write; pipe.write_all(&clipboard_bytes(text)).is_ok() });
        child.wait().is_ok_and(|s| s.success()) && sent
    });
    if !local { send(&format!("\x1b]52;c;{}\x07", base64(text.as_bytes()))); }
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.chunks(3).flat_map(|c| {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        (0..4).map(move |i| if i <= c.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
    }).collect()
}

#[cfg(unix)]
mod system {
    use super::*;
    use std::sync::atomic::AtomicI32;
    use std::sync::OnceLock;

    /// Unix terminals say what they can do in their variables.
    pub const FULL_COLOR: bool = false;
    pub(super) const CLIPBOARDS: &[(&str, &[&str])] = if cfg!(target_os = "macos") { &[("pbcopy", &[])] } else { &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"]), ("xsel", &["-ib"])] };
    pub(super) fn clipboard_bytes(text: &str) -> Vec<u8> { text.into() }

    static WAKE: AtomicI32 = AtomicI32::new(-1);
    static RESIZED: AtomicBool = AtomicBool::new(false);
    static ENDED: AtomicBool = AtomicBool::new(false);
    static SAVED: OnceLock<libc::termios> = OnceLock::new();

    // Only what is allowed inside a signal handler: a store and a write.
    pub fn wake() { unsafe { libc::write(WAKE.load(Ordering::SeqCst), b"w".as_ptr().cast(), 1); } }
    extern "C" fn on_resize(_: libc::c_int) { RESIZED.store(true, Ordering::SeqCst); wake(); }
    extern "C" fn on_end(_: libc::c_int) { ENDED.store(true, Ordering::SeqCst); wake(); }
    extern "C" fn on_nothing(_: libc::c_int) {}
    fn on(signal: libc::c_int, handler: extern "C" fn(libc::c_int)) { unsafe { libc::signal(signal, handler as *const () as libc::sighandler_t); } }

    pub struct Terminal { read: libc::c_int }

    impl Terminal {
        pub fn open() -> std::io::Result<Terminal> {
            let mut ends = [0; 2];
            let mut mode = unsafe { std::mem::zeroed::<libc::termios>() };
            unsafe {
                if libc::tcgetattr(0, &mut mode) != 0 || libc::pipe(ends.as_mut_ptr()) != 0 { return Err(std::io::Error::last_os_error()); }
                for end in ends { libc::fcntl(end, libc::F_SETFL, libc::O_NONBLOCK); libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC); }
            }
            let _ = SAVED.set(mode);
            WAKE.store(ends[1], Ordering::SeqCst);
            on(libc::SIGWINCH, on_resize);
            for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] { on(signal, on_end); }
            Ok(Terminal { read: ends[0] })
        }

        pub fn wait(&mut self, limit: Option<Duration>) -> Input {
            let mut files = [0, self.read].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
            unsafe { libc::poll(files.as_mut_ptr(), 2, limit.map_or(-1, |l| l.as_millis() as libc::c_int)); }
            let mut input = Input { resized: RESIZED.swap(false, Ordering::SeqCst), ended: ENDED.load(Ordering::SeqCst), bytes: vec![] };
            let mut buffer = [0u8; 65_536];
            if files[1].revents != 0 { while unsafe { libc::read(self.read, buffer.as_mut_ptr().cast(), 256) } > 0 {} }
            if files[0].revents & libc::POLLIN != 0 {
                let count = unsafe { libc::read(0, buffer.as_mut_ptr().cast(), buffer.len()) };
                if count > 0 { input.bytes = buffer[..count as usize].to_vec(); }
                else if count == 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted { input.ended = true; }
            } else if files[0].revents != 0 { input.ended = true; }
            input
        }
    }

    pub(super) fn set_raw(raw: bool) {
        let Some(mut mode) = SAVED.get().copied() else { return };
        unsafe { if raw { libc::cfmakeraw(&mut mode); } libc::tcsetattr(0, libc::TCSANOW, &mode); }
    }

    pub fn size() -> Option<(usize, usize)> {
        let mut size = unsafe { std::mem::zeroed::<libc::winsize>() };
        let known = unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col > 0 && size.ws_row > 0;
        known.then_some((size.ws_col.into(), size.ws_row.into()))
    }

    pub(super) fn forget_typed() { unsafe { libc::tcflush(0, libc::TCIFLUSH); } }

    /// ctrl+z. Returns when the person comes back.
    pub fn pause() { restore(); unsafe { libc::signal(libc::SIGTSTP, libc::SIG_DFL); libc::kill(0, libc::SIGTSTP); } take(); }

    /// Keys such as ctrl+c belong to the visitor. A handler, unlike ignoring, is reset in the program that starts.
    pub(super) struct Quiet;
    pub(super) fn ignore_interrupts() -> Quiet { for signal in [libc::SIGINT, libc::SIGQUIT] { on(signal, on_nothing); } Quiet }
    impl Drop for Quiet { fn drop(&mut self) { on(libc::SIGINT, on_end); unsafe { libc::signal(libc::SIGQUIT, libc::SIG_DFL); } } }

    /// What runs a line typed after an exclamation mark.
    pub fn shell(command: &str) -> Vec<String> { vec![std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into()), "-lc".into(), command.into()] }
    /// The shell splits the setting, so "code --wait" works.
    pub fn editor(path: &str) -> Vec<String> { ["/bin/sh", "-c", "${VISUAL:-${EDITOR:-vi}} \"$1\"", "sh", path].map(Into::into).into() }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::sync::atomic::{AtomicU32, AtomicUsize};
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Console::*;
    use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

    /// Every Windows 10 and 11 console draws full color, but only some say so.
    pub const FULL_COLOR: bool = true;
    pub(super) const CLIPBOARDS: &[(&str, &[&str])] = &[("clip", &[])];
    pub(super) fn clipboard_bytes(text: &str) -> Vec<u8> { std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect() }

    static WAKE: AtomicUsize = AtomicUsize::new(0);
    static SAVED: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static VISITING: AtomicBool = AtomicBool::new(false);
    fn handles() -> [HANDLE; 2] { unsafe { [GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE)] } }
    pub fn wake() { unsafe { SetEvent(WAKE.load(Ordering::SeqCst) as HANDLE); } }
    /// While another program has the console, ctrl+c is for that program only.
    unsafe extern "system" fn on_control(kind: u32) -> windows_sys::core::BOOL { (kind <= CTRL_BREAK_EVENT && VISITING.load(Ordering::SeqCst)).into() }

    pub struct Terminal { half: Option<u16> }

    impl Terminal {
        pub fn open() -> std::io::Result<Terminal> {
            for (handle, saved) in handles().into_iter().zip(&SAVED) {
                let mut mode = 0;
                if unsafe { GetConsoleMode(handle, &mut mode) } == 0 { return Err(std::io::Error::last_os_error()); }
                saved.store(mode, Ordering::SeqCst);
            }
            unsafe {
                let event = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
                if event.is_null() { return Err(std::io::Error::last_os_error()); }
                WAKE.store(event as usize, Ordering::SeqCst);
                SetConsoleCtrlHandler(Some(on_control), 1);
            }
            Ok(Terminal { half: None })
        }

        pub fn wait(&mut self, limit: Option<Duration>) -> Input {
            let keyboard = handles()[0];
            let waited = [keyboard, WAKE.load(Ordering::SeqCst) as HANDLE];
            unsafe { WaitForMultipleObjects(2, waited.as_ptr(), 0, limit.map_or(INFINITE, |l| l.as_millis() as u32)); }
            let mut input = Input::default();
            loop {
                let (mut count, mut records) = (0, [unsafe { std::mem::zeroed::<INPUT_RECORD>() }; 256]);
                if unsafe { GetNumberOfConsoleInputEvents(keyboard, &mut count) } == 0 { input.ended = true; return input; }
                if count == 0 { return input; }
                if unsafe { ReadConsoleInputW(keyboard, records.as_mut_ptr(), 256, &mut count) } == 0 { input.ended = true; return input; }
                for record in &records[..count as usize] {
                    if u32::from(record.EventType) == WINDOW_BUFFER_SIZE_EVENT { input.resized = true; }
                    if u32::from(record.EventType) != KEY_EVENT { continue; }
                    let key = unsafe { record.Event.KeyEvent };
                    let unit = unsafe { key.uChar.UnicodeChar };
                    // Releases are dropped, except that letting go of Alt delivers a character typed by number.
                    if unit == 0 || (key.bKeyDown == 0 && key.wVirtualKeyCode != 0x12) { continue; }
                    let units: Vec<u16> = self.half.take().into_iter().chain([unit]).collect();
                    if (0xD800..0xDC00).contains(&unit) { self.half = Some(unit); continue; }
                    let text = String::from_utf16_lossy(&units);
                    for _ in 0..key.wRepeatCount.max(1) { input.bytes.extend(text.as_bytes()); }
                }
            }
        }
    }

    pub(super) fn set_raw(raw: bool) {
        let [keyboard, screen] = handles();
        let [old_keyboard, old_screen] = [SAVED[0].load(Ordering::SeqCst), SAVED[1].load(Ordering::SeqCst)];
        unsafe {
            // With virtual terminal input, arrows, pastes and replies arrive as the same bytes as on other systems.
            SetConsoleMode(keyboard, if raw { ENABLE_VIRTUAL_TERMINAL_INPUT | ENABLE_WINDOW_INPUT | ENABLE_EXTENDED_FLAGS } else { old_keyboard });
            SetConsoleMode(screen, if raw { ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN } else { old_screen });
        }
    }

    pub fn size() -> Option<(usize, usize)> {
        let mut info = unsafe { std::mem::zeroed::<CONSOLE_SCREEN_BUFFER_INFO>() };
        if unsafe { GetConsoleScreenBufferInfo(handles()[1], &mut info) } == 0 { return None; }
        let window = info.srWindow;
        Some(((window.Right - window.Left + 1).max(1) as usize, (window.Bottom - window.Top + 1).max(1) as usize))
    }

    pub(super) fn forget_typed() { unsafe { FlushConsoleInputBuffer(handles()[0]); } }

    /// Windows has no way to pause a program in the console.
    pub fn pause() {}

    pub(super) struct Quiet;
    pub(super) fn ignore_interrupts() -> Quiet { VISITING.store(true, Ordering::SeqCst); Quiet }
    impl Drop for Quiet { fn drop(&mut self) { VISITING.store(false, Ordering::SeqCst); } }

    pub fn shell(command: &str) -> Vec<String> { ["powershell.exe", "-NoLogo", "-NoProfile", "-Command", command].map(Into::into).into() }
    pub fn editor(path: &str) -> Vec<String> {
        let set = ["VISUAL", "EDITOR"].iter().find_map(|v| std::env::var(v).ok().filter(|v| !v.trim().is_empty())).unwrap_or_else(|| "notepad.exe".into());
        // The whole setting is one program when such a file exists, so a path with spaces works.
        let mut words: Vec<String> = if std::path::Path::new(&set).is_file() { vec![set] } else { set.split_whitespace().map(Into::into).collect() };
        words.push(path.into());
        words
    }
}

/// Plain commands draw colors too, which an older Windows console must be told first.
pub fn allow_colors() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::*;
        let (screen, mut mode) = (GetStdHandle(STD_OUTPUT_HANDLE), 0);
        if GetConsoleMode(screen, &mut mode) != 0 { SetConsoleMode(screen, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING); }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_is_encoded_for_the_far_clipboard() { assert_eq!(["", "a", "ab", "abc"].map(|t| super::base64(t.as_bytes())), ["", "YQ==", "YWI=", "YWJj"]); }
}
