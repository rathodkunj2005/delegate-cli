//! Enough Markdown for agent prose. Unrecognized syntax is shown as written.
use super::highlight::{language, Language};
use super::text::*;

/// `width` is the room tables and code have. Other rows are wrapped by the caller.
pub fn lines(text: &str, base: Style, width: usize) -> Vec<Line> {
    let text = tidy(text);
    let raw: Vec<&str> = text.split('\n').collect();
    let (mut result, mut fence, mut at): (Vec<Line>, Option<Language>, usize) = (vec![], None, 0);
    while at < raw.len() {
        let (current, trimmed) = (raw[at], raw[at].trim());
        at += 1;
        if trimmed.starts_with("```") {
            if fence.take().is_some() { continue; }
            let name = trimmed.trim_start_matches('`').trim();
            fence = Some(language(name));
            if !name.is_empty() && name.len() < 20 { result.push(line(format!("▎ {name}"), FAINT)); }
        } else if let Some(language) = &fence {
            result.extend(row(language.spans(current)).wrapped(width.saturating_sub(2), "").into_iter().map(|l| l.after(span("▎ ", FAINT))));
        } else if trimmed.starts_with('|') && raw.get(at).is_some_and(|r| is_divider(r)) {
            let end = (at + 1..raw.len()).find(|n| !raw[*n].trim().starts_with('|')).unwrap_or(raw.len());
            let rows: Vec<&str> = std::iter::once(current).chain(raw[at + 1..end].iter().copied()).collect();
            result.extend(table(&rows, base, width));
            at = end;
        } else { result.push(plain(current, trimmed, base, width)); }
    }
    result
}

fn plain(text: &str, trimmed: &str, base: Style, width: usize) -> Line {
    let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&hashes) && let Some(title) = trimmed[hashes..].strip_prefix(' ') {
        return row(inline(title, Style { color: base.color.or((hashes < 3).then_some(Color::Accent)), ..STRONG }));
    }
    let lead = &text[..text.len() - text.trim_start_matches(' ').len()];
    if trimmed.len() >= 3 && (trimmed.bytes().all(|b| b == b'-') || trimmed.bytes().all(|b| b == b'_')) { return line("─".repeat(width.clamp(3, 48)), FAINT); }
    let mark = Style { color: base.color.or(Some(Color::Accent)), ..PLAIN };
    let marked = |sign: String, style: Style, rest: &str, base: Style| row(inline(rest, base)).after(span(format!("{lead}{sign}"), style));
    for (written, sign, style) in [("- [ ] ", "☐ ", FAINT), ("- [x] ", "☑ ", PLAIN), ("- [X] ", "☑ ", PLAIN), ("- ", "• ", mark), ("* ", "• ", mark), ("+ ", "• ", mark)] {
        if let Some(rest) = trimmed.strip_prefix(written) { return marked(sign.into(), style, rest, base); }
    }
    if let Some(rest) = trimmed.strip_prefix("> ") { return marked("▎ ".into(), ACCENT, rest, Style { italic: true, ..base }); }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..4).contains(&digits) && let Some(rest) = trimmed[digits..].strip_prefix(". ") { return marked(format!("{}. ", &trimmed[..digits]), mark, rest, base); }
    row(inline(text, base))
}

/// Wrapped list items line up with their text, not with the bullet.
pub fn hanging(line: &Line) -> String {
    let Some(first) = line.spans.first().map(|s| s.text.as_str()).filter(|t| t.ends_with(' ')) else { return String::new() };
    let mark = first.trim();
    let numbered = mark.strip_suffix('.').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if numbered || ["•", "☐", "☑", "▎"].contains(&mark) { " ".repeat(width(first).min(12)) } else { String::new() }
}

fn is_divider(text: &str) -> bool { let text = text.trim(); text.starts_with('|') && text.contains('-') && text.chars().all(|c| "|-: ".contains(c)) }

fn cells(text: &str) -> Vec<String> {
    let (mut parts, mut current, mut escaped) = (vec![], String::new(), false);
    for c in text.trim().chars().skip(1) {
        if escaped { if c != '|' { current.push('\\'); } current.push(c); escaped = false; }
        else if c == '\\' { escaped = true; }
        else if c == '|' { parts.push(current.trim().to_string()); current.clear(); }
        else { current.push(c); }
    }
    if !current.trim().is_empty() { parts.push(current.trim().to_string()); }
    parts
}

