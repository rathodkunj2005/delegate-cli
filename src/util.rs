use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub type Result<T> = std::result::Result<T, String>;

/// Seconds between 1970 and 2001, the reference date the Mac app writes on the wire.
const REFERENCE: f64 = 978_307_200.0;

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) - REFERENCE
}

pub fn iso8601(date: f64) -> String {
    let total = (date + REFERENCE).floor() as i64;
    let (days, seconds) = (total.div_euclid(86_400), total.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", seconds / 3_600, seconds / 60 % 60, seconds % 60)
}

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// A digest of separate fields, so moving text from one field to the next changes it.
pub fn digest(fields: &[String]) -> String {
    sha256(&serde_json::to_vec(fields).unwrap_or_default())
}

pub fn first_line(text: &str, limit: usize) -> String {
    let line = text.lines().find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() > limit { line.chars().take(limit).collect::<String>() + "…" } else { line.to_string() }
}

pub fn clip(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count > limit { format!("{}\n… ({} more characters)", text.chars().take(limit).collect::<String>(), count - limit) } else { text.to_string() }
}

/// Text from an agent or a file must not move the cursor, change the terminal or reorder what is read.
pub fn clean(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\u{1b}' => match rest.next() {
                Some('[') => while rest.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']' | 'P' | '_' | '^' | 'X') => while let Some(c) = rest.next() { if c == '\u{7}' { break; } if c == '\u{1b}' { rest.next(); break; } },
                _ => {}
            },
            '\n' | '\t' => result.push(c),
            _ if c.is_control() || matches!(c as u32, 0x202A..=0x202E | 0x2066..=0x2069) => {}
            _ => result.push(c),
        }
    }
    result
}

pub fn one_line(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn plural(count: usize, one: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") }
}

pub fn list(paths: &[String], limit: usize) -> String {
    let shown = paths.iter().take(limit).cloned().collect::<Vec<_>>().join(", ");
    if paths.len() > limit { format!("{shown} and {} more", paths.len() - limit) } else { shown }
}

/// Replaces a file in one step, so a reader sees the old or the new version and never half of one.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let temporary = path.with_file_name(format!(".{}.{}", path.file_name().unwrap_or_default().to_string_lossy(), uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(data)?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temporary); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_match_the_swift_reference_date() {
        assert_eq!(iso8601(0.0), "2001-01-01T00:00:00Z");
        assert_eq!(iso8601(820_454_400.0), "2027-01-01T00:00:00Z");
        assert_eq!(iso8601(-1.0), "2000-12-31T23:59:59Z");
    }

    #[test]
    fn cleaned_text_cannot_drive_the_terminal() {
        assert_eq!(clean("a\u{1b}[2Jb\u{202e}c\u{1b}]52;c;x\u{7}\n"), "abc\n");
    }

    #[test]
    fn digest_separates_fields() {
        assert_ne!(digest(&["ab".into(), "c".into()]), digest(&["a".into(), "bc".into()]));
    }
}
