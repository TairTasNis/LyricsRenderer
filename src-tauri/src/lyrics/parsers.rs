use std::collections::HashMap;

use once_cell::sync::Lazy;
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde_json::Value;

use super::types::{LyricLine, LyricSyllable, LyricWord, SyncType};

#[derive(Debug, Clone)]
pub struct TimedRun {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

static HEX_ENT: Lazy<Regex> = Lazy::new(|| Regex::new(r"&#x([0-9a-fA-F]+);").unwrap());
static DEC_ENT: Lazy<Regex> = Lazy::new(|| Regex::new(r"&#(\d+);").unwrap());
static INSTRUMENTAL_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"纯音乐.*欣赏").unwrap());
static LRC_LINE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^\[(\d{1,3}):(\d{2})[.:](\d{2,3})](.*)$").unwrap());
static WORD_STAMP_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"<(\d{1,3}):(\d{2})[.:](\d{2,3})>([^<]*)").unwrap());
static STAMP_ANY_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[(\d{1,3}):(\d{2})[.:](\d{2,3})]").unwrap());
static WORD_TAG_STRIP: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"<(\d{1,3}):(\d{2})[.:](\d{2,3})>").unwrap());
static PREFIX_CLEAN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^(?:<R>|\{(?:bg|agent:v\d+)\}|\s*v\d+:\s*)+").unwrap());
static META_LINE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\[[A-Za-z]+:.*]$").unwrap());
static PLAIN_ERR_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:lyrics? (?:not found|unavailable)|error)\b").unwrap());
static KARAOKE_CONTENT_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)LyricContent\s*=\s*"([^"]*)""#).unwrap());
static KARAOKE_LINE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^\[(\d{1,8}),(\d{1,8})](.*)$").unwrap());
static KARAOKE_PREFIX_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)([^()]*)").unwrap());
static KARAOKE_SUFFIX_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"([^()]*)\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)").unwrap());
static KARAOKE_WORD_TIME: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\(\d{1,8},\d{1,8}(?:,\d{1,8})?\)").unwrap());
static KUGOU_STAMPED: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\[\d{2}:\d{2}\.\d{2,3}].*").unwrap());
static KUGOU_CREDIT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^.+][^\[]+[:：].+").unwrap());
static TTML_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)<tt(?:\s|>)").unwrap());

pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let s = HEX_ENT.replace_all(text, |caps: &regex::Captures| {
        u32::from_str_radix(&caps[1], 16)
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_else(|| caps[0].to_string())
    });
    let s = DEC_ENT.replace_all(&s, |caps: &regex::Captures| {
        caps[1]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_else(|| caps[0].to_string())
    });
    s.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

pub fn is_instrumental_notice(lines: &[LyricLine]) -> bool {
    let sung: Vec<&str> = lines
        .iter()
        .map(|l| l.text.trim())
        .filter(|t| !t.is_empty())
        .collect();
    !sung.is_empty() && sung.iter().all(|t| INSTRUMENTAL_RE.is_match(t))
}

pub fn classify_sync_type(lines: &[LyricLine]) -> SyncType {
    if lines.is_empty() {
        return SyncType::None;
    }
    if lines.iter().any(|l| !l.words.is_empty()) {
        return SyncType::Word;
    }
    if lines.iter().any(|l| l.time_ms > 0) {
        return SyncType::Line;
    }
    SyncType::Plain
}

