// Shared transliteration / phonetic transcription for lyrics sub-lines
// (1:1 mirrored in src/utils/translit.ts)

const HANGUL_INITIALS: &[&str] = &[
    "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h",
];
const HANGUL_MEDIALS: &[&str] = &[
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i",
];
const HANGUL_FINALS: &[&str] = &[
    "", "k", "k", "k", "n", "n", "n", "t", "l", "l", "l", "l", "l", "l", "l", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
];

fn romanize_hangul(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        let code = ch as u32;
        if (0xAC00..=0xD7A3).contains(&code) {
            let s = code - 0xAC00;
            let ini = (s / 588) as usize;
            let med = ((s % 588) / 28) as usize;
            let fin = (s % 28) as usize;
            out.push_str(HANGUL_INITIALS[ini]);
            out.push_str(HANGUL_MEDIALS[med]);
            out.push_str(HANGUL_FINALS[fin]);
        } else {
            out.push(ch);
        }
    }
    out
}

fn to_hiragana(ch: char) -> char {
    let c = ch as u32;
    if (0x30A1..=0x30F6).contains(&c) {
        char::from_u32(c - 0x60).unwrap_or(ch)
    } else {
        ch
    }
}

fn kana_digraph(a: char, b: char) -> Option<&'static str> {
    match (a, b) {
        ('き', 'ゃ') => Some("kya"), ('き', 'ゅ') => Some("kyu"), ('き', 'ょ') => Some("kyo"),
        ('し', 'ゃ') => Some("sha"), ('し', 'ゅ') => Some("shu"), ('し', 'ょ') => Some("sho"),
        ('ち', 'ゃ') => Some("cha"), ('ち', 'ゅ') => Some("chu"), ('ち', 'ょ') => Some("cho"),
        ('に', 'ゃ') => Some("nya"), ('に', 'ゅ') => Some("nyu"), ('に', 'ょ') => Some("nyo"),
        ('ひ', 'ゃ') => Some("hya"), ('ひ', 'ゅ') => Some("hyu"), ('ひ', 'ょ') => Some("hyo"),
        ('み', 'ゃ') => Some("mya"), ('み', 'ゅ') => Some("myu"), ('み', 'ょ') => Some("myo"),
        ('り', 'ゃ') => Some("rya"), ('り', 'ゅ') => Some("ryu"), ('り', 'ょ') => Some("ryo"),
        ('ぎ', 'ゃ') => Some("gya"), ('ぎ', 'ゅ') => Some("gyu"), ('ぎ', 'ょ') => Some("gyo"),
        ('じ', 'ゃ') => Some("ja"),  ('じ', 'ゅ') => Some("ju"),  ('じ', 'ょ') => Some("jo"),
        ('び', 'ゃ') => Some("bya"), ('び', 'ゅ') => Some("byu"), ('び', 'ょ') => Some("byo"),
        ('ぴ', 'ゃ') => Some("pya"), ('ぴ', 'ゅ') => Some("pyu"), ('ぴ', 'ょ') => Some("pyo"),
        ('ふ', 'ぁ') => Some("fa"),  ('ふ', 'ぃ') => Some("fi"),  ('ふ', 'ぇ') => Some("fe"), ('ふ', 'ぉ') => Some("fo"),
        ('て', 'ぃ') => Some("ti"),  ('で', 'ぃ') => Some("di"),
        _ => None,
    }
}

fn kana_single(a: char) -> Option<&'static str> {
    Some(match a {
        'あ' => "a", 'い' => "i", 'う' => "u", 'え' => "e", 'お' => "o",
        'か' => "ka", 'き' => "ki", 'く' => "ku", 'け' => "ke", 'こ' => "ko",
        'さ' => "sa", 'し' => "shi", 'す' => "su", 'せ' => "se", 'そ' => "so",
        'た' => "ta", 'ち' => "chi", 'つ' => "tsu", 'て' => "te", 'と' => "to",
        'な' => "na", 'に' => "ni", 'ぬ' => "nu", 'ね' => "ne", 'の' => "no",
        'は' => "ha", 'ひ' => "hi", 'ふ' => "fu", 'へ' => "he", 'ほ' => "ho",
        'ま' => "ma", 'み' => "mi", 'む' => "mu", 'め' => "me", 'も' => "mo",
        'や' => "ya", 'ゆ' => "yu", 'よ' => "yo",
        'ら' => "ra", 'り' => "ri", 'る' => "ru", 'れ' => "re", 'ろ' => "ro",
        'わ' => "wa", 'を' => "wo", 'ん' => "n",
        'が' => "ga", 'ぎ' => "gi", 'ぐ' => "gu", 'げ' => "ge", 'ご' => "go",
        'ざ' => "za", 'じ' => "ji", 'ず' => "zu", 'ぜ' => "ze", 'ぞ' => "zo",
        'だ' => "da", 'ぢ' => "ji", 'づ' => "zu", 'で' => "de", 'ど' => "do",
        'ば' => "ba", 'び' => "bi", 'ぶ' => "bu", 'べ' => "be", 'ぼ' => "bo",
        'ぱ' => "pa", 'ぴ' => "pi", 'ぷ' => "pu", 'ぺ' => "pe", 'ぽ' => "po",
        'ぁ' => "a", 'ぃ' => "i", 'ぅ' => "u", 'ぇ' => "e", 'ぉ' => "o",
        'ゃ' => "ya", 'ゅ' => "yu", 'ょ' => "yo",
        _ => return None,
    })
}

