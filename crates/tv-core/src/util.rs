//! Small helpers: random ids, URL encoding, grid movement.

use std::io;
use tv_input::Action;

pub fn random_hex(n: usize) -> io::Result<String> {
    let mut buf = vec![0u8; n];
    tv_platform::system::fill_random(&mut buf)?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Write a file only its owner can read (it holds a sign-in or a pairing),
/// in one step: a reader never sees half a file.
pub fn write_private(path: &std::path::Path, text: &str) -> io::Result<()> {
    tv_platform::fs::write_private(path, &path.with_extension("tmp"), text)
}

/// Percent-encode everything but unreserved characters (RFC 3986).
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Move inside a grid of `n` items, `cols` wide. `None`: Up from the first
/// row (leave the grid).
pub fn grid_move(i: usize, action: Action, cols: usize, n: usize) -> Option<usize> {
    if n == 0 {
        return if action == Action::Up { None } else { Some(0) };
    }
    Some(match action {
        Action::Left if !i.is_multiple_of(cols) => i - 1,
        Action::Right if i % cols < cols - 1 && i + 1 < n => i + 1,
        Action::Up if i >= cols => i - cols,
        Action::Up => return None,
        Action::Down if i + cols < n => i + cols,
        // Last partial row: Down from above moves to the last item.
        Action::Down if i / cols < (n - 1) / cols => n - 1,
        _ => i,
    })
}

/// "2026-10-22T19:14:45+00:00" → Unix seconds.
pub fn parse_time(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (h, mi, se) = (n(11..13)?, n(14..16)?, n(17..19)?);
    // Offset "+05:30" / "-04:00" / "Z".
    let off = match s.get(19..20) {
        Some(sign @ ("+" | "-")) => {
            let m = n(20..22)? * 60 + n(23..25)?;
            if sign == "+" { m * 60 } else { -m * 60 }
        }
        _ => 0,
    };
    // Days from 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + se - off)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_and_grid() {
        assert_eq!(percent_encode("a b/é"), "a%20b%2F%C3%A9");
        assert_eq!(grid_move(0, Action::Right, 3, 5), Some(1));
        assert_eq!(grid_move(1, Action::Down, 3, 5), Some(4));
        assert_eq!(grid_move(2, Action::Down, 3, 5), Some(4));
        assert_eq!(grid_move(1, Action::Up, 3, 5), None);
        assert_eq!(random_hex(4).unwrap().len(), 8);
    }
}
