//! Output names built from a pattern such as "Show - S01EXX", where the run of X is the episode number.

/// Episode number found in a file name: S01E05, s1.e5, 1x05, E05 or Ep05.
pub fn episode_number(file_name: &str) -> Option<u32> {
    let s: Vec<char> = file_name.to_lowercase().chars().collect();
    let digits = |from: usize, max: usize| -> Option<(u32, usize)> {
        let n = s[from..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 || n > max {
            return None;
        }
        let text: String = s[from..from + n].iter().collect();
        Some((text.parse().ok()?, from + n))
    };
    let boundary = |i: usize| i == 0 || !s[i - 1].is_ascii_alphanumeric();

    // S01E05 (separators allowed between season and episode)
    for i in 0..s.len() {
        if s[i] == 's' && boundary(i) {
            if let Some((_, mut j)) = digits(i + 1, 2) {
                while j < s.len() && matches!(s[j], ' ' | '.' | '_' | '-') {
                    j += 1;
                }
                if j < s.len() && s[j] == 'e' {
                    if let Some((ep, _)) = digits(j + 1, 3) {
                        return Some(ep);
                    }
                }
            }
        }
    }
    // 1x05
    for i in 1..s.len() {
        if s[i] == 'x' && s[i - 1].is_ascii_digit() {
            let start = (0..i).rev().take_while(|&k| s[k].is_ascii_digit()).last().unwrap_or(i);
            if boundary(start) && i - start <= 2 {
                if let Some((ep, end)) = digits(i + 1, 3) {
                    if end == s.len() || !s[end].is_ascii_digit() {
                        return Some(ep);
                    }
                }
            }
        }
    }
    // E05 / Ep05 / Episode 5
    for i in 0..s.len() {
        if s[i] == 'e' && boundary(i) {
            for prefix in ["episode", "ep", "e"] {
                let p: Vec<char> = prefix.chars().collect();
                if s.len() >= i + p.len() && s[i..i + p.len()] == p[..] {
                    let mut j = i + p.len();
                    while j < s.len() && matches!(s[j], ' ' | '.' | '_') {
                        j += 1;
                    }
                    if let Some((ep, _)) = digits(j, 3) {
                        return Some(ep);
                    }
                }
            }
        }
    }
    None
}

/// Season number found in a file name: S02E05 or 2x05.
pub fn season_number(file_name: &str) -> Option<u32> {
    let s: Vec<char> = file_name.to_lowercase().chars().collect();
    let boundary = |i: usize| i == 0 || !s[i - 1].is_ascii_alphanumeric();
    for i in 0..s.len() {
        if s[i] == 's' && boundary(i) {
            let n = s[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if (1..=2).contains(&n) {
                let mut j = i + 1 + n;
                while j < s.len() && matches!(s[j], ' ' | '.' | '_' | '-') {
                    j += 1;
                }
                if j + 1 < s.len() && s[j] == 'e' && s[j + 1].is_ascii_digit() {
                    return s[i + 1..i + 1 + n].iter().collect::<String>().parse().ok();
                }
            }
        }
    }
    for i in 1..s.len() {
        if s[i] == 'x' && s[i - 1].is_ascii_digit() && s.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
            let start = (0..i).rev().take_while(|&k| s[k].is_ascii_digit()).last().unwrap_or(i);
            if boundary(start) && i - start <= 2 {
                return s[start..i].iter().collect::<String>().parse().ok();
            }
        }
    }
    None
}

/// Season placeholder: a run of at least two X right after an S, before the episode's ("Show - SXXEXX").
fn season_placeholder(pattern: &str) -> Option<(usize, usize)> {
    let (ep_start, _) = placeholder(pattern)?;
    let b = pattern.as_bytes();
    let mut i = 0;
    while i < ep_start {
        if b[i] == b'X' && i > 0 && b[i - 1] == b'S' {
            let start = i;
            while i < ep_start && b[i] == b'X' {
                i += 1;
            }
            if i - start >= 2 {
                return Some((start, i - start));
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Position and length of the episode placeholder: the last run of at least two uppercase X.
fn placeholder(pattern: &str) -> Option<(usize, usize)> {
    let b = pattern.as_bytes();
    let mut found = None;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'X' {
            let start = i;
            while i < b.len() && b[i] == b'X' {
                i += 1;
            }
            if i - start >= 2 {
                found = Some((start, i - start));
            }
        } else {
            i += 1;
        }
    }
    found
}

pub fn validate_pattern(pattern: &str) -> Result<(), String> {
    if pattern.trim().is_empty() {
        return Err("the name pattern is empty".into());
    }
    if let Some(c) = pattern.chars().find(|c| r#"<>:"/\|?*"#.contains(*c) || c.is_control()) {
        return Err(format!("the character {c:?} is not allowed in a file name"));
    }
    if placeholder(pattern).is_none() {
        return Err("the pattern needs XX where the episode number goes".into());
    }
    Ok(())
}

/// File name (with .mkv) for an episode, e.g. ("Show - S01EXX", 5) → "Show - S01E05.mkv".
#[cfg(test)]
pub fn apply(pattern: &str, episode: u32) -> Result<String, String> {
    apply_with_season(pattern, episode, None)
}

/// Same, with the season when the pattern has SXX: ("Show - SXXEXX", 5, Some(2)) → "Show - S02E05.mkv".
pub fn apply_with_season(pattern: &str, episode: u32, season: Option<u32>) -> Result<String, String> {
    validate_pattern(pattern)?;
    let pattern = pattern.trim_end();
    let (start, len) = placeholder(pattern).unwrap();
    let mut stem = format!("{}{:0len$}{}", &pattern[..start], episode, &pattern[start + len..], len = len);
    if let Some((s_start, s_len)) = season_placeholder(pattern) {
        let season = season.ok_or("no season number in the name")?;
        stem = format!("{}{:0len$}{}", &stem[..s_start], season, &stem[s_start + s_len..], len = s_len);
    }
    Ok(format!("{}.mkv", stem.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_episode_numbers() {
        assert_eq!(episode_number("Northwind.S02E05.2160p.UHD.mkv"), Some(5));
        assert_eq!(episode_number("show s1.e12 720p.mkv"), Some(12));
        assert_eq!(episode_number("Show - S01 E103.mkv"), Some(103));
        assert_eq!(episode_number("show 2x07 hdtv.mkv"), Some(7));
        assert_eq!(episode_number("Anime - Ep 09 [1080p].mkv"), Some(9));
        assert_eq!(episode_number("Anime_E11.mkv"), Some(11));
        assert_eq!(episode_number("Movie 1920x1080.mkv"), None);
        assert_eq!(episode_number("Effects.2160p.mkv"), None);
        assert_eq!(episode_number("Seven.mkv"), None);
    }

    #[test]
    fn applies_pattern() {
        assert_eq!(apply("Northwind - S02EXX", 5).unwrap(), "Northwind - S02E05.mkv");
        assert_eq!(apply("The X-Files - S01EXX", 12).unwrap(), "The X-Files - S01E12.mkv");
        assert_eq!(apply("Anime - XXX", 7).unwrap(), "Anime - 007.mkv");
        assert_eq!(apply("Show S01EXX ", 1).unwrap(), "Show S01E01.mkv");
        assert_eq!(apply_with_season("Show - SXXEXX", 5, Some(2)).unwrap(), "Show - S02E05.mkv");
        assert_eq!(apply_with_season("The X-Files SXXEXXX", 7, Some(10)).unwrap(), "The X-Files S10E007.mkv");
        assert!(apply_with_season("Show - SXXEXX", 5, None).is_err());
    }

    #[test]
    fn finds_season_numbers() {
        assert_eq!(season_number("Northwind.S02E05.2160p.mkv"), Some(2));
        assert_eq!(season_number("show s1.e12.mkv"), Some(1));
        assert_eq!(season_number("show 3x07 hdtv.mkv"), Some(3));
        assert_eq!(season_number("Anime - Ep 09.mkv"), None);
        assert_eq!(season_number("Movie 1920x1080.mkv"), None);
    }

    #[test]
    fn rejects_bad_patterns() {
        assert!(validate_pattern("Show - S01E").is_err());
        assert!(validate_pattern("Show: S01EXX").is_err());
        assert!(validate_pattern("  ").is_err());
    }
}