pub fn words_from_runs(runs: &[TimedRun]) -> Vec<LyricWord> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut syllables: Vec<LyricSyllable> = Vec::new();
    let mut start_ms: i64 = 0;
    let mut end_ms: i64 = 0;

    let flush = |words: &mut Vec<LyricWord>,
                 current: &mut String,
                 syllables: &mut Vec<LyricSyllable>,
                 start_ms: i64,
                 end_ms: i64| {
        let trimmed = current.trim().to_string();
        if !trimmed.is_empty() && !syllables.is_empty() {
            words.push(LyricWord {
                start_ms,
                end_ms: end_ms.max(start_ms),
                text: trimmed,
                syllables: Some(syllables.clone()),
            });
        }
        current.clear();
        syllables.clear();
    };

    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        if run.text.trim().is_empty() {
            flush(&mut words, &mut current, &mut syllables, start_ms, end_ms);
            continue;
        }
        if run.text.chars().next().map(|c| c.is_whitespace()).unwrap_or(false) {
            flush(&mut words, &mut current, &mut syllables, start_ms, end_ms);
        }
        if current.is_empty() {
            start_ms = run.start_ms;
        }
        let part = run.text.trim();
        current.push_str(part);
        syllables.push(LyricSyllable {
            start_ms: run.start_ms,
            end_ms: run.end_ms.max(run.start_ms),
            text: part.to_string(),
        });
        end_ms = end_ms.max(run.end_ms);
        if run.text.chars().last().map(|c| c.is_whitespace()).unwrap_or(false) {
            flush(&mut words, &mut current, &mut syllables, start_ms, end_ms);
        }
    }
    flush(&mut words, &mut current, &mut syllables, start_ms, end_ms);
    words
}

pub fn parse_ttml_time(val: &str) -> Option<i64> {
    let raw = val.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(ms_str) = raw.strip_suffix("ms") {
        let n: f64 = ms_str.parse().ok()?;
        return n.is_finite().then_some(n.round() as i64);
    }
    let stripped = raw.strip_suffix('s').unwrap_or(raw);
    let parts: Vec<f64> = stripped
        .split(':')
        .map(|p| p.parse::<f64>())
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let seconds = match parts.len() {
        1 => parts[0],
        2 => parts[0] * 60.0 + parts[1],
        3 => parts[0] * 3600.0 + parts[1] * 60.0 + parts[2],
        _ => return None,
    };
    seconds.is_finite().then_some((seconds * 1000.0).round() as i64)
}

#[derive(Debug, Clone)]
struct XmlElem {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<XmlNode>,
}

#[derive(Debug, Clone)]
enum XmlNode {
    Element(XmlElem),
    Text(String),
}

impl XmlElem {
    fn attr(&self, key: &str) -> Option<&str> {
        let local = key.split(':').last().unwrap_or(key);
        for (k, v) in &self.attrs {
            if k == key || k == local || k.ends_with(&format!(":{}", local)) {
                return Some(v.as_str());
            }
        }
        None
    }

    fn local_name(&self) -> &str {
        self.name.split(':').last().unwrap_or(&self.name)
    }
}

fn parse_xml_tree(xml: &str) -> Vec<XmlNode> {
    let mut reader = Reader::from_str(xml);
    // CRITICAL: keep whitespace text nodes between <span> elements!
    reader.config_mut().trim_text(false);
    let mut stack: Vec<XmlElem> = Vec::new();
    let mut roots: Vec<XmlNode> = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut attrs = Vec::new();
                for a in e.attributes().flatten() {
                    let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                    let v = a
                        .unescape_value()
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
                    attrs.push((k, v));
                }
                stack.push(XmlElem {
                    name,
                    attrs,
                    children: Vec::new(),
                });
            }
            Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut attrs = Vec::new();
                for a in e.attributes().flatten() {
                    let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                    let v = a
                        .unescape_value()
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
                    attrs.push((k, v));
                }
                let node = XmlNode::Element(XmlElem {
                    name,
                    attrs,
                    children: Vec::new(),
                });
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else {
                    roots.push(node);
                }
            }
            Ok(Event::End(_)) => {
                if let Some(elem) = stack.pop() {
                    let node = XmlNode::Element(elem);
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        roots.push(node);
                    }
                }
            }
            Ok(Event::Text(e)) => {
                let txt = e
                    .unescape()
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| String::from_utf8_lossy(e.as_ref()).into_owned());
                if !txt.is_empty() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(XmlNode::Text(txt));
                    }
                }
            }
            Ok(Event::CData(e)) => {
                let txt = String::from_utf8_lossy(e.as_ref()).into_owned();
                if !txt.is_empty() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(XmlNode::Text(txt));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    while let Some(elem) = stack.pop() {
        roots.push(XmlNode::Element(elem));
    }
    roots
}