/// Columns share the room. A column that needs less than its share leaves the rest to the others, and long cells wrap.
fn table(rows: &[&str], base: Style, width: usize) -> Vec<Line> {
    let content: Vec<Vec<Line>> = rows.iter().enumerate().map(|(n, r)| cells(r).iter().map(|c| row(inline(c, if n == 0 { Style { bold: true, ..base } } else { base }))).collect()).collect();
    let columns = content.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 { return vec![]; }
    let wanted: Vec<usize> = (0..columns).map(|c| content.iter().filter_map(|r| r.get(c)).map(Line::width).max().unwrap_or(1).max(1)).collect();
    let mut room = width.saturating_sub(3 * (columns - 1));
    if room < columns * 8 && wanted.iter().sum::<usize>() > room {
        // Too narrow for columns: each row becomes a short list.
        return content[1..].iter().flat_map(|r| r.iter().enumerate().map(|(n, cell)| content[0].get(n).map(|h| h.clone().plus(line(": ", FAINT))).unwrap_or_default().plus(cell.clone())).chain([blank()]).collect::<Vec<_>>()).collect();
    }
    let (mut widths, mut open) = (vec![0; columns], (0..columns).collect::<Vec<_>>());
    while !open.is_empty() {
        let share = room / open.len();
        let small: Vec<usize> = open.iter().copied().filter(|c| wanted[*c] <= share).collect();
        if small.is_empty() { for c in open { widths[c] = share; } break; }
        for c in &small { widths[*c] = wanted[*c]; room -= wanted[*c]; }
        open.retain(|c| !small.contains(c));
    }
    let mut result = vec![];
    for (index, r) in content.iter().enumerate() {
        let wrapped: Vec<Vec<Line>> = (0..columns).map(|c| r.get(c).map(|cell| cell.clone().wrapped(widths[c], "").into_iter().map(|l| l.truncated(widths[c])).collect()).unwrap_or_default()).collect();
        for height in 0..wrapped.iter().map(Vec::len).max().unwrap_or(1).max(1) {
            let mut made = blank();
            for (c, cell) in wrapped.iter().enumerate() {
                let cell = cell.get(height).cloned().unwrap_or_default();
                let space = if c + 1 == columns { 0 } else { widths[c].saturating_sub(cell.width()) };
                if c > 0 { made = made.plus(line(" │ ", FAINT)); }
                made = made.plus(cell).plus(line(" ".repeat(space), PLAIN));
            }
            result.push(made);
        }
        if index == 0 { result.push(line(widths.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("─┼─"), FAINT)); }
    }
    result
}

pub fn inline(text: &str, base: Style) -> Vec<Span> {
    let (mut spans, mut plain, mut rest): (Vec<Span>, String, &str) = (vec![], String::new(), text);
    while let Some(next) = rest.chars().next() {
        if let Some((length, made)) = marked(rest, plain.chars().last(), base) {
            if !plain.is_empty() { spans.push(span(std::mem::take(&mut plain), base)); }
            spans.push(made);
            rest = &rest[length..];
        } else { plain.push(next); rest = &rest[next.len_utf8()..]; }
    }
    if !plain.is_empty() || spans.is_empty() { spans.push(span(plain, base)); }
    spans
}

/// The styled piece at the start of `text`, and how many bytes it takes there.
fn marked(text: &str, previous: Option<char>, base: Style) -> Option<(usize, Span)> {
    let between = |mark: &str| { let body = text.strip_prefix(mark)?; body.find(mark).filter(|e| *e > 0).map(|e| &body[..e]) };
    match text.as_bytes()[0] {
        b'*' => {
            if let Some(body) = between("**") { return Some((body.len() + 4, span(body, Style { bold: true, dim: false, ..base }))); }
            let body = between("*").filter(|b| !b.starts_with(' ') && !b.ends_with(' '))?;
            Some((body.len() + 2, span(body, Style { italic: true, ..base })))
        }
        b'`' => between("`").map(|body| (body.len() + 2, span(body, ink(Color::Cyan)))),
        b'[' => {
            let close = text.find("](")?;
            let end = close + 2 + text[close + 2..].find(')')?;
            let (label, target) = (&text[1..close], &text[close + 2..end]);
            if label.is_empty() || label.contains('[') || target.is_empty() || target.contains(' ') { return None; }
            // Show where a web link goes, so its label cannot hide the address.
            let is_web = target.starts_with("http://") || target.starts_with("https://");
            let shown = if !is_web || label == target { label.to_string() } else { format!("{label} ({})", host(target)) };
            Some((end + 1, Span { text: shown, style: Style { underline: is_web, ..ACCENT }, link: is_web.then(|| target.to_string()) }))
        }
        b'h' if !previous.is_some_and(char::is_alphabetic) && (text.starts_with("https://") || text.starts_with("http://")) => {
            let end = text.find(|c: char| c.is_whitespace() || "<>\"`".contains(c)).unwrap_or(text.len());
            let address = text[..end].trim_end_matches(|c| ".,;:!?)]'*".contains(c));
            Some((address.len(), Span { text: address.into(), style: Style { underline: true, ..ACCENT }, link: Some(address.into()) }))
        }
        _ => None,
    }
}

/// Without a name before an @, which only pretends to be the address.
fn host(address: &str) -> &str {
    let place = address.split_once("://").map_or(address, |p| p.1);
    let place = place.split(['/', '?', '#', '\\']).next().unwrap_or(place);
    place.rsplit('@').next().unwrap_or(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, width: usize) -> Vec<String> { lines(text, PLAIN, width).iter().map(Line::text).collect() }

    #[test]
    fn markdown_becomes_plain_rows() {
        assert_eq!(shown("## Done\n- a **b** `c`\n1. x\n- [x] y\n* z", 40), ["Done", "• a b c", "1. x", "☑ y", "• z"]);
        assert_eq!(shown("```rs\nfn a() {}\n```\n2 * 3 * 4", 40), ["▎ rs", "▎ fn a() {}", "2 * 3 * 4"]);
        assert_eq!(shown("|a|b|\n|-|-|\n|1|long|", 40), ["a │ b   ".trim_end(), "──┼─────", "1 │ long"]);
    }

    #[test]
    fn a_link_shows_where_it_goes() {
        assert_eq!(shown("[bank](https://bank.com@evil.example/x)", 80), ["bank (evil.example)"]);
        assert_eq!(shown("see https://a.example/x.", 80), ["see https://a.example/x."]);
        assert_eq!(hanging(&lines("  12. abc", PLAIN, 80)[0]).len(), 6);
    }
}
