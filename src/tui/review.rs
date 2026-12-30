//! A change, split once when it arrives. Rows are colored only when they come on screen, so a large diff opens at once.
use super::highlight::{language, Language, NONE};
use super::text::*;
use crate::protocol::Review;
use crate::util::plural;

#[derive(Clone, Debug, PartialEq)]
enum Row { Plain(String), Note(String), Place(String), File { path: String, added: usize, removed: usize }, Code { text: String, number: usize, tint: Option<Tint>, language: Language } }

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub token: String, pub warnings: Vec<String>, pub effects: Option<Vec<String>>,
    /// Rows where a file starts.
    pub files: Vec<usize>,
    rows: Vec<Row>, gutter: usize, is_diff: bool,
}

impl Document {
    pub fn new(review: &Review) -> Document {
        // Split first: cleaning each row separately keeps line numbers stable for any content.
        let raw = review.text.split('\n').map(flat);
        let rows = if review.is_diff { diff(raw) } else { raw.map(Row::Plain).collect() };
        let files = rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::File { .. })).map(|(n, _)| n).collect();
        let highest = rows.iter().map(|r| if let Row::Code { number, .. } = r { *number } else { 0 }).max().unwrap_or(0);
        Document { token: review.token.clone(), warnings: review.warnings.clone(), effects: review.accept_effects.clone(), files, rows, gutter: highest.to_string().len().max(3), is_diff: review.is_diff }
    }

    pub fn count(&self) -> usize { self.rows.len() }

    pub fn summary(&self) -> Line {
        if !self.is_diff { return blank(); }
        let (added, removed) = self.rows.iter().fold((0, 0), |t, r| if let Row::File { added, removed, .. } = r { (t.0 + added, t.1 + removed) } else { t });
        row(vec![span(plural(self.files.len(), "file") + " ", FAINT), span(format!("+{added} "), ink(Color::Green)), span(format!("-{removed}"), ink(Color::Red))])
    }

    pub fn line(&self, index: usize, width: usize) -> Line {
        let made = match &self.rows[index] {
            Row::Plain(text) => line(format!(" {text}"), PLAIN),
            Row::Note(text) => line(format!(" {text}"), FAINT),
            Row::Place(text) => row(vec![span(format!(" {} ⋯ ", " ".repeat(self.gutter)), FAINT), span(text, Style { dim: true, ..ink(Color::Cyan) })]),
            Row::File { path, added, removed } => {
                let mut spans = vec![span(" ", PLAIN), span(path, STRONG), span("  ", PLAIN)];
                if *added > 0 { spans.push(span(format!("+{added} "), ink(Color::Green))); }
                if *removed > 0 { spans.push(span(format!("-{removed}"), ink(Color::Red))); }
                return row(spans).truncated(width).tinted(Tint::Selected, width);
            }
            Row::Code { text, number, tint, language } => {
                let mark = match tint { Some(Tint::Added) => span("+ ", ink(Color::Green)), Some(_) => span("- ", ink(Color::Red)), None => span("  ", PLAIN) };
                let made = row([vec![span(format!(" {number:>width$} ", width = self.gutter), FAINT), mark], language.spans(text)].concat());
                match tint { Some(tint) => made.truncated(width).tinted(*tint, width), None => made }
            }
        };
        made.truncated(width)
    }
}

