//! Keys, the message editor, and the common Vim keys.
use super::text::{cell, tidy};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Text(String), Paste(String), Enter, Newline, Tab, ShiftTab, Escape, Backspace, Delete, Up, Down, Left, Right, WordLeft, WordRight,
    Home, End, PageUp, PageDown, DeleteWord, Control(char),
    /// The terminal's answer to a question, without its envelope.
    Reply(String),
}

/// Turns raw terminal bytes into keys. Incomplete sequences wait for the next read.
#[derive(Default)]
pub struct KeyDecoder { buffer: Vec<u8> }

const PASTE_START: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

fn lossy(bytes: &[u8]) -> String { String::from_utf8_lossy(bytes).into_owned() }

impl KeyDecoder {
    pub fn is_waiting(&self) -> bool { !self.buffer.is_empty() }
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Key> { self.buffer.extend(bytes); self.drain(false) }
    /// Call after a short pause: a lone escape byte is then the Escape key.
    pub fn flush(&mut self) -> Vec<Key> { self.drain(true) }

    fn drain(&mut self, last: bool) -> Vec<Key> {
        let (mut keys, mut at) = (Vec::new(), 0);
        while at < self.buffer.len() {
            let Some((key, length)) = Self::next(&self.buffer[at..], last) else { break };
            at += length;
            match (key, keys.last_mut()) {
                (Some(Key::Text(new)), Some(Key::Text(old))) => old.push_str(&new),
                (Some(key), _) => keys.push(key),
                (None, _) => {}
            }
        }
        self.buffer.drain(..at);
        keys
    }

    fn next(bytes: &[u8], last: bool) -> Option<(Option<Key>, usize)> {
        let first = bytes[0];
        let key = match first {
            0x1B => return Self::escape(bytes, last),
            0x0D => Some(Key::Enter), 0x0A => Some(Key::Newline), 0x09 => Some(Key::Tab), 0x7F | 0x08 => Some(Key::Backspace), 0x17 => Some(Key::DeleteWord),
            0x01..=0x1A => Some(Key::Control((first + 0x60) as char)),
            0x00..=0x1F => None,
            _ => {
                let length = match first { 0xF0.. => 4, 0xE0.. => 3, 0xC0.. => 2, _ => 1 };
                if bytes.len() < length { return last.then_some((None, bytes.len())); }
                return Some(match std::str::from_utf8(&bytes[..length]) { Ok(text) => (Some(Key::Text(text.into())), length), Err(_) => (None, 1) });
            }
        };
        Some((key, 1))
    }

    fn escape(bytes: &[u8], last: bool) -> Option<(Option<Key>, usize)> {
        if bytes.starts_with(PASTE_START) {
            let end = bytes.windows(PASTE_END.len()).position(|w| w == PASTE_END)?;
            return Some((Some(Key::Paste(lossy(&bytes[PASTE_START.len()..end]).replace("\r\n", "\n").replace('\r', "\n"))), end + PASTE_END.len()));
        }
        if bytes.len() < 2 { return last.then_some((Some(Key::Escape), 1)); }
        match bytes[1] {
            0x0D | 0x0A => return Some((Some(Key::Newline), 2)),
            0x7F => return Some((Some(Key::DeleteWord), 2)),
            b'b' => return Some((Some(Key::WordLeft), 2)),
            b'f' => return Some((Some(Key::WordRight), 2)),
            b']' => return match bytes.iter().skip(2).position(|b| *b == 0x07 || *b == 0x1B).map(|e| e + 2) {
                Some(end) if bytes[end] == 0x07 || end + 1 < bytes.len() => Some((Some(Key::Reply(lossy(&bytes[2..end]))), if bytes[end] == 0x07 { end + 1 } else { end + 2 })),
                _ => last.then_some((None, bytes.len())),
            },
            b'[' | b'O' => {}
            _ => return Some((Some(Key::Escape), 1)),
        }
        let Some(end) = bytes.iter().skip(2).position(|b| (0x40..=0x7E).contains(b)).map(|e| e + 2) else {
            return last.then(|| (if bytes.len() == 2 { Some(Key::Escape) } else { None }, bytes.len()));
        };
        let parameters = lossy(&bytes[2..end]);
        let word = parameters.ends_with(";3") || parameters.ends_with(";5");
        let key = match (bytes[end], parameters.as_str()) {
            (b'A', _) => Key::Up, (b'B', _) => Key::Down,
            (b'C', _) => if word { Key::WordRight } else { Key::Right }, (b'D', _) => if word { Key::WordLeft } else { Key::Left },
            (b'H', _) | (b'~', "1" | "7") => Key::Home, (b'F', _) | (b'~', "4" | "8") => Key::End, (b'Z', _) => Key::ShiftTab,
            (b'u', "13;2") | (b'~', "27;2;13") => Key::Newline,
            (b'~', "3") => Key::Delete, (b'~', "5") => Key::PageUp, (b'~', "6") => Key::PageDown,
            _ => return Some((None, end + 1)),
        };
        Some((Some(key), end + 1))
    }
}

