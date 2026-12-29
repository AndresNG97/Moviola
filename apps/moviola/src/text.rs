//! Numbers and dates the way people say them.

use std::time::SystemTime;

use moviola_core::library::{Clip, ClipInfo};
use moviola_windows::system::local_time;

const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];

pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    match megabytes {
        m if m >= 1000.0 => format!("{:.1} GB", m / 1000.0).replace('.', ","),
        m if m >= 10.0 => format!("{m:.0} MB"),
        m => format!("{m:.1} MB").replace('.', ","),
    }
}

/// `1:05`, or `1:02:05` when it takes more than an hour.
pub fn duration(seconds: f64) -> String {
    let total = seconds.round() as u64;
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// With tenths, for the editor.
pub fn precise(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02},{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

pub fn moment(time: SystemTime) -> String {
    let minutes = SystemTime::now().duration_since(time).map_or(0, |d| d.as_secs() / 60);
    if minutes < 1 {
        return "ahora mismo".into();
    }
    if minutes < 60 {
        return format!("hace {minutes} min");
    }
    let (Some(then), Some(now)) = (local_time(time), local_time(SystemTime::now())) else { return String::new() };
    let hour = format!("{}:{:02}", then.3, then.4);
    if (then.0, then.1, then.2) == (now.0, now.1, now.2) {
        return format!("hoy, {hour}");
    }
    let month = MONTHS[(then.1 as usize).clamp(1, 12) - 1];
    if then.0 == now.0 { format!("{} {month}, {hour}", then.2) } else { format!("{} {month} {}", then.2, then.0) }
}

/// Clips that nobody has renamed carry the date in the name, which is already said apart.
pub fn title(clip: &Clip) -> &str {
    let stamp = |text: &str| {
        text.len() == 19 && text.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7 | 13 | 16) { b == b'-' } else { b == b' ' || b.is_ascii_digit() })
    };
    let base = clip.title.strip_suffix(" grabación").unwrap_or(&clip.title);
    match base.len().checked_sub(20).and_then(|cut| base.split_at_checked(cut)) {
        Some((name, rest)) if !name.is_empty() && rest.starts_with(' ') && stamp(&rest[1..]) => name,
        _ => &clip.title,
    }
}

pub fn resolution(info: &ClipInfo) -> String {
    format!("{}p {}", info.height, info.fps.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_names_lose_their_date() {
        let clip = |title: &str| Clip { path: "a.mp4".into(), title: title.into(), game: "Portal".into(), size: 0, modified: SystemTime::now() };
        assert_eq!(title(&clip("Portal 2026-12-23 00-43-39")), "Portal");
        assert_eq!(title(&clip("Portal 2026-12-23 00-43-39 grabación")), "Portal");
        assert_eq!(title(&clip("Pokémon ñ 2026-12-23 00-43-39")), "Pokémon ñ");
        assert_eq!(title(&clip("Mi mejor jugada del año, ñ")), "Mi mejor jugada del año, ñ");
        assert_eq!((duration(65.2), precise(65.27), size(1_450_000_000)), ("1:05".into(), "1:05,3".into(), "1,4 GB".into()));
    }
}