fn find_paragraphs<'a>(nodes: &'a [XmlNode], out: &mut Vec<&'a XmlElem>) {
    for node in nodes {
        if let XmlNode::Element(el) = node {
            if el.local_name().eq_ignore_ascii_case("p") {
                out.push(el);
            } else {
                find_paragraphs(&el.children, out);
            }
        }
    }
}

fn extract_plain_xml(nodes: &[XmlNode], out: &mut String) {
    for node in nodes {
        match node {
            XmlNode::Text(t) => out.push_str(t),
            XmlNode::Element(el) => {
                let role = el.attr("ttm:role").unwrap_or("");
                if role == "x-translation" || role == "x-roman" {
                    continue;
                }
                extract_plain_xml(&el.children, out);
            }
        }
    }
}

fn has_timed_child(nodes: &[XmlNode]) -> bool {
    for node in nodes {
        if let XmlNode::Element(el) = node {
            if el.attr("begin").map(|v| !v.is_empty()).unwrap_or(false) {
                return true;
            }
            if has_timed_child(&el.children) {
                return true;
            }
        }
    }
    false
}

enum Piece {
    Text(String),
    Timed { text: String, start_ms: i64, end_ms: i64 },
}

fn collect_ttml_pieces(nodes: &[XmlNode], out: &mut Vec<Piece>, backing: &mut Vec<Piece>, in_bg: bool) {
    for node in nodes {
        match node {
            XmlNode::Text(t) => {
                if !t.is_empty() {
                    if in_bg {
                        backing.push(Piece::Text(t.clone()));
                    } else {
                        out.push(Piece::Text(t.clone()));
                    }
                }
            }
            XmlNode::Element(el) => {
                let role = el.attr("ttm:role").unwrap_or("");
                if role == "x-translation" || role == "x-roman" {
                    continue;
                }
                let next_bg = in_bg || role == "x-bg";
                let begin = el.attr("begin").and_then(parse_ttml_time);
                let end = el.attr("end").and_then(parse_ttml_time);
                if let (Some(b), Some(e)) = (begin, end) {
                    if !has_timed_child(&el.children) {
                        let mut txt = String::new();
                        extract_plain_xml(&el.children, &mut txt);
                        let p = Piece::Timed {
                            text: decode_entities(&txt),
                            start_ms: b,
                            end_ms: e,
                        };
                        if next_bg {
                            backing.push(p);
                        } else {
                            out.push(p);
                        }
                        continue;
                    }
                }
                collect_ttml_pieces(&el.children, out, backing, next_bg);
            }
        }
    }
}

fn merge_ttml_pieces(pieces: &[Piece]) -> Vec<LyricWord> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut syllables: Vec<LyricSyllable> = Vec::new();
    let mut start_ms: i64 = 0;
    let mut end_ms: i64 = 0;
    let mut timed = false;

    let flush = |words: &mut Vec<LyricWord>,
                 current: &mut String,
                 syllables: &mut Vec<LyricSyllable>,
                 start_ms: i64,
                 end_ms: i64,
                 timed: &mut bool| {
        let trimmed = current.trim().to_string();
        if !trimmed.is_empty() && *timed {
            words.push(LyricWord {
                start_ms,
                end_ms: end_ms.max(start_ms),
                text: trimmed,
                syllables: Some(syllables.clone()),
            });
        }
        current.clear();
        syllables.clear();
        *timed = false;
    };

    for piece in pieces {
        match piece {
            Piece::Text(t) => {
                if t.trim().is_empty() {
                    flush(&mut words, &mut current, &mut syllables, start_ms, end_ms, &mut timed);
                } else if timed {
                    current.push_str(t);
                }
            }
            Piece::Timed {
                text,
                start_ms: s,
                end_ms: e,
            } => {
                if text.trim().is_empty() {
                    continue;
                }
                if text.chars().next().map(|c| c.is_whitespace()).unwrap_or(false) {
                    flush(&mut words, &mut current, &mut syllables, start_ms, end_ms, &mut timed);
                }
                if current.is_empty() {
                    start_ms = *s;
                }
                let part = text.trim();
                current.push_str(part);
                syllables.push(LyricSyllable {
                    start_ms: *s,
                    end_ms: (*e).max(*s),
                    text: part.to_string(),
                });
                end_ms = end_ms.max(*e);
                timed = true;
                if text.chars().last().map(|c| c.is_whitespace()).unwrap_or(false) {
                    flush(&mut words, &mut current, &mut syllables, start_ms, end_ms, &mut timed);
                }
            }
        }
    }
    flush(&mut words, &mut current, &mut syllables, start_ms, end_ms, &mut timed);
    words
}

