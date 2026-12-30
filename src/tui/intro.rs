//! The opening: a halftone diamond grows, a ripple passes through it, and it opens onto the tasks.
//! It only covers what is already there, so nothing waits for it.
use super::text::*;
use unicode_segmentation::UnicodeSegmentation;

pub const FRAME: u64 = 30;
pub const FRAMES: usize = 24;
/// From this frame on, the middle opens.
const OPENS: usize = 14;

/// What stands in a cell while the picture covers it. None lets the screen show through.
fn dot(x: usize, y: usize, width: usize, height: usize, frame: usize) -> Option<(char, Style)> {
    let (across, down) = ((x as f64 + 0.5 - width as f64 / 2.0).abs(), (y as f64 + 0.5 - height as f64 / 2.0).abs());
    let time = frame as f64;
    // Cells are twice as tall as wide, so halving the width draws an even diamond.
    let (distance, round) = (across / 2.0 + down, (across / 2.0).hypot(down));
    let full = (height as f64 * 0.46).min(width as f64 * 0.2);
    let grown = full * (1.0 - (1.0 - (time / 9.0).min(1.0)).powi(3));
    if frame >= OPENS {
        let corner = width as f64 / 4.0 + height as f64 / 2.0;
        if distance < corner * ((time - OPENS as f64 + 1.0) / (FRAMES - OPENS) as f64).powi(2) { return None; }
    }
    let inside = if distance < grown { 0.45 + 0.55 * (round * 0.55 - time * 0.55).sin().abs() } else { 0.0 };
    // A ring leaves the diamond and fades on its way out.
    let ring = time * 1.9 - 3.0;
    let ripple = (1.0 - (round - ring).abs() / 2.5).max(0.0) * (1.0 - ring / (full * 4.0)).clamp(0.0, 0.7);
    let ink = inside.max(ripple);
    // Halftone: dots sit on a slanted grid and grow with the ink. The gaps fill only where it is dark.
    // Counted from the middle, so both halves match.
    let place = (across as usize + 2 * (down as usize % 2)) % 4;
    let (on_grid, between) = (place == 0, place == 2);
    let level = if on_grid { ink } else if between { ink - 0.3 } else { ink - 0.62 };
    let shape = match (level * 6.0) as i32 { i32::MIN..=0 => ' ', 1 => '.', 2 => ':', 3 => 'o', 4 => 'O', _ => '@' };
    Some((shape, if ink > 0.8 { HEAD } else if ink > 0.4 { ACCENT } else { FAINT }))
}

/// Draws one frame over `rows`.
pub fn cover(rows: &mut [Line], width: usize, frame: usize) {
    let height = rows.len();
    for (y, line) in rows.iter_mut().enumerate() {
        let mut made: Vec<Span> = vec![];
        let mut put = |text: &str, style: Style, link: &Option<String>| match made.last_mut() {
            Some(last) if last.style == style && last.link == *link => last.text.push_str(text),
            _ => made.push(Span { text: text.into(), style, link: link.clone() }),
        };
        let old = std::mem::take(line);
        let space = width.saturating_sub(old.width());
        let mut x = 0;
        for s in old.spans.iter().chain([&span(" ".repeat(space), PLAIN)]) {
            for piece in s.text.graphemes(true) {
                let cells = cell(piece);
                if dot(x, y, width, height, frame).is_none() { put(piece, s.style, &s.link); }
                else { for n in x..x + cells { let (shape, style) = dot(n, y, width, height, frame).unwrap_or((' ', PLAIN)); put(shape.encode_utf8(&mut [0; 4]), style, &None); } }
                x += cells;
            }
        }
        *line = row(made);
    }
}