fn romanize_kana(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() * 2);
    let mut i = 0;
    let mut geminate = false;
    while i < chars.len() {
        let ch = chars[i];
        let h = to_hiragana(ch);
        if h == 'っ' {
            geminate = true;
            i += 1;
            continue;
        }
        if ch == 'ー' {
            if let Some(last) = out.chars().last() {
                if matches!(last, 'a' | 'i' | 'u' | 'e' | 'o') {
                    out.push(last);
                }
            }
            i += 1;
            continue;
        }
        let mut rom: Option<&str> = None;
        if i + 1 < chars.len() {
            if let Some(d) = kana_digraph(h, to_hiragana(chars[i + 1])) {
                rom = Some(d);
                i += 2;
            }
        }
        if rom.is_none() {
            if let Some(s) = kana_single(h) {
                rom = Some(s);
                i += 1;
            }
        }
        if let Some(r) = rom {
            if geminate {
                if let Some(fc) = r.chars().next() {
                    out.push(if r.starts_with("ch") { 't' } else { fc });
                }
                geminate = false;
            }
            out.push_str(r);
        } else {
            geminate = false;
            out.push(ch);
            i += 1;
        }
    }
    out
}

fn transliterate_cyrillic_to_latin(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let is_upper = ch.is_uppercase();
        let mapped = match lower {
            'а' => "a", 'б' => "b", 'в' => "v", 'г' => "g", 'д' => "d",
            'е' => "e", 'ё' => "yo", 'ж' => "zh", 'з' => "z", 'и' => "i",
            'й' => "y", 'к' => "k", 'л' => "l", 'м' => "m", 'н' => "n",
            'о' => "o", 'п' => "p", 'р' => "r", 'с' => "s", 'т' => "t",
            'у' => "u", 'ф' => "f", 'х' => "kh", 'ц' => "ts", 'ч' => "ch",
            'ш' => "sh", 'щ' => "shch", 'ъ' => "", 'ы' => "y", 'ь' => "",
            'э' => "e", 'ю' => "yu", 'я' => "ya",
            'і' => "i", 'ї' => "yi", 'є' => "ye", 'ґ' => "g",
            'ә' => "a", 'ғ' => "gh", 'қ' => "q", 'ң' => "ng", 'ө' => "o", 'ұ' => "u", 'ү' => "u", 'һ' => "h",
            _ => {
                out.push(ch);
                continue;
            }
        };
        if is_upper && !mapped.is_empty() {
            let mut cs = mapped.chars();
            if let Some(first) = cs.next() {
                for uc in first.to_uppercase() {
                    out.push(uc);
                }
                out.push_str(cs.as_str());
            }
        } else {
            out.push_str(mapped);
        }
    }
    out
}

