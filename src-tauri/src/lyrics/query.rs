use once_cell::sync::Lazy;
use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use super::types::ParsedQuery;

static WHITESPACE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());

static CREDITS: Lazy<Vec<Regex>> = Lazy::new(|| {
    vec![
        Regex::new(r"(?i)\s*[(\[]\s*(?:feat|ft|featuring|with)\b[^)\]]*[)\]]").unwrap(),
        Regex::new(r"(?i)\s+(?:feat|ft|featuring)\.?\s+.*$").unwrap(),
        Regex::new(
            r"(?i)\s*[(\[]\s*(?:official\s*)?(?:music\s*)?(?:video|audio|visuali[sz]er|lyrics?\s*video|lyrics?|m/?v|hd|hq|4k|full\s*song)\s*[)\]]",
        )
        .unwrap(),
        Regex::new(r"(?i)\s*[(\[]\s*official\s*[)\]]").unwrap(),
    ]
});

static COLON_DUR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:^|\s|[,;(\[])(\d{1,2}):(\d{2})(?::(\d{2}))?(?:$|\s|[,;)\]])").unwrap());

static SEC_DUR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:^|\s|[,;(\[])(\d{2,4})\s*(?:s|sec|secs|с|сек)(?:$|\s|[,;)\]])").unwrap());

static DASH_SPLIT: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+[-–—]\s+").unwrap());

pub fn for_lyrics_search(title: &str) -> String {
    let mut name = title.to_string();
    for re in CREDITS.iter() {
        name = re.replace_all(&name, " ").into_owned();
    }
    let cleaned = WHITESPACE
        .replace_all(&name, " ")
        .trim()
        .trim_end_matches(&[',', '-', '–', '—'][..])
        .trim()
        .to_string();
    if cleaned.is_empty() {
        title.trim().to_string()
    } else {
        cleaned
    }
}

pub fn artist_for_lyrics_search(artist: &str) -> String {
    let trimmed = artist.trim();
    let lower = trimmed.to_lowercase();
    let out = if lower.ends_with(" - topic") {
        trimmed[..trimmed.len() - 8].trim().to_string()
    } else {
        trimmed.to_string()
    };
    if out.is_empty() {
        trimmed.to_string()
    } else {
        out
    }
}

pub fn parse_duration_value(val: Option<&str>) -> Option<i64> {
    let s = val?.trim();
    if s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() == 2 {
        let m: i64 = parts[0].trim().parse().ok()?;
        let sec: i64 = parts[1].trim().parse().ok()?;
        if sec < 60 && m >= 0 && sec >= 0 {
            let total = m * 60 + sec;
            return (total > 0).then_some(total);
        }
    } else if parts.len() == 3 {
        let h: i64 = parts[0].trim().parse().ok()?;
        let m: i64 = parts[1].trim().parse().ok()?;
        let sec: i64 = parts[2].trim().parse().ok()?;
        if m < 60 && sec < 60 {
            let total = h * 3600 + m * 60 + sec;
            return (total > 0).then_some(total);
        }
    }
    let stripped = s
        .trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace())
        .trim();
    let n: f64 = stripped.parse().ok()?;
    if n.is_finite() && n > 0.0 {
        Some(n.round() as i64)
    } else {
        None
    }
}

pub fn parse_search_input(
    raw_query: &str,
    explicit_title: Option<&str>,
    explicit_artist: Option<&str>,
    explicit_duration: Option<&str>,
) -> ParsedQuery {
    let mut text = raw_query.trim().to_string();
    let mut duration_sec = parse_duration_value(explicit_duration);

    if duration_sec.is_none() && !text.is_empty() {
        if let Some(caps) = COLON_DUR.captures(&text) {
            let a: i64 = caps[1].parse().unwrap_or(0);
            let b: i64 = caps[2].parse().unwrap_or(99);
            let c: Option<i64> = caps.get(3).and_then(|m| m.as_str().parse().ok());
            if b < 60 && c.map(|v| v < 60).unwrap_or(true) {
                duration_sec = Some(match c {
                    Some(s) => a * 3600 + b * 60 + s,
                    None => a * 60 + b,
                });
                let full = caps.get(0).unwrap();
                let mut next = String::new();
                next.push_str(&text[..full.start()]);
                next.push(' ');
                next.push_str(&text[full.end()..]);
                text = WHITESPACE.replace_all(&next, " ").trim().to_string();
            }
        } else if let Some(caps) = SEC_DUR.captures(&text) {
            if let Ok(sec) = caps[1].parse::<i64>() {
                if sec > 0 {
                    duration_sec = Some(sec);
                    let full = caps.get(0).unwrap();
                    let mut next = String::new();
                    next.push_str(&text[..full.start()]);
                    next.push(' ');
                    next.push_str(&text[full.end()..]);
                    text = WHITESPACE.replace_all(&next, " ").trim().to_string();
                }
            }
        }
    }

    let mut title = explicit_title.unwrap_or("").trim().to_string();
    let mut artist = explicit_artist.unwrap_or("").trim().to_string();

    if title.is_empty() && !text.is_empty() {
        if artist.is_empty() && DASH_SPLIT.is_match(&text) {
            let parts: Vec<&str> = DASH_SPLIT.split(&text).collect();
            if parts.len() >= 2 {
                artist = parts[0].trim().to_string();
                title = parts[1..].join(" - ").trim().to_string();
            } else {
                title = text;
            }
        } else if artist.is_empty() && text.contains(',') {
            let parts: Vec<&str> = text
                .split(',')
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .collect();
            if parts.len() >= 2 {
                title = parts[0].to_string();
                artist = parts[1..].join(", ");
            } else {
                title = text;
            }
        } else {
            title = text;
        }
    }

    let trim_chars: &[char] = &[',', ';', '-', '–', '—', ' '];
    title = title.trim_matches(trim_chars).trim().to_string();
    artist = artist.trim_matches(trim_chars).trim().to_string();

    ParsedQuery {
        raw: raw_query.trim().to_string(),
        title: if title.is_empty() {
            String::new()
        } else {
            for_lyrics_search(&title)
        },
        artist: if artist.is_empty() {
            String::new()
        } else {
            artist_for_lyrics_search(&artist)
        },
        duration_sec: duration_sec.filter(|&d| d > 0),
    }
}

pub fn normalize_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.nfd() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else if !unicode_combining(ch) {
            out.push(' ');
        }
    }
    WHITESPACE.replace_all(&out, " ").trim().to_string()
}

fn unicode_combining(ch: char) -> bool {
    ('\u{0300}'..='\u{036F}').contains(&ch)
        || ('\u{1AB0}'..='\u{1AFF}').contains(&ch)
        || ('\u{1DC0}'..='\u{1DFF}').contains(&ch)
        || ('\u{20D0}'..='\u{20FF}').contains(&ch)
        || ('\u{FE20}'..='\u{FE2F}').contains(&ch)
}