fn collect_ttml_transliterations(nodes: &[XmlNode], out: &mut HashMap<String, String>) {
    for node in nodes {
        if let XmlNode::Element(el) = node {
            if el.local_name().eq_ignore_ascii_case("transliteration") {
                for child in &el.children {
                    if let XmlNode::Element(t_el) = child {
                        if t_el.local_name().eq_ignore_ascii_case("text") {
                            if let Some(key) = t_el.attr("for") {
                                let mut buf = String::new();
                                extract_plain_xml(&t_el.children, &mut buf);
                                let cleaned = decode_entities(&buf)
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                if !cleaned.is_empty() && !out.contains_key(key) {
                                    out.insert(key.to_string(), cleaned);
                                }
                            }
                        }
                    }
                }
            } else {
                collect_ttml_transliterations(&el.children, out);
            }
        }
    }
}

fn extract_inline_roman(nodes: &[XmlNode], out: &mut String) {
    for node in nodes {
        if let XmlNode::Element(el) = node {
            if el.attr("ttm:role") == Some("x-roman") {
                let mut buf = String::new();
                extract_plain_xml(&el.children, &mut buf);
                if !buf.trim().is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(buf.trim());
                }
            } else {
                extract_inline_roman(&el.children, out);
            }
        }
    }
}

pub fn parse_ttml(ttml: &str) -> Vec<LyricLine> {
    let tree = parse_xml_tree(ttml);
    let mut paragraphs = Vec::new();
    find_paragraphs(&tree, &mut paragraphs);
    let mut translit_map = HashMap::new();
    collect_ttml_transliterations(&tree, &mut translit_map);

    let mut lines = Vec::new();
    for p in paragraphs {
        let agent = p.attr("ttm:agent").unwrap_or("");
        let alignment = if agent == "v2" { "end" } else { "start" }.to_string();

        let romanization = p
            .attr("itunes:key")
            .and_then(|k| translit_map.get(k).cloned())
            .or_else(|| {
                let mut r = String::new();
                extract_inline_roman(&p.children, &mut r);
                let cleaned = decode_entities(&r).split_whitespace().collect::<Vec<_>>().join(" ");
                (!cleaned.is_empty()).then_some(cleaned)
            });

        let mut pieces = Vec::new();
        let mut bg_pieces = Vec::new();
        collect_ttml_pieces(&p.children, &mut pieces, &mut bg_pieces, false);

        let words = merge_ttml_pieces(&pieces);
        let bg_words = merge_ttml_pieces(&bg_pieces);
        let background = if !bg_words.is_empty() {
            Some(Box::new(LyricLine {
                time_ms: bg_words[0].start_ms,
                end_ms: bg_words.last().map(|w| w.end_ms),
                text: bg_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                words: bg_words,
                background: None,
                alignment: None,
                romanization: None,
            translation: None,
            }))
        } else {
            None
        };

        let p_begin = p.attr("begin").and_then(parse_ttml_time);
        let p_end = p.attr("end").and_then(parse_ttml_time);

        if words.is_empty() {
            let mut txt = String::new();
            extract_plain_xml(&p.children, &mut txt);
            let cleaned = decode_entities(&txt).split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some(b) = p_begin {
                if !cleaned.is_empty() {
                    lines.push(LyricLine {
                        time_ms: b,
                        end_ms: p_end.filter(|&e| e > b),
                        text: cleaned,
                        words: Vec::new(),
                        background: None,
                        alignment: Some(alignment),
                        romanization,
                        translation: None,
                    });
                }
            }
        } else {
            let start = p_begin.map(|b| b.min(words[0].start_ms)).unwrap_or(words[0].start_ms);
            let end = p_end
                .filter(|&e| e > start)
                .or_else(|| words.last().map(|w| w.end_ms));
            lines.push(LyricLine {
                time_ms: start,
                end_ms: end,
                text: words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                words,
                background,
                alignment: Some(alignment),
                romanization,
                translation: None,
            });
        }
    }

    lines.sort_by_key(|l| l.time_ms);
    lines
}

