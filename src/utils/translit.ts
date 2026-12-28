// Shared transliteration / phonetic transcription for lyrics sub-lines
// (1:1 mirrored with src-tauri/src/translit.rs)

const HANGUL_INITIALS = [
  'g', 'kk', 'n', 'd', 'tt', 'r', 'm', 'b', 'pp', 's', 'ss', '', 'j', 'jj', 'ch', 'k', 't', 'p', 'h',
];
const HANGUL_MEDIALS = [
  'a', 'ae', 'ya', 'yae', 'eo', 'e', 'yeo', 'ye', 'o', 'wa', 'wae', 'oe', 'yo', 'u', 'wo', 'we', 'wi', 'yu', 'eu', 'ui', 'i',
];
const HANGUL_FINALS = [
  '', 'k', 'k', 'k', 'n', 'n', 'n', 't', 'l', 'l', 'l', 'l', 'l', 'l', 'l', 'l', 'm', 'p', 'p', 't', 't', 'ng', 't', 't', 'k', 't', 'p', 't',
];

function romanizeHangul(text: string): string {
  let out = '';
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0;
    if (code >= 0xac00 && code <= 0xd7a3) {
      const s = code - 0xac00;
      const ini = Math.floor(s / 588);
      const med = Math.floor((s % 588) / 28);
      const fin = s % 28;
      out += HANGUL_INITIALS[ini] + HANGUL_MEDIALS[med] + HANGUL_FINALS[fin];
    } else {
      out += ch;
    }
  }
  return out;
}

function toHiragana(ch: string): string {
  const c = ch.codePointAt(0) ?? 0;
  return c >= 0x30a1 && c <= 0x30f6 ? String.fromCodePoint(c - 0x60) : ch;
}

const KANA_DIGRAPHS: Record<string, string> = {
  きゃ: 'kya', きゅ: 'kyu', きょ: 'kyo',
  しゃ: 'sha', しゅ: 'shu', しょ: 'sho',
  ちゃ: 'cha', ちゅ: 'chu', ちょ: 'cho',
  にゃ: 'nya', にゅ: 'nyu', にょ: 'nyo',
  ひゃ: 'hya', ひゅ: 'hyu', ひょ: 'hyo',
  みゃ: 'mya', みゅ: 'myu', みょ: 'myo',
  りゃ: 'rya', りゅ: 'ryu', りょ: 'ryo',
  ぎゃ: 'gya', ぎゅ: 'gyu', ぎょ: 'gyo',
  じゃ: 'ja', じゅ: 'ju', じょ: 'jo',
  びゃ: 'bya', びゅ: 'byu', びょ: 'byo',
  ぴゃ: 'pya', ぴゅ: 'pyu', ぴょ: 'pyo',
  ふぁ: 'fa', ふぃ: 'fi', ふぇ: 'fe', ふぉ: 'fo',
  てぃ: 'ti', でぃ: 'di',
};

const KANA_SINGLE: Record<string, string> = {
  あ: 'a', い: 'i', う: 'u', え: 'e', お: 'o',
  か: 'ka', き: 'ki', く: 'ku', け: 'ke', こ: 'ko',
  さ: 'sa', し: 'shi', す: 'su', せ: 'se', そ: 'so',
  た: 'ta', ち: 'chi', つ: 'tsu', て: 'te', と: 'to',
  な: 'na', に: 'ni', ぬ: 'nu', ね: 'ne', の: 'no',
  は: 'ha', ひ: 'hi', ふ: 'fu', へ: 'he', ほ: 'ho',
  ま: 'ma', み: 'mi', む: 'mu', め: 'me', も: 'mo',
  や: 'ya', ゆ: 'yu', よ: 'yo',
  ら: 'ra', り: 'ri', る: 'ru', れ: 're', ろ: 'ro',
  わ: 'wa', を: 'wo', ん: 'n',
  が: 'ga', ぎ: 'gi', ぐ: 'gu', げ: 'ge', ご: 'go',
  ざ: 'za', じ: 'ji', ず: 'zu', ぜ: 'ze', ぞ: 'zo',
  だ: 'da', ぢ: 'ji', づ: 'zu', で: 'de', ど: 'do',
  ば: 'ba', び: 'bi', ぶ: 'bu', べ: 'be', ぼ: 'bo',
  ぱ: 'pa', ぴ: 'pi', ぷ: 'pu', ぺ: 'pe', ぽ: 'po',
  ぁ: 'a', ぃ: 'i', ぅ: 'u', ぇ: 'e', ぉ: 'o',
  ゃ: 'ya', ゅ: 'yu', ょ: 'yo',
};