/// Insert mode behaves like the ordinary editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vim { pub normal: bool, pending: Option<char>, register: String, undo: Vec<String> }

/// A small multi-line text field. Works on whole characters as a person sees them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Editor { pieces: Vec<String>, cursor: usize }

fn split(text: &str) -> Vec<String> { text.graphemes(true).map(Into::into).collect() }
fn is_word(piece: &str) -> bool { piece.chars().next().is_some_and(char::is_alphanumeric) }
fn is_space(piece: &str) -> bool { piece.chars().next().is_some_and(char::is_whitespace) }

pub struct Layout { pub rows: Vec<String>, pub row: usize, pub column: usize }

impl Editor {
    pub fn new(text: &str) -> Editor { let pieces = split(text); Editor { cursor: pieces.len(), pieces } }
    pub fn text(&self) -> String { self.pieces.concat() }
    pub fn is_empty(&self) -> bool { self.pieces.is_empty() }
    pub fn first(&self) -> Option<&str> { self.pieces.first().map(String::as_str) }
    pub fn set(&mut self, text: &str) { *self = Editor::new(text); }

    pub fn insert(&mut self, text: &str) {
        // Joined again as a whole, so an accent or a joiner that arrives late still belongs to the letter before it.
        let before = self.pieces[..self.cursor].concat() + &tidy(text);
        let after = self.pieces[self.cursor..].concat();
        self.cursor = split(&before).len();
        self.pieces = split(&(before + &after));
        self.cursor = self.cursor.min(self.pieces.len());
    }

    /// The unbroken text between the last space and the cursor.
    pub fn word(&self) -> String { self.pieces[self.word_begin()..self.cursor].concat() }
    fn word_begin(&self) -> usize { self.pieces[..self.cursor].iter().rposition(|p| is_space(p)).map_or(0, |i| i + 1) }
    pub fn replace_word(&mut self, text: &str) { let start = self.word_begin(); self.cut(start, self.cursor); self.insert(text); }
    fn cut(&mut self, from: usize, to: usize) -> String { let gone = self.pieces.drain(from..to).collect(); self.cursor = from; gone }