fn lrc_stamp_ms(m: &str, s: &str, f: &str) -> i64 {
    let min: i64 = m.parse().unwrap_or(0);
    let sec: i64 = s.parse().unwrap_or(0);
    let frac: i64 = f.parse().unwrap_or(0);
    let frac_ms = if f.len() == 3 { frac } else { frac * 10 };
    min * 60_000 + sec * 1_000 + frac_ms
}

pub fn parse_karaoke_lrc(raw: &str) -> Vec<LyricLine> {
    let body_text = KARAOKE_CONTENT_RE
        .captures(raw)
        .map(|c| decode_entities(&c[1]))
        .unwrap_or_else(|| raw.to_string());

    let mut lines = Vec::new();
    for raw_line in body_text.lines() {
        let Some(caps) = KARAOKE_LINE_RE.captures(raw_line.trim()) else {
            continue;
        };
        let line_start: i64 = caps[1].parse().unwrap_or(0);
        let line_dur: i64 = caps[2].parse().unwrap_or(0);
        let body = &caps[3];

        let pref_runs: Vec<TimedRun> = KARAOKE_PREFIX_RE
            .captures_iter(body)
            .map(|wm| {
                let s: i64 = wm[1].parse().unwrap_or(0);
                let d: i64 = wm[2].parse().unwrap_or(0);
                TimedRun {
                    start_ms: s,
                    end_ms: s + d,
                    text: decode_entities(&wm[3]),
                }
            })
            .collect();

        let suff_runs: Vec<TimedRun> = KARAOKE_SUFFIX_RE
            .captures_iter(body)
            .map(|wm| {
                let s: i64 = wm[2].parse().unwrap_or(0);
                let d: i64 = wm[3].parse().unwrap_or(0);
                TimedRun {
                    start_ms: s,
                    end_ms: s + d,
                    text: decode_entities(&wm[1]),
                }
            })
            .collect();

        let pref_words = words_from_runs(&pref_runs);
        let suff_words = words_from_runs(&suff_runs);
        let pref_len: usize = pref_words.iter().map(|w| w.text.len()).sum();
        let suff_len: usize = suff_words.iter().map(|w| w.text.len()).sum();
        let words = if pref_len >= suff_len {
            pref_words
        } else {
            suff_words
        };
        if words.is_empty() {
            continue;
        }
        let text = decode_entities(&KARAOKE_WORD_TIME.replace_all(body, "")).trim().to_string();
        if text.is_empty() {
            continue;
        }
        let end_ms = if line_dur > 0 {
            Some(line_start + line_dur)
        } else {
            words.last().map(|w| w.end_ms)
        };
        lines.push(LyricLine {
            time_ms: line_start.min(words[0].start_ms),
            end_ms,
            text,
            words,
            background: None,
            alignment: Some("start".to_string()),
            romanization: None,
            translation: None,
        });
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

pub fn parse_enhanced_lrc(lrc: &str) -> Vec<LyricLine> {
    struct Row {
        time_ms: i64,
        body: String,
        words: Vec<(i64, String)>,
    }

    let mut rows = Vec::new();
    for raw_line in lrc.lines() {
        let Some(caps) = LRC_LINE_RE.captures(raw_line.trim()) else {
            continue;
        };
        let time_ms = lrc_stamp_ms(&caps[1], &caps[2], &caps[3]);
        let body = PREFIX_CLEAN.replace(&caps[4], "").into_owned();
        let words: Vec<(i64, String)> = WORD_STAMP_RE
            .captures_iter(&body)
            .map(|wm| {
                (
                    lrc_stamp_ms(&wm[1], &wm[2], &wm[3]),
                    decode_entities(&wm[4]),
                )
            })
            .collect();
        rows.push(Row { time_ms, body, words });
    }

    if !rows.iter().any(|r| !r.words.is_empty()) {
        return Vec::new();
    }
    rows.sort_by_key(|r| r.time_ms);

    let mut lines = Vec::new();
    for i in 0..rows.len() {
        let row = &rows[i];
        if row.words.is_empty() {
            let text = decode_entities(row.body.trim());
            if !text.is_empty() {
                lines.push(LyricLine {
                    time_ms: row.time_ms,
                    end_ms: rows.get(i + 1).map(|r| r.time_ms),
                    text,
                    words: Vec::new(),
                    background: None,
                    alignment: Some("start".to_string()),
                    romanization: None,
            translation: None,
                });
            }
            continue;
        }
        let line_end = rows
            .get(i + 1)
            .map(|r| r.time_ms)
            .unwrap_or_else(|| row.words.last().map(|w| w.0 + 800).unwrap_or(row.time_ms + 800));
        let mut runs: Vec<TimedRun> = row
            .words
            .iter()
            .enumerate()
            .map(|(idx, (ws, txt))| {
                let we = row.words.get(idx + 1).map(|n| n.0).unwrap_or(line_end);
                TimedRun {
                    start_ms: *ws,
                    end_ms: we,
                    text: txt.clone(),
                }
            })
            .collect();
        if runs.last().map(|r| r.text.trim().is_empty()).unwrap_or(false) {
            runs.pop();
        }
        let words = words_from_runs(&runs);
        if words.is_empty() {
            continue;
        }
        lines.push(LyricLine {
            time_ms: row.time_ms.min(words[0].start_ms),
            end_ms: words.last().map(|w| w.end_ms),
            text: words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
            words,
            background: None,
            alignment: Some("start".to_string()),
            romanization: None,
            translation: None,
        });
    }
    lines
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in lrc.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let matches: Vec<regex::Captures> = STAMP_ANY_RE.captures_iter(trimmed).collect();
        if matches.is_empty() {
            continue;
        }
        let mut leading = vec![&matches[0]];
        for m in matches.iter().skip(1) {
            let prev_end = leading.last().unwrap().get(0).unwrap().end();
            let curr_start = m.get(0).unwrap().start();
            if trimmed[prev_end..curr_start].trim().is_empty() {
                leading.push(m);
            } else {
                break;
            }
        }
        let last_end = leading.last().unwrap().get(0).unwrap().end();
        let body = PREFIX_CLEAN.replace(&trimmed[last_end..], "").into_owned();
        let text = decode_entities(&WORD_TAG_STRIP.replace_all(&body, ""))
            .trim()
            .to_string();
        if text.is_empty() {
            continue;
        }
        for st in leading {
            lines.push(LyricLine {
                time_ms: lrc_stamp_ms(&st[1], &st[2], &st[3]),
                end_ms: None,
                text: text.clone(),
                words: Vec::new(),
                background: None,
                alignment: Some("start".to_string()),
                romanization: None,
            translation: None,
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

pub fn parse_plain_lyrics(content: &str) -> Vec<LyricLine> {
    if PLAIN_ERR_RE.is_match(content) {
        return Vec::new();
    }
    content
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !META_LINE_RE.is_match(l))
        .map(|text| LyricLine {
            time_ms: 0,
            end_ms: None,
            text: text.to_string(),
            words: Vec::new(),
            background: None,
            alignment: Some("start".to_string()),
            romanization: None,
            translation: None,
        })
        .collect()
}

const CONTENT_KEYS: &[&str] = &[
    "ttml",
    "ttmlContent",
    "lyrics",
    "lrc",
    "content",
    "text",
    "plainLyrics",
    "syncedLyrics",
    "line",
    "lines",
    "lyric",
    "data",
    "result",
    "response",
];

fn extract_json_text(val: &Value) -> Option<String> {
    match val {
        Value::Null | Value::Bool(_) | Value::Number(_) => None,
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if let Ok(nested) = serde_json::from_str::<Value>(trimmed) {
                    return extract_json_text(&nested);
                }
            }
            Some(trimmed.to_string())
        }
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().filter_map(extract_json_text).collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join("\n"))
            }
        }
        Value::Object(map) => {
            if map.get("isError").and_then(|v| v.as_bool()) == Some(true)
                || map.get("ok").and_then(|v| v.as_bool()) == Some(false)
            {
                return None;
            }
            if let Some(err) = map.get("error") {
                if !err.is_null() && err.as_bool() != Some(false) && err.as_str() != Some("") {
                    return None;
                }
            }
            for key in CONTENT_KEYS {
                if let Some(v) = map.get(*key) {
                    if let Some(found) = extract_json_text(v) {
                        return Some(found);
                    }
                }
            }
            None
        }
    }
}