function romanizeKana(text: string): string {
  const chars = [...text];
  let out = '';
  let i = 0;
  let geminate = false;
  while (i < chars.length) {
    const ch = chars[i];
    const h = toHiragana(ch);
    if (h === 'っ') {
      geminate = true;
      i++;
      continue;
    }
    if (ch === 'ー') {
      const last = out[out.length - 1];
      if (last && 'aiueo'.includes(last)) out += last;
      i++;
      continue;
    }
    let rom: string | undefined;
    if (i + 1 < chars.length) {
      const d = KANA_DIGRAPHS[h + toHiragana(chars[i + 1])];
      if (d) {
        rom = d;
        i += 2;
      }
    }
    if (!rom) {
      const s = KANA_SINGLE[h];
      if (s) {
        rom = s;
        i++;
      }
    }
    if (rom) {
      if (geminate) {
        out += rom.startsWith('ch') ? 't' : rom[0];
        geminate = false;
      }
      out += rom;
    } else {
      geminate = false;
      out += ch;
      i++;
    }
  }
  return out;
}

const CYR_MAP: Record<string, string> = {
  а: 'a', б: 'b', в: 'v', г: 'g', д: 'd', е: 'e', ё: 'yo', ж: 'zh', з: 'z',
  и: 'i', й: 'y', к: 'k', л: 'l', м: 'm', н: 'n', о: 'o', п: 'p', р: 'r',
  с: 's', т: 't', у: 'u', ф: 'f', х: 'kh', ц: 'ts', ч: 'ch', ш: 'sh',
  щ: 'shch', ъ: '', ы: 'y', ь: '', э: 'e', ю: 'yu', я: 'ya',
  і: 'i', ї: 'yi', є: 'ye', ґ: 'g',
  ә: 'a', ғ: 'gh', қ: 'q', ң: 'ng', ө: 'o', ұ: 'u', ү: 'u', һ: 'h',
};

function transliterateCyrillicToLatin(text: string): string {
  let out = '';
  for (const ch of text) {
    const lower = ch.toLowerCase();
    const mapped = CYR_MAP[lower];
    if (mapped === undefined) {
      out += ch;
      continue;
    }
    if (ch !== lower && mapped.length > 0) {
      out += mapped[0].toUpperCase() + mapped.slice(1);
    } else {
      out += mapped;
    }
  }
  return out;
}