    /// Returns false when the key did nothing here, so the screen can use it.
    pub fn handle(&mut self, key: &Key) -> bool {
        let count = self.pieces.len();
        match key {
            Key::Text(text) | Key::Paste(text) => self.insert(text),
            Key::Newline => self.insert("\n"),
            Key::Backspace if self.cursor > 0 => { self.cut(self.cursor - 1, self.cursor); }
            Key::Delete if self.cursor < count => { self.cut(self.cursor, self.cursor + 1); }
            Key::Left if self.cursor > 0 => self.cursor -= 1,
            Key::Right if self.cursor < count => self.cursor += 1,
            Key::WordLeft => self.cursor = self.word_start(),
            Key::WordRight => {
                while self.cursor < count && !is_word(&self.pieces[self.cursor]) { self.cursor += 1; }
                while self.cursor < count && is_word(&self.pieces[self.cursor]) { self.cursor += 1; }
            }
            Key::Home | Key::Control('a') => self.cursor = self.line_start(),
            Key::End | Key::Control('e') => self.cursor = self.line_end(),
            Key::DeleteWord => { self.cut(self.word_start(), self.cursor); }
            Key::Control('u') => { self.cut(self.line_start(), self.cursor); }
            Key::Control('k') => { self.cut(self.cursor, self.line_end()); }
            Key::Up => {
                let start = self.line_start();
                if start == 0 { return false; }
                let column = self.cursor - start;
                self.cursor = start - 1;
                self.cursor = (self.line_start() + column).min(start - 1);
            }
            Key::Down => {
                let end = self.line_end();
                if end >= count { return false; }
                let column = self.cursor - self.line_start();
                self.cursor = end + 1;
                self.cursor = (self.cursor + column).min(self.line_end());
            }
            _ => return false,
        }
        true
    }

    /// Normal mode.
    pub fn command(&mut self, key: char, vim: &mut Vim) {
        let (start, end, count) = (self.line_start(), self.line_end(), self.pieces.len());
        let last = start.max(end.saturating_sub(1));
        if let Some(operation) = vim.pending.take() {
            if operation == 'g' { if key == 'g' { self.cursor = 0; } return; }
            let (from, to) = match key {
                k if k == operation => (start, if operation == 'd' { count.min(end + 1) } else { end }),
                'w' => (self.cursor, if operation == 'c' { self.word_end() } else { self.next_word() }),
                'e' => (self.cursor, self.word_end()), 'b' => (self.word_start(), self.cursor), '$' => (self.cursor, end), '0' => (start, self.cursor),
                _ => return,
            };
            if operation == 'y' { vim.register = self.pieces[from..to].concat(); return; }
            self.save(vim);
            if from < to { vim.register = self.cut(from, to); }
            vim.normal = operation != 'c';
            return;
        }
        if "iaIAoOxDCpP".contains(key) { self.save(vim); }
        if "iaIAoOC".contains(key) { vim.normal = false; }
        match key {
            'h' => self.cursor = start.max(self.cursor.saturating_sub(1)),
            'l' => self.cursor = last.min(self.cursor + 1),
            'j' => { self.handle(&Key::Down); }
            'k' => { self.handle(&Key::Up); }
            'w' => self.cursor = self.next_word(),
            'e' => self.cursor = self.cursor.max(self.word_end().saturating_sub(1)),
            'b' => self.cursor = self.word_start(),
            '0' | '^' | 'I' => self.cursor = start,
            '$' => self.cursor = last,
            'G' => self.cursor = count,
            'g' | 'd' | 'c' | 'y' => vim.pending = Some(key),
            'a' => self.cursor = end.min(self.cursor + 1),
            'A' => self.cursor = end,
            'o' => { self.cursor = end; self.insert("\n"); }
            'O' => { self.cursor = start; self.insert("\n"); self.cursor -= 1; }
            'x' if self.cursor < end => vim.register = self.cut(self.cursor, self.cursor + 1),
            'D' | 'C' if self.cursor < end => vim.register = self.cut(self.cursor, end),
            'p' => { self.cursor = count.min(self.cursor + 1); self.insert(&vim.register.clone()); }
            'P' => self.insert(&vim.register.clone()),
            'u' => if let Some(earlier) = vim.undo.pop() { let at = self.cursor; self.set(&earlier); self.cursor = at.min(self.pieces.len()); },
            _ => {}
        }
    }
    fn save(&self, vim: &mut Vim) { let text = self.text(); if vim.undo.last() != Some(&text) { vim.undo.push(text); if vim.undo.len() > 50 { vim.undo.remove(0); } } }

