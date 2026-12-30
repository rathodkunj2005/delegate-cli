//! Styled text, measured in terminal cells.
use super::theme::Paint;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color { Red = 31, Green = 32, Yellow = 33, Accent = 34, Magenta = 35, Cyan = 36 }

/// A background with a meaning. Terminals with few colors leave it out, so it never carries information alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tint { Selected, Added, Removed }

/// A color a program in the built-in terminal chose itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade { Indexed(u8), Full(u8, u8, u8) }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Raw { pub front: Option<Shade>, pub back: Option<Shade>, pub inverse: bool }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style { pub raw: Option<Raw>, pub color: Option<Color>, pub bold: bool, pub dim: bool, pub italic: bool, pub underline: bool, pub tint: Option<Tint> }

pub const PLAIN: Style = Style { raw: None, color: None, bold: false, dim: false, italic: false, underline: false, tint: None };
pub const FAINT: Style = Style { dim: true, ..PLAIN };
pub const STRONG: Style = Style { bold: true, ..PLAIN };
pub const ACCENT: Style = ink(Color::Accent);
pub const HEAD: Style = Style { bold: true, ..ACCENT };

pub const fn ink(color: Color) -> Style { Style { color: Some(color), ..PLAIN } }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span { pub text: String, pub style: Style, pub link: Option<String> }

pub fn span(text: impl Into<String>, style: Style) -> Span { Span { text: text.into(), style, link: None } }

/// One row of the screen, or one paragraph before wrapping.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line { pub spans: Vec<Span> }

pub fn line(text: impl Into<String>, style: Style) -> Line { Line { spans: vec![span(text, style)] } }
pub fn row(spans: Vec<Span>) -> Line { Line { spans } }
pub fn blank() -> Line { Line::default() }

impl Line {
    pub fn text(&self) -> String { self.spans.iter().map(|s| s.text.as_str()).collect() }
    pub fn width(&self) -> usize { self.spans.iter().map(|s| width(&s.text)).sum() }
    pub fn plus(mut self, other: Line) -> Line { self.spans.extend(other.spans); self }
    pub fn after(mut self, first: Span) -> Line { self.spans.insert(0, first); self }
    pub fn paint(&self, paint: &Paint) -> String { self.spans.iter().map(|s| paint.text(s)).collect() }

    /// Gives the whole row a background, out to `to`.
    pub fn tinted(mut self, tint: Tint, to: usize) -> Line {
        let space = to.saturating_sub(self.width());
        if space > 0 { self.spans.push(span(" ".repeat(space), PLAIN)); }
        for s in &mut self.spans { s.style.tint = Some(tint); }
        self
    }

    /// Exactly `to` cells, so something else can stand to the right.
    pub fn fitted(self, to: usize) -> Line {
        let made = self.truncated(to);
        let space = to.saturating_sub(made.width());
        if space > 0 { made.plus(line(" ".repeat(space), PLAIN)) } else { made }
    }

    pub fn truncated(self, limit: usize) -> Line {
        if self.width() <= limit { return self; }
        if limit == 0 { return blank(); }
        let (mut left, mut spans) = (limit - 1, Vec::new());
        for s in self.spans {
            let mut kept = String::new();
            for piece in s.text.graphemes(true) {
                let cells = cell(piece);
                if cells > left { kept.push('…'); spans.push(Span { text: kept, ..s }); return row(spans); }
                kept.push_str(piece);
                left -= cells;
            }
            spans.push(Span { text: kept, ..s });
        }
        row(spans)
    }

    /// Puts `trailing` against the right edge, giving up space from the left text first.
    pub fn justified(leading: Line, trailing: Line, width: usize) -> Line {
        let right = trailing.truncated(width.saturating_sub(8));
        let left = leading.truncated(width.saturating_sub(right.width() + 1));
        let gap = width.saturating_sub(left.width() + right.width()).max(1);
        left.plus(line(" ".repeat(gap), PLAIN)).plus(right)
    }

    /// Word wraps to `limit` cells. Continuation rows start with `indent`.
    pub fn wrapped(self, limit: usize, indent: &str) -> Vec<Line> {
        let limit = limit.max(8);
        if self.width() <= limit { return vec![self]; }
        let cells: Vec<(&str, usize, usize)> = self.spans.iter().enumerate().flat_map(|(n, s)| s.text.graphemes(true).map(move |g| (g, n, cell(g)))).collect();
        let (mut rows, mut start) = (Vec::new(), 0);
        while start < cells.len() {
            let room = if rows.is_empty() { limit } else { limit.saturating_sub(width(indent)).max(1) };
            let (mut used, mut end, mut stop) = (0, start, None);
            while end < cells.len() && used + cells[end].2 <= room {
                used += cells[end].2;
                end += 1;
                if cells[end - 1].0 == " " { stop = Some(end); }
            }
            if end < cells.len() && cells[end].0 != " " && let Some(stop) = stop { end = stop; }
            end = end.max(start + 1);
            let mut spans: Vec<Span> = if rows.is_empty() || indent.is_empty() { vec![] } else { vec![span(indent, PLAIN)] };
            let mut last = None;
            for (piece, n, _) in &cells[start..end] {
                if last != Some(*n) { spans.push(Span { text: String::new(), ..self.spans[*n].clone() }); last = Some(*n); }
                if let Some(s) = spans.last_mut() { s.text.push_str(piece); }
            }
            rows.push(row(spans));
            start = end;
            while start < cells.len() && cells[start].0 == " " { start += 1; }
        }
        rows
    }
}

pub fn cell(piece: &str) -> usize { if piece.len() == 1 { usize::from(!piece.as_bytes()[0].is_ascii_control()) } else { UnicodeWidthStr::width(piece).min(2) } }

pub fn width(text: &str) -> usize {
    if text.bytes().all(|b| (0x20..0x7F).contains(&b)) { text.len() } else { text.graphemes(true).map(cell).sum() }
}

/// Fills up to `to` cells.
pub fn pad(text: &str, to: usize) -> String { format!("{text}{}", " ".repeat(to.saturating_sub(width(text)))) }

/// Agent output and task titles are untrusted. Nothing in them may move the cursor, recolor the screen or reorder text.
pub fn tidy(text: &str) -> String { crate::util::clean(text).replace('\t', "    ") }
/// The same on one row, with the spaces between words kept.
pub fn flat(text: &str) -> String { tidy(text).replace('\n', " ") }
pub fn title(text: &str) -> String { flat(text).trim().to_string() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_and_joined_characters_are_measured_in_cells() {
        assert_eq!((width("abc"), width("日本"), width("👩‍👩‍👧"), width("e\u{301}")), (3, 4, 2, 1));
        assert_eq!(line("日本語", PLAIN).truncated(4).text(), "日…");
        assert_eq!(Line::justified(line("a long title", PLAIN), line("now", FAINT), 12).text(), "a long … now");
    }

    #[test]
    fn wrapping_keeps_words_and_styles() {
        let rows = row(vec![span("one two ", PLAIN), span("three four", STRONG)]).wrapped(10, "  ");
        assert_eq!(rows.iter().map(Line::text).collect::<Vec<_>>(), ["one two ", "  three ", "  four"]);
        assert!(rows[1].spans[1].style.bold);
        assert_eq!(line("abcdefghijklmnop", PLAIN).wrapped(8, "").len(), 2);
    }
}