function phoneticEnglishWordToCyrillic(word: string): string {
  const lower = word.toLowerCase();
  if (!lower) return '';
  const isCap = word[0] !== word[0].toLowerCase();
  let out = '';
  const n = lower.length;
  let i = 0;

  const at = (pat: string) => lower.startsWith(pat, i);

  while (i < n) {
    if (at('tion')) { out += 'шн'; i += 4; }
    else if (at('sion')) { out += 'жн'; i += 4; }
    else if (at('eigh')) { out += 'эй'; i += 4; }
    else if (at('ough')) { out += 'оу'; i += 4; }
    else if (at('igh')) { out += 'ай'; i += 3; }
    else if (at('tch')) { out += 'ч'; i += 3; }
    else if (at('dge')) { out += 'дж'; i += 3; }
    else if (at('sh')) { out += 'ш'; i += 2; }
    else if (at('ch')) { out += 'ч'; i += 2; }
    else if (at('th')) {
      out += i === 0 && (lower.startsWith('the') || lower.startsWith('thi') || lower.startsWith('tha') || lower.startsWith('tho')) ? 'з' : 'т';
      i += 2;
    }
    else if (at('ph')) { out += 'ф'; i += 2; }
    else if (at('wh')) { out += 'у'; i += 2; }
    else if (at('ck')) { out += 'к'; i += 2; }
    else if (at('qu')) { out += 'кв'; i += 2; }
    else if (at('kn') && i === 0) { out += 'н'; i += 2; }
    else if (at('wr') && i === 0) { out += 'р'; i += 2; }
    else if (at('gh')) { i += 2; }
    else if (at('ng')) { out += 'нг'; i += 2; }
    else if (at('ee') || at('ea')) { out += 'и'; i += 2; }
    else if (at('oo')) { out += 'у'; i += 2; }
    else if (at('ai') || at('ay')) { out += 'эй'; i += 2; }
    else if (at('au') || at('aw')) { out += 'о'; i += 2; }
    else if (at('oi') || at('oy')) { out += 'ой'; i += 2; }
    else if (at('ou') || at('ow')) { out += 'ау'; i += 2; }
    else {
      const c = lower[i];
      const next = lower[i + 1];
      switch (c) {
        case 'a': out += 'э'; break;
        case 'b': out += 'б'; break;
        case 'c': out += next && 'eiy'.includes(next) ? 'с' : 'к'; break;
        case 'd': out += 'д'; break;
        case 'e': if (!(i + 1 === n && n >= 4)) out += 'е'; break;
        case 'f': out += 'ф'; break;
        case 'g': out += next && 'eiy'.includes(next) ? 'дж' : 'г'; break;
        case 'h': out += 'х'; break;
        case 'i': out += i === 0 && n === 1 ? 'ай' : 'и'; break;
        case 'j': out += 'дж'; break;
        case 'k': out += 'к'; break;
        case 'l': out += 'л'; break;
        case 'm': out += 'м'; break;
        case 'n': out += 'н'; break;
        case 'o': out += 'о'; break;
        case 'p': out += 'п'; break;
        case 'q': out += 'к'; break;
        case 'r': out += 'р'; break;
        case 's': out += 'с'; break;
        case 't': out += 'т'; break;
        case 'u': out += 'а'; break;
        case 'v': out += 'в'; break;
        case 'w': out += 'в'; break;
        case 'x': out += 'кс'; break;
        case 'y': out += i === 0 ? 'й' : 'и'; break;
        case 'z': out += 'з'; break;
        default: out += c;
      }
      i++;
    }
  }

  return isCap && out.length > 0 ? out[0].toUpperCase() + out.slice(1) : out;
}

function transliterateLatinToCyrillic(text: string): string {
  return text.replace(/[A-Za-z]+/g, (w) => phoneticEnglishWordToCyrillic(w));
}

export function buildTranscription(text: string, nativeRomanization?: string | null): string | null {
  const nat = nativeRomanization?.trim();
  if (nat) return nat;
  const trimmed = text.trim();
  if (!trimmed) return null;

  if (/[\uAC00-\uD7A3]/.test(trimmed)) {
    const r = romanizeHangul(trimmed);
    return r && r !== trimmed ? r : null;
  }
  if (/[\u3040-\u30FF]/.test(trimmed)) {
    const r = romanizeKana(trimmed);
    return r && r !== trimmed ? r : null;
  }
  if (/[\u0400-\u04FF]/.test(trimmed)) {
    const r = transliterateCyrillicToLatin(trimmed);
    return r && r !== trimmed ? r : null;
  }
  if (/[A-Za-z]/.test(trimmed)) {
    const r = transliterateLatinToCyrillic(trimmed);
    return r && r !== trimmed ? r : null;
  }
  return null;
}