fn phonetic_english_word_to_cyrillic(word: &str) -> String {
    let lower: Vec<char> = word.to_lowercase().chars().collect();
    if lower.is_empty() {
        return String::new();
    }
    let is_cap = word.chars().next().is_some_and(|c| c.is_uppercase());
    let mut out = String::new();
    let n = lower.len();
    let mut i = 0;

    let starts_at = |idx: usize, pat: &str| -> bool {
        let pc: Vec<char> = pat.chars().collect();
        idx + pc.len() <= n && lower[idx..idx + pc.len()] == pc[..]
    };

    while i < n {
        if starts_at(i, "tion") {
            out.push_str("шн");
            i += 4;
        } else if starts_at(i, "sion") {
            out.push_str("жн");
            i += 4;
        } else if starts_at(i, "eigh") {
            out.push_str("эй");
            i += 4;
        } else if starts_at(i, "ough") {
            out.push_str("оу");
            i += 4;
        } else if starts_at(i, "igh") {
            out.push_str("ай");
            i += 3;
        } else if starts_at(i, "tch") {
            out.push_str("ч");
            i += 3;
        } else if starts_at(i, "dge") {
            out.push_str("дж");
            i += 3;
        } else if starts_at(i, "sh") {
            out.push('ш');
            i += 2;
        } else if starts_at(i, "ch") {
            out.push('ч');
            i += 2;
        } else if starts_at(i, "th") {
            out.push(if i == 0 && (starts_at(0, "the") || starts_at(0, "thi") || starts_at(0, "tha") || starts_at(0, "tho")) { 'з' } else { 'т' });
            i += 2;
        } else if starts_at(i, "ph") {
            out.push('ф');
            i += 2;
        } else if starts_at(i, "wh") {
            out.push('у');
            i += 2;
        } else if starts_at(i, "ck") {
            out.push('к');
            i += 2;
        } else if starts_at(i, "qu") {
            out.push_str("кв");
            i += 2;
        } else if starts_at(i, "kn") && i == 0 {
            out.push('н');
            i += 2;
        } else if starts_at(i, "wr") && i == 0 {
            out.push('р');
            i += 2;
        } else if starts_at(i, "gh") {
            i += 2;
        } else if starts_at(i, "ng") {
            out.push_str("нг");
            i += 2;
        } else if starts_at(i, "ee") || starts_at(i, "ea") {
            out.push('и');
            i += 2;
        } else if starts_at(i, "oo") {
            out.push('у');
            i += 2;
        } else if starts_at(i, "ai") || starts_at(i, "ay") {
            out.push_str("эй");
            i += 2;
        } else if starts_at(i, "au") || starts_at(i, "aw") {
            out.push('о');
            i += 2;
        } else if starts_at(i, "oi") || starts_at(i, "oy") {
            out.push_str("ой");
            i += 2;
        } else if starts_at(i, "ou") || starts_at(i, "ow") {
            out.push_str("ау");
            i += 2;
        } else {
            let c = lower[i];
            let next = lower.get(i + 1).copied();
            match c {
                'a' => out.push('э'),
                'b' => out.push('б'),
                'c' => out.push(if matches!(next, Some('e' | 'i' | 'y')) { 'с' } else { 'к' }),
                'd' => out.push('д'),
                'e' => {
                    // Silent trailing 'e' on longer words
                    if !(i + 1 == n && n >= 4) {
                        out.push('е');
                    }
                }
                'f' => out.push('ф'),
                'g' => out.push_str(if matches!(next, Some('e' | 'i' | 'y')) { "дж" } else { "г" }),
                'h' => out.push('х'),
                'i' => out.push(if i == 0 && n == 1 { 'а' } else { 'и' }),
                'j' => out.push_str("дж"),
                'k' => out.push('к'),
                'l' => out.push('л'),
                'm' => out.push('м'),
                'n' => out.push('н'),
                'o' => out.push('о'),
                'p' => out.push('п'),
                'q' => out.push('к'),
                'r' => out.push('р'),
                's' => out.push('с'),
                't' => out.push('т'),
                'u' => out.push('а'),
                'v' => out.push('в'),
                'w' => out.push('в'),
                'x' => out.push_str("кс"),
                'y' => out.push(if i == 0 { 'й' } else { 'и' }),
                'z' => out.push('з'),
                other => out.push(other),
            }
            if c == 'i' && i == 0 && n == 1 {
                out.push('й');
            }
            i += 1;
        }
    }

    if is_cap {
        let mut cs = out.chars();
        if let Some(first) = cs.next() {
            return format!("{}{}", first.to_uppercase(), cs.as_str());
        }
    }
    out
}

fn transliterate_latin_to_cyrillic(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut cur_word = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            cur_word.push(ch);
        } else {
            if !cur_word.is_empty() {
                out.push_str(&phonetic_english_word_to_cyrillic(&cur_word));
                cur_word.clear();
            }
            out.push(ch);
        }
    }
    if !cur_word.is_empty() {
        out.push_str(&phonetic_english_word_to_cyrillic(&cur_word));
    }
    out
}

pub fn build_transcription(text: &str, native_romanization: Option<&str>) -> Option<String> {
    if let Some(nat) = native_romanization.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(nat.to_string());
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    let has_hangul = trimmed.chars().any(|c| (0xAC00..=0xD7A3).contains(&(c as u32)));
    if has_hangul {
        let r = romanize_hangul(trimmed);
        return (!r.is_empty() && r != trimmed).then_some(r);
    }

    let has_kana = trimmed.chars().any(|c| (0x3040..=0x30FF).contains(&(c as u32)));
    if has_kana {
        let r = romanize_kana(trimmed);
        return (!r.is_empty() && r != trimmed).then_some(r);
    }

    let has_cyrillic = trimmed.chars().any(|c| (0x0400..=0x04FF).contains(&(c as u32)));
    if has_cyrillic {
        let r = transliterate_cyrillic_to_latin(trimmed);
        return (!r.is_empty() && r != trimmed).then_some(r);
    }

    let has_latin = trimmed.chars().any(|c| c.is_ascii_alphabetic());
    if has_latin {
        let r = transliterate_latin_to_cyrillic(trimmed);
        return (!r.is_empty() && r != trimmed).then_some(r);
    }

    None
}