pub fn parse_provider_lyrics(raw: &str) -> Option<(Vec<LyricLine>, String, String)> {
    let mut value = raw.trim_start_matches('\u{FEFF}').trim().to_string();
    if value.is_empty() {
        return None;
    }
    if value.starts_with('{') || value.starts_with('[') {
        if let Ok(parsed) = serde_json::from_str::<Value>(&value) {
            if let Some(extracted) = extract_json_text(&parsed) {
                value = extracted;
            }
        }
    }
    if value.contains("&lt;tt") {
        value = decode_entities(&value);
    }

    if TTML_TAG_RE.is_match(&value) || value.to_lowercase().contains("http://www.w3.org/ns/ttml") {
        let lines = parse_ttml(&value);
        return (!lines.is_empty()).then_some((lines, "TTML".to_string(), value));
    }

    let karaoke = parse_karaoke_lrc(&value);
    if !karaoke.is_empty() {
        return Some((karaoke, "QRC/YRC".to_string(), value));
    }

    if value.trim_start().starts_with('<') {
        return None;
    }

    let enhanced = parse_enhanced_lrc(&value);
    if !enhanced.is_empty() {
        return Some((enhanced, "Enhanced LRC".to_string(), value));
    }

    let lrc = parse_lrc(&value);
    if !lrc.is_empty() {
        return Some((lrc, "LRC".to_string(), value));
    }

    let plain = parse_plain_lyrics(&value);
    if !plain.is_empty() {
        return Some((plain, "Plain".to_string(), value));
    }

    None
}

pub fn strip_kugou_credits(lrc: &str) -> String {
    let lines: Vec<&str> = lrc
        .lines()
        .filter(|l| KUGOU_STAMPED.is_match(l.trim()))
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let head_limit = 30.min(lines.len() - 1);
    let mut head_cut = 0;
    for i in (0..=head_limit).rev() {
        if KUGOU_CREDIT.is_match(lines[i]) {
            head_cut = i + 1;
            break;
        }
    }
    let body = &lines[head_cut..];
    if body.is_empty() {
        return String::new();
    }
    let tail_limit = 30.min(body.len() - 1);
    let mut tail_cut = 0;
    for i in 0..=tail_limit {
        if KUGOU_CREDIT.is_match(body[body.len() - 1 - i]) {
            tail_cut = i + 1;
            break;
        }
    }
    body[..body.len() - tail_cut].join("\n")
}