    fn next_word(&self) -> usize {
        let mut at = self.cursor;
        while at < self.pieces.len() && !is_space(&self.pieces[at]) { at += 1; }
        while at < self.pieces.len() && is_space(&self.pieces[at]) { at += 1; }
        at
    }
    fn word_end(&self) -> usize {
        let mut at = (self.cursor + 1).min(self.pieces.len());
        while at < self.pieces.len() && is_space(&self.pieces[at]) { at += 1; }
        while at < self.pieces.len() && !is_space(&self.pieces[at]) { at += 1; }
        at
    }
    fn line_start(&self) -> usize { self.pieces[..self.cursor].iter().rposition(|p| p == "\n").map_or(0, |i| i + 1) }
    fn line_end(&self) -> usize { self.pieces[self.cursor..].iter().position(|p| p == "\n").map_or(self.pieces.len(), |i| i + self.cursor) }
    fn word_start(&self) -> usize {
        let mut at = self.cursor;
        while at > 0 && !is_word(&self.pieces[at - 1]) { at -= 1; }
        while at > 0 && is_word(&self.pieces[at - 1]) { at -= 1; }
        at
    }

    /// Rows wrapped to `width`, and where the cursor lands in them.
    pub fn layout(&self, width: usize) -> Layout {
        let width = width.max(4);
        let (mut rows, mut used, mut at) = (vec![String::new()], 0, (0, 0));
        for (index, piece) in self.pieces.iter().enumerate() {
            let is_break = piece == "\n";
            let size = if is_break { 0 } else { cell(piece) };
            if used + size > width { rows.push(String::new()); used = 0; }
            if index == self.cursor { at = (rows.len() - 1, used); }
            if is_break { rows.push(String::new()); used = 0; } else { if let Some(row) = rows.last_mut() { row.push_str(piece); } used += size; }
        }
        if self.cursor == self.pieces.len() {
            if used >= width { rows.push(String::new()); used = 0; }
            at = (rows.len() - 1, used);
        }
        Layout { rows, row: at.0, column: at.1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_become_keys() {
        let mut keys = KeyDecoder::default();
        assert_eq!(keys.feed("hé".as_bytes()), [Key::Text("hé".into())]);
        assert_eq!(keys.feed(b"\x1b[A\x1b[1;5C\x1b[Z\r\x06"), [Key::Up, Key::WordRight, Key::ShiftTab, Key::Enter, Key::Control('f')]);
        assert!(keys.feed(b"\x1b[200~a\rb").is_empty(), "a paste waits for its end, so it never presses enter");
        assert_eq!(keys.feed(b"\x1b[201~"), [Key::Paste("a\nb".into())]);
        assert_eq!(keys.feed(b"\x1b]11;rgb:1a1a/1b1b/2c2c\x07x"), [Key::Reply("11;rgb:1a1a/1b1b/2c2c".into()), Key::Text("x".into())]);
        assert!(keys.feed(b"\x1b").is_empty() && keys.is_waiting());
        assert_eq!(keys.flush(), [Key::Escape]);
    }

    #[test]
    fn editing_works_on_whole_characters() {
        let mut e = Editor::new("👩‍👩‍👧 one\ntwo");
        for key in [Key::Up, Key::Home, Key::Delete] { e.handle(&key); }
        assert_eq!(e.text(), " one\ntwo");
        e.set("fix @sr");
        assert_eq!(e.word(), "@sr");
        e.replace_word("@src/a.rs ");
        assert_eq!(e.text(), "fix @src/a.rs ");
        let layout = Editor::new("abcdef").layout(4);
        assert_eq!((layout.rows.len(), layout.row, layout.column), (2, 1, 2));
    }

    #[test]
    fn vim_changes_can_be_undone() {
        let (mut e, mut vim) = (Editor::new("one two"), Vim { normal: true, ..Vim::default() });
        for key in "0dw".chars() { e.command(key, &mut vim); }
        assert_eq!(e.text(), "two");
        e.command('u', &mut vim);
        assert_eq!(e.text(), "one two");
        for key in "0cw".chars() { e.command(key, &mut vim); }
        assert!(e.text() == " two" && !vim.normal);
    }
}
