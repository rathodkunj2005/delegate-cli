//! Colors code one row at a time. It looks only at the row itself, so it stays cheap enough to run while drawing.
use super::text::{ink, span, Color, Span, Style, FAINT, PLAIN};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Language { words: &'static [&'static str], comments: &'static [&'static str] }

pub const NONE: Language = Language { words: &[], comments: &[] };

const C_FAMILY: &str = "if else for while do switch case default break continue return throw try catch finally new class struct enum interface extends implements public private protected static final const void int long float double bool boolean char true false null this super import package export from function var let async await yield typeof instanceof in of as type readonly undefined namespace using template typename auto unsigned include define";
const SWIFT: &str = "func let var if else guard for in while repeat switch case default break continue return throw throws try catch do defer class struct enum protocol extension actor public private internal fileprivate open static final override mutating init deinit self Self super nil true false import where as is async await some any weak lazy typealias nonisolated inout indirect";
const PYTHON: &str = "def class if elif else for while in not and or is return yield import from as with try except finally raise pass break continue lambda None True False async await global nonlocal assert del self";
const RUBY: &str = "end do unless module require nil begin rescue";
const RUST_GO: &str = "fn func let mut pub impl trait struct enum match if else for while loop in return use mod crate self Self super where async await move ref const static type true false package import go chan defer range select interface map var switch case default break continue nil unsafe dyn as";
const SHELL: &str = "if then else elif fi for while do done case esac in function return export local set echo cd exit source FROM RUN COPY CMD ENV WORKDIR ENTRYPOINT";
const SQL: &str = "select from where insert into values update set delete create table alter drop join left right inner outer on group by order having limit as and or not null primary key references index distinct union";

/// Takes a file name or the word after a code fence.
pub fn language(name: &str) -> Language {
    let (words, comments): (&'static [&'static str], &'static [&'static str]) = match name.rsplit(['/', '\\', '.']).next().unwrap_or("").to_lowercase().as_str() {
        "swift" => (&[SWIFT], &["//"]),
        "py" | "python" | "pyi" => (&[PYTHON], &["#"]),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "javascript" | "typescript" | "java" | "kt" | "kotlin" | "c" | "h" | "cc" | "cpp" | "hpp" | "m" | "mm" | "cs" | "php" | "scala" | "dart" | "metal" => (&[C_FAMILY], &["//"]),
        "rs" | "rust" | "go" | "golang" | "zig" => (&[RUST_GO], &["//"]),
        "sh" | "bash" | "zsh" | "shell" | "console" | "dockerfile" | "makefile" | "mk" | "ps1" | "powershell" => (&[SHELL], &["#"]),
        "rb" | "ruby" | "ex" | "exs" => (&[PYTHON, RUBY], &["#"]),
        "sql" => (&[SQL], &["--"]),
        "json" | "jsonc" | "yaml" | "yml" | "toml" | "ini" | "env" | "conf" => (&["true false null yes no"], &["#", "//"]),
        "css" | "scss" | "less" => (&["important media import root"], &["//"]),
        _ => return NONE,
    };
    Language { words, comments }
}

impl Language {
    fn knows(&self, word: &str) -> bool {
        let known = |word: &str| self.words.iter().any(|list| list.split(' ').any(|w| w == word));
        known(word) || (self.words == [SQL] && known(&word.to_lowercase()))
    }

    pub fn spans(&self, text: &str) -> Vec<Span> {
        if self.comments.is_empty() || text.len() > 1_000 { return vec![span(text, PLAIN)]; }
        let trimmed = text.trim_start_matches(' ');
        if trimmed.starts_with("/*") || trimmed.starts_with("* ") || trimmed == "*/" || trimmed == "*" { return vec![span(text, FAINT)]; }
        let letters: Vec<char> = text.chars().collect();
        let mut spans: Vec<Span> = Vec::new();
        let mut add = |from: usize, to: usize, style: Style| {
            let piece: String = letters[from..to].iter().collect();
            match spans.last_mut() { Some(last) if last.style == style => last.text.push_str(&piece), _ => spans.push(span(piece, style)) }
        };
        let run = |from: usize, test: &dyn Fn(char) -> bool| letters[from..].iter().position(|c| !test(*c)).map_or(letters.len(), |n| from + n);
        let mut at = 0;
        while at < letters.len() {
            let c = letters[at];
            // An address such as https://example.com is not a comment.
            let opens = at == 0 || letters[at - 1].is_whitespace() || letters[at - 1] == ';';
            if opens && self.comments.iter().any(|m| m.chars().enumerate().all(|(n, m)| letters.get(at + n) == Some(&m))) { add(at, letters.len(), FAINT); break; }
            if matches!(c, '"' | '\'' | '`') {
                let mut end = at + 1;
                while end < letters.len() && letters[end] != c { end += if letters[end] == '\\' { 2 } else { 1 }; }
                // An apostrophe without a partner is prose or a lifetime, not a string.
                if end < letters.len() { add(at, end + 1, ink(Color::Green)); at = end + 1; } else { add(at, at + 1, PLAIN); at += 1; }
            } else if c.is_alphabetic() || c == '_' || c == '@' {
                let end = run(at + 1, &|c| c.is_alphanumeric() || c == '_');
                let word: String = letters[at..end].iter().collect();
                add(at, end, if self.knows(&word) { ink(Color::Magenta) } else if c.is_uppercase() && word.contains(char::is_lowercase) { ink(Color::Cyan) }
                    else if letters.get(end) == Some(&'(') { ink(Color::Accent) } else if c == '@' { ink(Color::Yellow) } else { PLAIN });
                at = end;
            } else if c.is_numeric() {
                let end = run(at + 1, &|c| c.is_alphanumeric() || c == '.' || c == '_');
                add(at, end, ink(Color::Yellow));
                at = end;
            } else { add(at, at + 1, PLAIN); at += 1; }
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_colored_without_changing_it() {
        for text in ["let x = \"a\\\"b\"; // it's", "fn main<'a>() {}", "see https://example.com", "", "ünï \"", "\"\\"] {
            assert_eq!(language("a.rs").spans(text).iter().map(|s| s.text.as_str()).collect::<String>(), text);
        }
        assert_eq!(language("x.rs").spans("fn a")[0].style, ink(Color::Magenta));
        assert_eq!(language("q.sql").spans("SELECT")[0].style, ink(Color::Magenta));
        assert_eq!(language("notes").spans("fn a").len(), 1);
    }
}