fn diff(raw: impl Iterator<Item = String>) -> Vec<Row> {
    let (mut rows, mut header, mut words): (Vec<Row>, Option<usize>, Language) = (vec![], None, NONE);
    let (mut old, mut new, mut old_left, mut new_left) = (0, 0, 0, 0);
    for text in raw {
        // Inside a hunk the counts decide, so a removed line that reads "-- x" is never taken for a header.
        if old_left > 0 || new_left > 0 {
            let first = text.chars().next();
            let rest = text.get(1..).unwrap_or("").to_string();
            match first {
                Some('\\') => { rows.push(Row::Note(rest.trim().into())); continue; }
                Some('+') if new_left > 0 => {
                    rows.push(Row::Code { text: rest, number: new, tint: Some(Tint::Added), language: words });
                    (new, new_left) = (new + 1, new_left - 1);
                    if let Some(Row::File { added, .. }) = header.map(|h| &mut rows[h]) { *added += 1; }
                    continue;
                }
                Some('-') if old_left > 0 => {
                    rows.push(Row::Code { text: rest, number: old, tint: Some(Tint::Removed), language: words });
                    (old, old_left) = (old + 1, old_left - 1);
                    if let Some(Row::File { removed, .. }) = header.map(|h| &mut rows[h]) { *removed += 1; }
                    continue;
                }
                Some(' ') | None => {
                    rows.push(Row::Code { text: rest, number: new, tint: None, language: words });
                    (old, new, old_left, new_left) = (old + 1, new + 1, usize::saturating_sub(old_left, 1), usize::saturating_sub(new_left, 1));
                    continue;
                }
                _ => (old_left, new_left) = (0, 0),
            }
        }
        if let Some(both) = text.strip_prefix("diff --git ") {
            let path = name(both);
            if !rows.is_empty() { rows.push(Row::Plain(String::new())); }
            (header, words) = (Some(rows.len()), language(&path));
            rows.push(Row::File { path, added: 0, removed: 0 });
        } else if let Some(hunk) = hunk(&text) {
            (old, old_left, new, new_left) = (hunk.0, hunk.1, hunk.2, hunk.3);
            if !hunk.4.is_empty() || (new > 1 && old > 1) { rows.push(Row::Place(hunk.4)); }
        } else if header.is_none() { rows.push(Row::Plain(text)); }
        else if !text.is_empty() && !["index ", "--- ", "+++ "].iter().any(|p| text.starts_with(p)) {
            rows.push(Row::Note(if text.starts_with("new file") { "new file".into() } else if text.starts_with("deleted file") { "deleted file".into() } else { text.trim_start_matches(['\\', ' ']).into() }));
        }
    }
    rows
}

/// "diff --git a/x b/x" names the file twice. The halves are equal unless it was renamed.
fn name(both: &str) -> String {
    let middle = both.len() / 2;
    if both.len() % 2 == 1 && both.is_char_boundary(middle) && let (Some(a), Some(b)) = (both[..middle].strip_prefix("a/"), both[middle..].strip_prefix(" b/")) && a == b { return a.into(); }
    both.rfind(" b/").map_or(both, |at| &both[at + 3..]).into()
}

fn hunk(text: &str) -> Option<(usize, usize, usize, usize, String)> {
    let (places, context) = text.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = places.split_once(" +")?;
    let pair = |p: &str| match p.split_once(',') { Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)), None => Some((p.parse().ok()?, 1)) };
    let ((old, old_count), (new, new_count)) = (pair(old)?, pair(new)?);
    Some((old, old_count, new, new_count, context.trim().into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_decide_what_a_row_is() {
        let text = "diff --git a/q.sql b/q.sql\nindex 1..2\n--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,2 @@\n--- old\n+++ new\n same\n\\ No newline at end of file\ndiff --git a/new b/new\nnew file mode 100644\n@@ -0,0 +1 @@\n+x";
        let document = Document::new(&Review { token: "t".into(), text: text.into(), is_diff: true, warnings: vec![], accept_effects: None });
        let shown: Vec<String> = (0..document.count()).map(|n| document.line(n, 40).text().trim_end().to_string()).collect();
        assert_eq!(shown, [" q.sql  +1 -1", "   1 - -- old", "   1 + ++ new", "   2   same", " No newline at end of file", "", " new  +1", " new file", "   1 + x"]);
        assert_eq!((document.summary().text().as_str(), document.files), ("2 files +2 -1", vec![0, 6]));
    }

    #[test]
    fn renamed_files_use_the_new_name() {
        assert_eq!(name("a/one b/two words"), "two words");
        assert_eq!(name("a/x b/y b/x b/y"), "x b/y");
    }
}
