import type { AnimationConfig, BackgroundType, LyricLine } from '../types';
import { buildTranscription } from './translit';

// ============================================================================
// Exact CSS cubic-bezier solver (1:1 TesifyV2 + Rust renderer.rs)
// ============================================================================
export function createBezier(x1: number, y1: number, x2: number, y2: number) {
  const sample = (a1: number, a2: number, t: number) =>
    (((1 - 3 * a2 + 3 * a1) * t + (3 * a2 - 6 * a1)) * t + 3 * a1) * t;
  const deriv = (a1: number, a2: number, t: number) =>
    (3 * (1 - 3 * a2 + 3 * a1) * t + 2 * (3 * a2 - 6 * a1)) * t + 3 * a1;
  return (x: number): number => {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    let t = x;
    for (let i = 0; i < 6; i++) {
      const err = sample(x1, x2, t) - x;
      if (Math.abs(err) < 1e-6) break;
      const d = deriv(x1, x2, t);
      if (Math.abs(d) < 1e-6) break;
      t = Math.max(0, Math.min(1, t - err / d));
    }
    return Math.max(0, Math.min(1, sample(y1, y2, t)));
  };
}

export const EASE_DRAWER = createBezier(0.32, 0.72, 0, 1);
export const EASE_OUT = createBezier(0.23, 1, 0.32, 1);
export const EASE_IN_OUT = createBezier(0.77, 0, 0.175, 1);
export const EASE = createBezier(0.25, 0.1, 0.25, 1);

export function alternatePhase(tSec: number, periodSec: number, reverse: boolean): number {
  const cyc = ((tSec / periodSec) % 2 + 2) % 2;
  const raw = cyc <= 1 ? cyc : 2 - cyc;
  return EASE_IN_OUT(reverse ? 1 - raw : raw);
}

export function rowStaggerDelayMs(index: number, lead: number, staggerMs: number): number {
  return Math.min(5, Math.max(0, index - lead)) * staggerMs;
}

export function formatClockSec(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${m}:${String(rem).padStart(2, '0')}`;
}

export function hexToRgba(hex: string, alpha: number): string {
  const s = hex.trim().replace(/^#/, '');
  let r = 255;
  let g = 255;
  let b = 255;
  if (s.length === 6) {
    r = parseInt(s.slice(0, 2), 16) || 255;
    g = parseInt(s.slice(2, 4), 16) || 255;
    b = parseInt(s.slice(4, 6), 16) || 255;
  } else if (s.length === 3) {
    r = (parseInt(s[0], 16) || 15) * 17;
    g = (parseInt(s[1], 16) || 15) * 17;
    b = (parseInt(s[2], 16) || 15) * 17;
  }
  return `rgba(${r},${g},${b},${Math.max(0, Math.min(1, alpha)).toFixed(3)})`;
}

export interface CueWord {
  text: string;
  startS: number;
  endS: number;
}

export type LetterKind = 'main' | 'bg' | 'roman' | 'translation';

export interface Cue {
  startS: number;
  endS: number;
  isCountdown: boolean;
  text: string;
  words: CueWord[];
  bgWords: CueWord[];
  romanization: string | null;
  translation: string | null;
  isDuetRight: boolean;
}

export interface LayoutLetter {
  ch: string;
  x: number;
  y: number;
  letterIdx: number;
  wordLetterCount: number;
  wordStartS: number;
  wordEndS: number;
  kind: LetterKind;
}

export interface LayoutRow {
  offsetTop: number;
  height: number;
  isCountdown: boolean;
  isDuetRight: boolean;
  originRatioX: number;
  startS: number;
  endS: number;
  letters: LayoutLetter[];
}

export interface LayoutCache {
  previewW: number;
  previewH: number;
  isPortrait: boolean;
  scaleFactor: number;
  pxSize: number;
  fontStr: string;
  bgPxSize: number;
  bgFontStr: string;
  romanPxSize: number;
  romanFontStr: string;
  leftColX: number;
  leftColW: number;
  lyricsX: number;
  lyricsW: number;
  resolvedAlign: 'left' | 'center' | 'right';
  firstLyricT: number;
  lastLyricEndT: number;
  cues: Cue[];
  rows: LayoutRow[];
}

export interface RowHitBox {
  rowIdx: number;
  startS: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

interface RowSpriteCache {
  pad: number;
  sharpInactive: HTMLCanvasElement;
  sharpActiveLine: HTMLCanvasElement | null;
  blurLevels: Map<number, HTMLCanvasElement>;
}

interface GlowGlyphSprite {
  canvas: HTMLCanvasElement;
  padX: number;
  padY: number;
}

export interface TesifyRenderCache {
  // Low-res orbit background cache (visually identical on 60px blurred orbits, 100x faster!)
  orbitW: number;
  orbitH: number;
  orbitBase: HTMLCanvasElement | null;
  orbitShade: HTMLCanvasElement | null;
  orbitWork: HTMLCanvasElement | null;
  lastOrbitTSec: number;
  lastOrbitTex: HTMLCanvasElement | null;

  // Static background cache (gradient / image with blur+dim)
  bgStaticKey: string;
  bgStaticCanvas: HTMLCanvasElement | null;

  // Cover + shadow + title + artist baked sprite
  metaKey: string;
  metaCanvas: HTMLCanvasElement | null;
  metaDrawX: number;
  metaDrawY: number;
  metaPivotX: number;
  metaPivotY: number;
  metaPortraitTopClip: number;

  // Per-row sprites + pre-blurred mip buckets
  rowStyleKey: string;
  rowLayoutRef: LayoutCache | null;
  rowSprites: Map<number, RowSpriteCache>;

  // Per-character glow glyph cache for active row (zero shadowBlur during RAF!)
  glowKey: string;
  glowGlyphs: Map<string, GlowGlyphSprite>;
}

export function createTesifyRenderCache(): TesifyRenderCache {
  return {
    orbitW: 0,
    orbitH: 0,
    orbitBase: null,
    orbitShade: null,
    orbitWork: null,
    lastOrbitTSec: -999,
    lastOrbitTex: null,
    bgStaticKey: '',
    bgStaticCanvas: null,
    metaKey: '',
    metaCanvas: null,
    metaDrawX: 0,
    metaDrawY: 0,
    metaPivotX: 0,
    metaPivotY: 0,
    metaPortraitTopClip: 0,
    rowStyleKey: '',
    rowLayoutRef: null,
    rowSprites: new Map(),
    glowKey: '',
    glowGlyphs: new Map(),
  };
}

const DEFAULT_CACHE = createTesifyRenderCache();

function buildLineWords(line: LyricLine, nextStartS: number): CueWord[] {
  const startS = line.timeMs / 1000;
  const words: CueWord[] = [];
  if (line.words.length > 0) {
    for (let wi = 0; wi < line.words.length; wi++) {
      const w = line.words[wi];
      const ws = w.startMs / 1000;
      const wExpEnd = w.endMs / 1000;
      const nextWs = line.words[wi + 1] ? line.words[wi + 1].startMs / 1000 : null;
      let we: number;
      if (nextWs !== null) {
        if (nextWs > ws + 0.04 && (wExpEnd <= ws + 0.06 || nextWs >= wExpEnd - 0.02)) {
          const delta = nextWs - ws;
          we = delta <= 3.2 ? ws + delta : wExpEnd > ws + 0.05 ? wExpEnd : ws + 1.5;
        } else if (wExpEnd > ws + 0.06) {
          we = wExpEnd;
        } else {
          we = ws + 0.5;
        }
      } else if (wExpEnd > ws + 0.06) {
        we = wExpEnd;
      } else {
        we = ws + Math.max(0.18, Math.min(2.6, nextStartS - ws));
      }
      words.push({ text: w.text, startS: ws, endS: Math.max(ws + 0.04, we) });
    }
  } else {
    const explicitEndS = line.endMs && line.endMs / 1000 > startS ? line.endMs / 1000 : null;
    const spanEnd = explicitEndS ?? nextStartS;
    const span = Math.max(0.3, spanEnd - startS) * 0.92;
    const rawWords = line.text.trim().split(/\s+/).filter(Boolean);
    const totalChars = Math.max(1, rawWords.reduce((a, w) => a + [...w].length, 0));
    let cursor = 0;
    for (const rw of rawWords) {
      const len = Math.max(1, [...rw].length);
      const ws = startS + (span * cursor) / totalChars;
      const we = startS + (span * (cursor + len)) / totalChars;
      words.push({ text: rw, startS: ws, endS: Math.max(ws + 0.04, we) });
      cursor += len;
    }
  }
  return words;
}

function isOpenParen(ch: string): boolean {
  return ch === '(' || ch === '（';
}

function isCloseParen(ch: string): boolean {
  return ch === ')' || ch === '）';
}

function isOrphanPunct(s: string): boolean {
  if (!s) return false;
  return /^[.,!?;:~…—–-]+$/.test(s);
}

function stripOuterParensFromBg(words: CueWord[]) {
  if (words.length === 0) return;
  const first = words[0].text.trim();
  const last = words[words.length - 1].text.trim();
  if (first && last && isOpenParen(first[0]) && isCloseParen(last[last.length - 1])) {
    words[0].text = first.slice(1).trim();
    const curLast = words[words.length - 1].text;
    words[words.length - 1].text = curLast.slice(0, -1).trim();
  }
  for (let i = words.length - 1; i >= 0; i--) {
    if (!words[i].text.trim()) words.splice(i, 1);
  }
}

function splitParenthesizedWords(words: CueWord[]): [CueWord[], CueWord[]] {
  const flat: string[] = [];
  for (const w of words) {
    for (const ch of [...w.text]) flat.push(ch);
  }
  if (!flat.some(isOpenParen) || !flat.some(isCloseParen)) {
    return [words, []];
  }

  const n = flat.length;
  const inBg = new Array<boolean>(n).fill(false);
  const strip = new Array<boolean>(n).fill(false);
  const stack: number[] = [];

  for (let i = 0; i < n; i++) {
    if (isOpenParen(flat[i])) {
      stack.push(i);
    } else if (isCloseParen(flat[i]) && stack.length > 0) {
      const openIdx = stack.pop()!;
      if (stack.length === 0) {
        let hasContent = false;
        for (let k = openIdx + 1; k < i; k++) {
          if (flat[k].trim()) {
            hasContent = true;
            break;
          }
        }
        if (hasContent) {
          strip[openIdx] = true;
          strip[i] = true;
          for (let k = openIdx + 1; k < i; k++) inBg[k] = true;
        }
      }
    }
  }

  if (!inBg.some(Boolean)) return [words, []];

  const mainOut: CueWord[] = [];
  const bgOut: CueWord[] = [];
  let cursor = 0;

  for (const w of words) {
    const chars = [...w.text];
    const runs: Array<{ bg: boolean; text: string }> = [];
    for (let i = 0; i < chars.length; i++) {
      const gidx = cursor + i;
      if (strip[gidx]) continue;
      const bg = inBg[gidx];
      const last = runs[runs.length - 1];
      if (last && last.bg === bg) {
        last.text += chars[i];
      } else {
        runs.push({ bg, text: chars[i] });
      }
    }
    cursor += chars.length;

    if (runs.length === 2 && runs[0].bg && !runs[1].bg && isOrphanPunct(runs[1].text.trim())) {
      runs[0].text += runs[1].text;
      runs.pop();
    }

    const cleaned = runs
      .map((r) => ({ bg: r.bg, text: r.text.trim() }))
      .filter((r) => r.text.length > 0);
    if (cleaned.length === 0) continue;

    if (cleaned.length === 1) {
      const cw: CueWord = { text: cleaned[0].text, startS: w.startS, endS: w.endS };
      if (cleaned[0].bg) bgOut.push(cw);
      else mainOut.push(cw);
    } else {
      const span = Math.max(0.04, w.endS - w.startS);
      const sumLen = Math.max(1, cleaned.reduce((a, r) => a + [...r.text].length, 0));
      let acc = 0;
      for (const r of cleaned) {
        const len = Math.max(1, [...r.text].length);
        const rs = w.startS + (span * acc) / sumLen;
        const re = w.startS + (span * (acc + len)) / sumLen;
        const cw: CueWord = { text: r.text, startS: rs, endS: Math.max(rs + 0.04, re) };
        if (r.bg) bgOut.push(cw);
        else mainOut.push(cw);
        acc += len;
      }
    }
  }

  if (bgOut.length === 0) return [words, []];
  return [mainOut, bgOut];
}

export function buildLyricCues(
  lines: LyricLine[],
  offsetS: number,
  splitBgVocals: boolean,
  duetAlignment: boolean,
  showRomanization: boolean,
  showTranslation: boolean,
  suppressInitialCountdown: boolean,
): Cue[] {
  const cues: Cue[] = [];
  let sungUntil = -offsetS;

  for (let idx = 0; idx < lines.length; idx++) {
    const line = lines[idx];
    const startS = line.timeMs / 1000;
    const nextStartS = lines[idx + 1] ? lines[idx + 1].timeMs / 1000 : startS + 4;
    const explicitEndS = line.endMs && line.endMs / 1000 > startS ? line.endMs / 1000 : null;
    const baseEndS = explicitEndS ?? Math.min(nextStartS, startS + 4);

    const rawWords = buildLineWords(line, nextStartS);
    let mainWords: CueWord[];
    let bgWords: CueWord[];
    if (splitBgVocals) {
      const [m, inlineBg] = splitParenthesizedWords(rawWords);
      mainWords = m;
      bgWords = [...inlineBg];
      if (line.background) {
        const structBg = buildLineWords(line.background, nextStartS);
        stripOuterParensFromBg(structBg);
        bgWords.push(...structBg);
      }
      bgWords.sort((a, b) => a.startS - b.startS);
    } else {
      mainWords = rawWords;
      bgWords = [];
    }

    if (splitBgVocals && mainWords.length === 0 && bgWords.length > 0 && cues.length > 0) {
      const prev = cues[cues.length - 1];
      if (!prev.isCountdown && prev.words.length > 0 && startS >= prev.startS - 0.15 && startS < prev.endS - 0.05) {
        const bgEnd = bgWords[bgWords.length - 1].endS;
        prev.bgWords = [...prev.bgWords, ...bgWords].sort((a, b) => a.startS - b.startS);
        prev.endS = Math.max(prev.endS, baseEndS, bgEnd);
        sungUntil = Math.max(sungUntil, prev.endS);
        continue;
      }
    }

    if (mainWords.length === 0 && bgWords.length === 0) continue;

    if (startS - sungUntil > 5 && !(suppressInitialCountdown && cues.length === 0)) {
      cues.push({
        startS: sungUntil,
        endS: startS,
        isCountdown: true,
        text: '',
        words: [],
        bgWords: [],
        romanization: null,
        translation: null,
        isDuetRight: false,
      });
    }

    const lastMainEnd = mainWords.length ? mainWords[mainWords.length - 1].endS : baseEndS;
    const lastBgEnd = bgWords.length ? bgWords[bgWords.length - 1].endS : baseEndS;
    const endS = Math.max(baseEndS, lastMainEnd, lastBgEnd);
    sungUntil = Math.max(sungUntil, endS);

    const isDuetRight = duetAlignment && line.alignment === 'end';
    let romanization: string | null = null;
    if (showRomanization) {
      const plain = (mainWords.length > 0 ? mainWords : bgWords).map((w) => w.text).join(' ');
      romanization = buildTranscription(plain, line.romanization);
    }
    const translation =
      showTranslation && line.translation && line.translation.trim()
        ? line.translation.trim()
        : null;

    cues.push({
      startS,
      endS,
      isCountdown: false,
      text: line.text,
      words: mainWords,
      bgWords,
      romanization,
      translation,
      isDuetRight,
    });
  }

  return cues;
}

export function activeCueAt(cues: Cue[], timeS: number): number {
  let low = 0;
  let high = cues.length - 1;
  let active = -1;
  while (low <= high) {
    const mid = (low + high) >>> 1;
    if (cues[mid].startS <= timeS) {
      active = mid;
      low = mid + 1;
    } else {
      high = mid - 1;
    }
  }
  return active;
}

function targetOpacity(i: number, active: number, isCountdown: boolean, cfg: AnimationConfig): number {
  if (isCountdown) return i === active ? 1 : 0;
  if (active < 0) return Math.max(0.25, cfg.upcomingBaseOpacity - i * 0.065);
  const dist = Math.abs(i - active);
  if (i === active) return 1;
  if (i < active) return Math.max(cfg.pastMinOpacity, 0.38 - dist * 0.045);
  return Math.max(0.25, cfg.upcomingBaseOpacity - dist * 0.065);
}

function targetBlur(i: number, active: number, isCountdown: boolean, cfg: AnimationConfig, scaleFactor: number): number {
  if (isCountdown) return 0;
  const dist = active < 0 ? i : Math.abs(i - active);
  const step = 0.65 * Math.max(0, cfg.maxLineBlurPx / 2.5);
  return Math.min(cfg.maxLineBlurPx, Math.max(0, dist - 1) * step) * scaleFactor;
}

function targetScale(i: number, active: number): number {
  return i === active ? 1 : 0.965;
}

function drawRoundedRectPath(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + r);
  ctx.lineTo(x + w, y + h - r);
  ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  ctx.lineTo(x + r, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - r);
  ctx.lineTo(x, y + r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

function wrapStaticLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxW: number,
): Array<{ line: string; width: number }> {
  const words = text.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const lines: Array<{ line: string; width: number }> = [];
  let cur = '';
  for (const w of words) {
    const cand = cur ? `${cur} ${w}` : w;
    if (!cur || ctx.measureText(cand).width <= maxW) {
      cur = cand;
    } else {
      lines.push({ line: cur, width: ctx.measureText(cur).width });
      cur = w;
      if (lines.length >= 2) break;
    }
  }
  if (cur && lines.length < 3) lines.push({ line: cur, width: ctx.measureText(cur).width });
  return lines;
}

function drawWrappedStaticText(
  ctx: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
  maxW: number,
  lineHeight: number,
  align: 'left' | 'center' | 'right',
): number {
  const lines = wrapStaticLines(ctx, text, maxW);
  let cy = y;
  for (const item of lines) {
    const dx =
      align === 'center'
        ? x + Math.max(0, (maxW - item.width) * 0.5)
        : align === 'right'
          ? x + Math.max(0, maxW - item.width)
          : x;
    ctx.fillText(item.line, dx, cy);
    cy += lineHeight;
  }
  return cy;
}

function introOutroProgress(
  tSec: number,
  firstLyricT: number,
  lastLyricEndT: number,
  enabled: boolean,
): { coverSplit: number; lyricsVis: number } {
  if (!enabled) return { coverSplit: 1, lyricsVis: 1 };
  const introDur = firstLyricT < 1.2 ? Math.max(0.55, Math.min(0.95, firstLyricT * 0.85)) : 0.95;
  const introStart = firstLyricT < 1.2 ? 0 : Math.max(0.35, firstLyricT - 1.05);
  const outroDur = 1.05;
  const outroStart = lastLyricEndT + 0.45;

  const pIntro = EASE_DRAWER(Math.max(0, Math.min(1, (tSec - introStart) / introDur)));
  const pOutro = EASE_DRAWER(Math.max(0, Math.min(1, (tSec - outroStart) / outroDur)));
  const coverSplit = pIntro * (1 - pOutro);

  const lIn = EASE_DRAWER(Math.max(0, Math.min(1, (tSec - (introStart + 0.1)) / (introDur * 0.92))));
  const lOut = EASE_DRAWER(Math.max(0, Math.min(1, (tSec - (outroStart - 0.08)) / (outroDur * 0.82))));
  return { coverSplit, lyricsVis: lIn * (1 - lOut) };
}

export function buildTesifyLayout(
  ctx: CanvasRenderingContext2D,
  previewW: number,
  previewH: number,
  lines: LyricLine[],
  config: AnimationConfig,
): LayoutCache {
  const isPortrait = previewH > previewW;
  const scaleFactor = Math.min(previewW, previewH) / 1080;
  const hasMeta = config.showCover || config.showTitle || config.showArtist;
  const resolvedAlign = config.textAlign;

  let leftColX = 0;
  let leftColW = 0;
  let lyricsX = 0;
  let lyricsW = previewW * 0.86;

  if (isPortrait) {
    const padX = 68 * scaleFactor;
    lyricsX = padX;
    lyricsW = previewW - padX * 2;
  } else if (hasMeta) {
    const padX = Math.max(30 * scaleFactor, Math.min(88 * scaleFactor, previewW * 0.05));
    const baseGap = Math.max(28 * scaleFactor, Math.min(96 * scaleFactor, previewW * 0.055));
    const gap = Math.min(previewW * 0.25, baseGap * (Math.max(0, Math.min(220, config.columnsGapScale)) / 100));
    const inner = previewW - padX * 2 - gap;
    const leftWeight = config.showCover
      ? Math.min(1.05, 0.87 + (Math.max(0, config.coverScale - 100) / 100) * 0.18)
      : 0.76;
    leftColX = padX;
    leftColW = inner * (leftWeight / 2);
    lyricsW = inner - leftColW;
    lyricsX = padX + leftColW + gap;
  } else {
    lyricsW = Math.min(980 * scaleFactor, previewW * 0.86);
    lyricsX = (previewW - lyricsW) * 0.5;
  }

  const basePx = isPortrait
    ? 46 * scaleFactor
    : Math.max(23 * scaleFactor, Math.min(44 * scaleFactor, previewW * 0.028));
  const pxSize = Math.max(10, basePx * (config.textScale / 100));
  const fontStr = `800 ${pxSize}px "${config.fontFamily}", "Manrope", "Segoe UI", sans-serif`;

  const bgPxSize = Math.max(9, pxSize * (Math.max(45, Math.min(100, config.bgVocalScale)) / 100));
  const bgFontStr = `800 ${bgPxSize}px "${config.fontFamily}", "Manrope", "Segoe UI", sans-serif`;

  const romanPxSize = Math.max(8, pxSize * 0.48);
  const romanFontStr = `500 ${romanPxSize}px "${config.fontFamily}", "Manrope", "Segoe UI", sans-serif`;

  const offsetS = config.offsetMs / 1000;
  const cues = buildLyricCues(
    lines,
    offsetS,
    config.splitBgVocals,
    config.duetAlignment,
    config.showRomanization,
    config.showTranslation,
    config.introOutroSplit && hasMeta,
  );
  const firstLyricCue = cues.find((c) => !c.isCountdown);
  const lastLyricCue = [...cues].reverse().find((c) => !c.isCountdown);
  const firstLyricT = firstLyricCue ? firstLyricCue.startS + offsetS : 0;
  const lastLyricEndT = lastLyricCue ? lastLyricCue.endS + offsetS : 30;
  const hasAnyDuet = cues.some((c) => !c.isCountdown && c.isDuetRight);
  const padV = Math.max(0, config.rowGapPx) * scaleFactor;
  const topPad = 64 * scaleFactor;
  const lineHeightMult = Math.max(1.0, Math.min(2.0, config.lineHeightMult));
  const lineHeight = pxSize * lineHeightMult;
  const letterSpacing = -0.9 * (pxSize / 42);
  ctx.font = fontStr;
  const spaceAdv = ctx.measureText(' ').width;

  const bgLineHeight = bgPxSize * 1.32;
  const bgLetterSpacing = -0.6 * (bgPxSize / 42);
  ctx.font = bgFontStr;
  const bgSpaceAdv = ctx.measureText(' ').width;

  const romanLineHeight = romanPxSize * 1.35;
  const romanLetterSpacing = -0.2 * (romanPxSize / 42);
  ctx.font = romanFontStr;
  const romanSpaceAdv = ctx.measureText(' ').width;

  const rows: LayoutRow[] = [];
  let cursorY = topPad;

  for (const cue of cues) {
    if (cue.isCountdown) {
      const rh = lineHeight + padV * 2;
      const baseOrigin = resolvedAlign === 'center' ? 0.5 : resolvedAlign === 'right' ? 1 : 0;
      rows.push({
        offsetTop: cursorY,
        height: rh,
        isCountdown: true,
        isDuetRight: false,
        originRatioX: baseOrigin,
        startS: cue.startS,
        endS: cue.endS,
        letters: [],
      });
      cursorY += rh;
      continue;
    }

    const rowAlign: 'left' | 'center' | 'right' = hasAnyDuet
      ? cue.isDuetRight
        ? 'right'
        : 'left'
      : resolvedAlign;
    const originRatioX = rowAlign === 'center' ? 0.5 : rowAlign === 'right' ? 1 : 0;

    ctx.font = fontStr;
    const wrappedMain: LayoutLetter[][] = [];
    if (cue.words.length > 0) {
      let curLine: LayoutLetter[] = [];
      let curX = 0;
      for (const w of cue.words) {
        const chars = [...w.text];
        const wCount = Math.max(1, chars.length);
        let wordW = 0;
        for (const ch of chars) wordW += Math.max(1, ctx.measureText(ch).width + letterSpacing);
        const needed = curLine.length === 0 ? wordW : spaceAdv + wordW;
        if (curLine.length > 0 && curX + needed > lyricsW) {
          wrappedMain.push(curLine);
          curLine = [];
          curX = 0;
        }
        if (curLine.length > 0) curX += spaceAdv;
        for (let li = 0; li < chars.length; li++) {
          const ch = chars[li];
          const adv = Math.max(1, ctx.measureText(ch).width + letterSpacing);
          curLine.push({
            ch,
            x: curX,
            y: 0,
            letterIdx: li,
            wordLetterCount: wCount,
            wordStartS: w.startS,
            wordEndS: w.endS,
            kind: 'main',
          });
          curX += adv;
        }
      }
      if (curLine.length > 0) wrappedMain.push(curLine);
    }

    ctx.font = bgFontStr;
    const wrappedBg: LayoutLetter[][] = [];
    if (cue.bgWords.length > 0) {
      let curLine: LayoutLetter[] = [];
      let curX = 0;
      for (const w of cue.bgWords) {
        const chars = [...w.text];
        const wCount = Math.max(1, chars.length);
        let wordW = 0;
        for (const ch of chars) wordW += Math.max(1, ctx.measureText(ch).width + bgLetterSpacing);
        const needed = curLine.length === 0 ? wordW : bgSpaceAdv + wordW;
        if (curLine.length > 0 && curX + needed > lyricsW) {
          wrappedBg.push(curLine);
          curLine = [];
          curX = 0;
        }
        if (curLine.length > 0) curX += bgSpaceAdv;
        for (let li = 0; li < chars.length; li++) {
          const ch = chars[li];
          const adv = Math.max(1, ctx.measureText(ch).width + bgLetterSpacing);
          curLine.push({
            ch,
            x: curX,
            y: 0,
            letterIdx: li,
            wordLetterCount: wCount,
            wordStartS: w.startS,
            wordEndS: w.endS,
            kind: 'bg',
          });
          curX += adv;
        }
      }
      if (curLine.length > 0) wrappedBg.push(curLine);
    }

    ctx.font = romanFontStr;
    const wrappedRoman: LayoutLetter[][] = [];
    if (cue.romanization) {
      let curLine: LayoutLetter[] = [];
      let curX = 0;
      for (const word of cue.romanization.trim().split(/\s+/).filter(Boolean)) {
        const chars = [...word];
        let wordW = 0;
        for (const ch of chars) wordW += Math.max(1, ctx.measureText(ch).width + romanLetterSpacing);
        const needed = curLine.length === 0 ? wordW : romanSpaceAdv + wordW;
        if (curLine.length > 0 && curX + needed > lyricsW) {
          wrappedRoman.push(curLine);
          curLine = [];
          curX = 0;
        }
        if (curLine.length > 0) curX += romanSpaceAdv;
        for (const ch of chars) {
          const adv = Math.max(1, ctx.measureText(ch).width + romanLetterSpacing);
          curLine.push({
            ch,
            x: curX,
            y: 0,
            letterIdx: 0,
            wordLetterCount: 1,
            wordStartS: cue.startS,
            wordEndS: cue.endS,
            kind: 'roman',
          });
          curX += adv;
        }
      }
      if (curLine.length > 0) wrappedRoman.push(curLine);
    }

    const wrappedTrans: LayoutLetter[][] = [];
    if (cue.translation) {
      let curLine: LayoutLetter[] = [];
      let curX = 0;
      for (const word of cue.translation.trim().split(/\s+/).filter(Boolean)) {
        const chars = [...word];
        let wordW = 0;
        for (const ch of chars) wordW += Math.max(1, ctx.measureText(ch).width + romanLetterSpacing);
        const needed = curLine.length === 0 ? wordW : romanSpaceAdv + wordW;
        if (curLine.length > 0 && curX + needed > lyricsW) {
          wrappedTrans.push(curLine);
          curLine = [];
          curX = 0;
        }
        if (curLine.length > 0) curX += romanSpaceAdv;
        for (const ch of chars) {
          const adv = Math.max(1, ctx.measureText(ch).width + romanLetterSpacing);
          curLine.push({
            ch,
            x: curX,
            y: 0,
            letterIdx: 0,
            wordLetterCount: 1,
            wordStartS: cue.startS,
            wordEndS: cue.endS,
            kind: 'translation',
          });
          curX += adv;
        }
      }
      if (curLine.length > 0) wrappedTrans.push(curLine);
    }

    const mainLines = wrappedMain.length;
    const bgLines = wrappedBg.length;
    const romanLines = wrappedRoman.length;
    const transLines = wrappedTrans.length;
    const flat: LayoutLetter[] = [];

    ctx.font = fontStr;
    for (let ri = 0; ri < mainLines; ri++) {
      const rline = wrappedMain[ri];
      const last = rline[rline.length - 1];
      const rw = last ? last.x + ctx.measureText(last.ch).width : 0;
      const xOff =
        rowAlign === 'center'
          ? (lyricsW - rw) * 0.5
          : rowAlign === 'right'
            ? Math.max(0, lyricsW - rw)
            : 0;
      const y = padV + ri * lineHeight;
      for (const lt of rline) flat.push({ ...lt, x: lt.x + xOff, y });
    }

    const effPadV = mainLines === 0 && bgLines > 0 ? Math.max(0, padV * 0.65) : padV;
    const bgTopY = mainLines > 0 ? padV + mainLines * lineHeight + config.bgVocalGapPx * scaleFactor : effPadV;

    ctx.font = bgFontStr;
    for (let ri = 0; ri < bgLines; ri++) {
      const rline = wrappedBg[ri];
      const last = rline[rline.length - 1];
      const rw = last ? last.x + ctx.measureText(last.ch).width : 0;
      const xOff =
        rowAlign === 'center'
          ? (lyricsW - rw) * 0.5
          : rowAlign === 'right'
            ? Math.max(0, lyricsW - rw)
            : 0;
      const y = bgTopY + ri * bgLineHeight;
      for (const lt of rline) flat.push({ ...lt, x: lt.x + xOff, y });
    }

    const afterVocalsY =
      mainLines > 0 && bgLines > 0
        ? bgTopY + bgLines * bgLineHeight
        : mainLines === 0 && bgLines > 0
          ? effPadV + bgLines * bgLineHeight
          : padV + Math.max(1, mainLines) * lineHeight;

    const romanTopY = afterVocalsY + config.romanGapPx * scaleFactor;
    ctx.font = romanFontStr;
    for (let ri = 0; ri < romanLines; ri++) {
      const rline = wrappedRoman[ri];
      const last = rline[rline.length - 1];
      const rw = last ? last.x + ctx.measureText(last.ch).width : 0;
      const xOff =
        rowAlign === 'center'
          ? (lyricsW - rw) * 0.5
          : rowAlign === 'right'
            ? Math.max(0, lyricsW - rw)
            : 0;
      const y = romanTopY + ri * romanLineHeight;
      for (const lt of rline) flat.push({ ...lt, x: lt.x + xOff, y });
    }

    const afterRomanY = romanLines > 0 ? romanTopY + romanLines * romanLineHeight : afterVocalsY;
    const transTopY = afterRomanY + config.translationGapPx * scaleFactor;
    for (let ri = 0; ri < transLines; ri++) {
      const rline = wrappedTrans[ri];
      const last = rline[rline.length - 1];
      const rw = last ? last.x + ctx.measureText(last.ch).width : 0;
      const xOff =
        rowAlign === 'center'
          ? (lyricsW - rw) * 0.5
          : rowAlign === 'right'
            ? Math.max(0, lyricsW - rw)
            : 0;
      const y = transTopY + ri * romanLineHeight;
      for (const lt of rline) flat.push({ ...lt, x: lt.x + xOff, y });
    }

    const rh =
      transLines > 0
        ? transTopY + transLines * romanLineHeight + effPadV
        : romanLines > 0
          ? romanTopY + romanLines * romanLineHeight + effPadV
          : afterVocalsY + effPadV;

    rows.push({
      offsetTop: cursorY,
      height: rh,
      isCountdown: false,
      isDuetRight: cue.isDuetRight,
      originRatioX,
      startS: cue.startS,
      endS: cue.endS,
      letters: flat,
    });
    cursorY += rh;
  }

  return {
    previewW,
    previewH,
    isPortrait,
    scaleFactor,
    pxSize,
    fontStr,
    bgPxSize,
    bgFontStr,
    romanPxSize,
    romanFontStr,
    leftColX,
    leftColW,
    lyricsX,
    lyricsW,
    resolvedAlign,
    firstLyricT,
    lastLyricEndT,
    cues,
    rows,
  };
}

export function buildOrbitTextureFromImage(img: HTMLImageElement): HTMLCanvasElement {
  const inner = 320;
  const pad = 96;
  const total = inner + pad * 2; // 512x512, exact 1.6 padRatio
  const off = document.createElement('canvas');
  off.width = total;
  off.height = total;
  const octx = off.getContext('2d');
  if (octx) {
    const side = Math.min(img.width, img.height);
    const sx = (img.width - side) / 2;
    const sy = (img.height - side) / 2;
    octx.filter = 'blur(36px) saturate(1.65)';
    octx.drawImage(img, sx, sy, side, side, pad, pad, inner, inner);
  }
  return off;
}

export interface DrawTesifyParams {
  ctx: CanvasRenderingContext2D;
  layout: LayoutCache;
  cfg: AnimationConfig;
  tSec: number;
  totalDurationSec: number;
  title: string;
  artist: string;
  coverImg: HTMLImageElement | null;
  orbitTex: HTMLCanvasElement | null;
  bgImg: HTMLImageElement | null;
  bgVideo: HTMLVideoElement | null;
  isPlaying: boolean;
  /** Render solid chroma key (#00FF00) when transparent/chroma is selected in Live OBS mode */
  chromaKeyGreen?: boolean;
  /** Optional interactive manual wheel scroll offset (in canvas px) */
  manualScrollOffsetY?: number;
  /** Currently hovered row index for clickable seek highlight */
  hoveredRowIdx?: number | null;
  /** Output array filled with interactive row hit boxes */
  outHitBoxes?: RowHitBox[];
  /** Optional status overlay text when lyrics are empty/loading */
  emptyMessage?: { title: string; subtitle?: string } | null;
  /** Optional persistent render cache for 240 FPS sprite/orbit/glyph acceleration */
  cache?: TesifyRenderCache;
}

function makeOffscreen(w: number, h: number): HTMLCanvasElement {
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.ceil(w));
  c.height = Math.max(1, Math.ceil(h));
  return c;
}

function renderRowToCanvas(
  row: LayoutRow,
  layout: LayoutCache,
  pad: number,
  color: string,
  ascent: number,
  bgAscent: number,
  romanAscent: number,
  glowRgba: string | null,
  glowBlur: number,
  chromaShadow: boolean,
): HTMLCanvasElement {
  const canvas = makeOffscreen(layout.lyricsW + pad * 2, row.height + pad * 2);
  const rctx = canvas.getContext('2d');
  if (!rctx) return canvas;

  rctx.textBaseline = 'alphabetic';
  rctx.fillStyle = color;

  let curKind: LetterKind = 'main';
  rctx.font = layout.fontStr;

  for (const lt of row.letters) {
    if (lt.kind !== curKind) {
      rctx.font =
        lt.kind === 'bg'
          ? layout.bgFontStr
          : lt.kind === 'roman' || lt.kind === 'translation'
            ? layout.romanFontStr
            : layout.fontStr;
      curKind = lt.kind;
    }
    const curAscent =
      lt.kind === 'bg'
        ? bgAscent
        : lt.kind === 'roman' || lt.kind === 'translation'
          ? romanAscent
          : ascent;

    if (lt.kind === 'roman' || lt.kind === 'translation') {
      rctx.globalAlpha = 0.65;
      if (chromaShadow) {
        rctx.shadowColor = 'rgba(0,0,0,0.65)';
        rctx.shadowBlur = 8 * layout.scaleFactor;
      } else {
        rctx.shadowColor = 'transparent';
        rctx.shadowBlur = 0;
      }
    } else {
      rctx.globalAlpha = lt.kind === 'bg' ? 0.85 : 1;
      if (glowRgba && glowBlur > 0.1) {
        rctx.shadowColor = glowRgba;
        rctx.shadowBlur = glowBlur;
      } else if (chromaShadow) {
        rctx.shadowColor = 'rgba(0,0,0,0.65)';
        rctx.shadowBlur = 8 * layout.scaleFactor;
      } else {
        rctx.shadowColor = 'transparent';
        rctx.shadowBlur = 0;
      }
    }

    rctx.fillText(lt.ch, pad + lt.x, pad + lt.y + curAscent);
  }
  return canvas;
}

function getRowBlurBucket(entry: RowSpriteCache, bucket: number, blurPx: number): HTMLCanvasElement {
  if (bucket <= 0 || blurPx < 0.25) return entry.sharpInactive;
  const cached = entry.blurLevels.get(bucket);
  if (cached) return cached;

  const src = entry.sharpInactive;
  const dst = makeOffscreen(src.width, src.height);
  const bctx = dst.getContext('2d');
  if (bctx) {
    bctx.filter = `blur(${blurPx.toFixed(2)}px)`;
    bctx.drawImage(src, 0, 0);
  }
  entry.blurLevels.set(bucket, dst);
  return dst;
}

function getCachedGlowGlyph(
  cache: TesifyRenderCache,
  key: string,
  ch: string,
  font: string,
  pxSize: number,
  color: string,
  shadowColor: string,
  shadowBlur: number,
): GlowGlyphSprite {
  const existing = cache.glowGlyphs.get(key);
  if (existing) return existing;

  const padX = Math.ceil(Math.max(12, shadowBlur * 1.6 + pxSize * 0.35));
  const padY = Math.ceil(Math.max(16, shadowBlur * 1.6 + pxSize * 1.15));
  const estW = Math.ceil(pxSize * 1.45 + padX * 2);
  const estH = Math.ceil(pxSize * 0.75 + padY + Math.max(12, shadowBlur * 1.6));
  const c = makeOffscreen(estW, estH);
  const gctx = c.getContext('2d');
  if (gctx) {
    gctx.font = font;
    gctx.textBaseline = 'alphabetic';
    gctx.fillStyle = color;
    gctx.shadowColor = shadowColor;
    gctx.shadowBlur = shadowBlur;
    gctx.fillText(ch, padX, padY);
  }
  const sprite: GlowGlyphSprite = { canvas: c, padX, padY };
  // Cap cache size to prevent unbounded growth across huge CJK lyrics
  if (cache.glowGlyphs.size > 480) {
    cache.glowGlyphs.clear();
  }
  cache.glowGlyphs.set(key, sprite);
  return sprite;
}

export function drawTesifyFrame(p: DrawTesifyParams): void {
  const {
    ctx,
    layout,
    cfg,
    tSec,
    totalDurationSec,
    title,
    artist,
    coverImg,
    orbitTex,
    bgImg,
    bgVideo,
    isPlaying,
    chromaKeyGreen = false,
    manualScrollOffsetY = 0,
    hoveredRowIdx = null,
    outHitBoxes,
    emptyMessage = null,
    cache = DEFAULT_CACHE,
  } = p;

  if (outHitBoxes) outHitBoxes.length = 0;

  const {
    previewW: w,
    previewH: h,
    isPortrait,
    scaleFactor,
    pxSize,
    fontStr,
    bgPxSize,
    bgFontStr,
    romanPxSize,
    romanFontStr,
    leftColX,
    leftColW,
    lyricsX,
    lyricsW,
    resolvedAlign,
    firstLyricT,
    lastLyricEndT,
    cues,
    rows,
  } = layout;

  const hasMeta = cfg.showCover || cfg.showTitle || cfg.showArtist;
  const { coverSplit, lyricsVis } = introOutroProgress(
    tSec,
    firstLyricT,
    lastLyricEndT,
    cfg.introOutroSplit && hasMeta && rows.length > 0,
  );

  // 1. Background (cached low-res orbits & static images/gradients -> 0.05ms per frame!)
  ctx.save();
  ctx.filter = 'none';
  ctx.globalAlpha = 1;
  ctx.globalCompositeOperation = 'source-over';
  const effBgType: BackgroundType = cfg.transparentBackground ? 'transparent' : cfg.bgType;
  const isChromaActive = chromaKeyGreen && effBgType === 'transparent';

  if (effBgType === 'transparent') {
    if (chromaKeyGreen) {
      ctx.fillStyle = '#00ff00';
      ctx.fillRect(0, 0, w, h);
    } else {
      const tile = 16;
      ctx.fillStyle = '#1b1d22';
      ctx.fillRect(0, 0, w, h);
      ctx.fillStyle = '#252830';
      for (let ty = 0; ty < h; ty += tile) {
        const offset = ((ty / tile) & 1) * tile;
        for (let tx = offset; tx < w; tx += tile * 2) {
          ctx.fillRect(tx, ty, tile, tile);
        }
      }
    }
  } else if (effBgType === 'solid') {
    ctx.fillStyle = cfg.bgSolidColor || '#121212';
    ctx.fillRect(0, 0, w, h);
  } else if (effBgType === 'gradient') {
    const gKey = `grad|${w}x${h}|${cfg.bgGradientStart}|${cfg.bgGradientEnd}|${cfg.bgGradientAngle}`;
    if (cache.bgStaticKey !== gKey || !cache.bgStaticCanvas) {
      const gw = Math.min(w, 1280);
      const gh = Math.max(1, Math.round((gw * h) / Math.max(1, w)));
      const off = makeOffscreen(gw, gh);
      const octx = off.getContext('2d');
      if (octx) {
        const rad = ((cfg.bgGradientAngle ?? 135) * Math.PI) / 180;
        const dx = Math.sin(rad);
        const dy = -Math.cos(rad);
        const halfW = gw * 0.5;
        const halfH = gh * 0.5;
        const grad = octx.createLinearGradient(
          halfW - dx * halfW,
          halfH - dy * halfH,
          halfW + dx * halfW,
          halfH + dy * halfH,
        );
        grad.addColorStop(0, cfg.bgGradientStart || '#1e293b');
        grad.addColorStop(1, cfg.bgGradientEnd || '#0f172a');
        octx.fillStyle = grad;
        octx.fillRect(0, 0, gw, gh);
      }
      cache.bgStaticKey = gKey;
      cache.bgStaticCanvas = off;
    }
    ctx.drawImage(cache.bgStaticCanvas, 0, 0, w, h);
  } else if (effBgType === 'image') {
    if (bgImg && bgImg.complete && bgImg.naturalWidth > 0 && bgImg.naturalHeight > 0) {
      const imgKey = `img|${w}x${h}|${cfg.bgSolidColor}|${cfg.bgBlurPx}|${cfg.bgDimOpacity}|${bgImg.src}`;
      if (cache.bgStaticKey !== imgKey || !cache.bgStaticCanvas) {
        const blurPx = Math.max(0, cfg.bgBlurPx) * scaleFactor;
        const maxSide = blurPx >= 2 ? 960 : 1920;
        const down = Math.min(1, maxSide / Math.max(w, h));
        const bw = Math.max(1, Math.round(w * down));
        const bh = Math.max(1, Math.round(h * down));
        const off = makeOffscreen(bw, bh);
        const octx = off.getContext('2d');
        if (octx) {
          octx.fillStyle = cfg.bgSolidColor || '#121212';
          octx.fillRect(0, 0, bw, bh);
          const mw = bgImg.naturalWidth;
          const mh = bgImg.naturalHeight;
          const targetAspect = bw / Math.max(1, bh);
          const srcAspect = mw / mh;
          let sx = 0;
          let sy = 0;
          let sw = mw;
          let sh = mh;
          if (srcAspect > targetAspect) {
            sw = mh * targetAspect;
            sx = (mw - sw) * 0.5;
          } else {
            sh = mw / targetAspect;
            sy = (mh - sh) * 0.5;
          }
          const effBlur = blurPx * down;
          octx.save();
          if (effBlur >= 0.4) {
            octx.filter = `blur(${effBlur.toFixed(1)}px)`;
            const pad = effBlur * 2.2;
            octx.drawImage(bgImg, sx, sy, sw, sh, -pad, -pad, bw + pad * 2, bh + pad * 2);
          } else {
            octx.drawImage(bgImg, sx, sy, sw, sh, 0, 0, bw, bh);
          }
          octx.restore();
          const dim = Math.max(0, Math.min(0.95, cfg.bgDimOpacity ?? 0.35));
          if (dim > 0.005) {
            octx.fillStyle = `rgba(0,0,0,${dim.toFixed(3)})`;
            octx.fillRect(0, 0, bw, bh);
          }
        }
        cache.bgStaticKey = imgKey;
        cache.bgStaticCanvas = off;
      }
      ctx.drawImage(cache.bgStaticCanvas, 0, 0, w, h);
    } else {
      ctx.fillStyle = cfg.bgSolidColor || '#121212';
      ctx.fillRect(0, 0, w, h);
    }
  } else if (effBgType === 'video') {
    ctx.fillStyle = cfg.bgSolidColor || '#121212';
    ctx.fillRect(0, 0, w, h);
    if (bgVideo && bgVideo.readyState >= 2) {
      const mw = bgVideo.videoWidth;
      const mh = bgVideo.videoHeight;
      if (isPlaying) {
        if (bgVideo.paused) bgVideo.play().catch(() => {});
      } else {
        if (!bgVideo.paused) bgVideo.pause();
        if (bgVideo.duration > 0) {
          const targetT = tSec % bgVideo.duration;
          if (Math.abs(bgVideo.currentTime - targetT) > 0.25) {
            try {
              bgVideo.currentTime = targetT;
            } catch {
              // ignore
            }
          }
        }
      }
      if (mw > 0 && mh > 0) {
        const targetAspect = w / Math.max(1, h);
        const srcAspect = mw / mh;
        let sx = 0;
        let sy = 0;
        let sw = mw;
        let sh = mh;
        if (srcAspect > targetAspect) {
          sw = mh * targetAspect;
          sx = (mw - sw) * 0.5;
        } else {
          sh = mw / targetAspect;
          sy = (mh - sh) * 0.5;
        }
        const blurPx = Math.max(0, cfg.bgBlurPx) * scaleFactor;
        if (blurPx >= 0.4) {
          // Blur video on a small offscreen canvas instead of full screen!
          const vw = 360;
          const vh = Math.max(1, Math.round((vw * h) / Math.max(1, w)));
          if (cache.orbitW !== vw || cache.orbitH !== vh || !cache.orbitWork) {
            cache.orbitWork = makeOffscreen(vw, vh);
            cache.orbitW = vw;
            cache.orbitH = vh;
            cache.orbitBase = null;
          }
          const vctx = cache.orbitWork.getContext('2d');
          if (vctx) {
            const effBlur = blurPx * (vw / Math.max(1, w));
            const pad = effBlur * 2.2;
            vctx.save();
            vctx.filter = `blur(${effBlur.toFixed(1)}px)`;
            vctx.drawImage(bgVideo, sx, sy, sw, sh, -pad, -pad, vw + pad * 2, vh + pad * 2);
            vctx.restore();
          }
          ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(cache.orbitWork, 0, 0, w, h);
        } else {
          ctx.drawImage(bgVideo, sx, sy, sw, sh, 0, 0, w, h);
        }
      }
    }
    const dim = Math.max(0, Math.min(0.95, cfg.bgDimOpacity ?? 0.35));
    if (dim > 0.005) {
      ctx.fillStyle = `rgba(0,0,0,${dim.toFixed(3)})`;
      ctx.fillRect(0, 0, w, h);
    }
  } else if (!cfg.animatedBackground) {
    ctx.fillStyle = '#121212';
    ctx.fillRect(0, 0, w, h);
  } else {
    // High-quality 3-orbit background compositor (up to 1280px, refreshed at 60Hz -> crisp visuals + 240 FPS!)
    const longSide = Math.min(Math.max(w, h), 1280);
    const ow = w >= h ? longSide : Math.max(240, Math.round((longSide * w) / Math.max(1, h)));
    const oh = h > w ? longSide : Math.max(240, Math.round((longSide * h) / Math.max(1, w)));

    if (cache.orbitW !== ow || cache.orbitH !== oh || !cache.orbitBase || !cache.orbitShade || !cache.orbitWork) {
      cache.orbitW = ow;
      cache.orbitH = oh;
      cache.lastOrbitTSec = -999;

      const base = makeOffscreen(ow, oh);
      const bctx = base.getContext('2d');
      if (bctx) {
        bctx.fillStyle = '#26353b';
        bctx.fillRect(0, 0, ow, oh);
        const g1 = bctx.createRadialGradient(ow * 0.2, oh * 0.3, 0, ow * 0.2, oh * 0.3, ow * 0.65);
        g1.addColorStop(0, '#52626f');
        g1.addColorStop(1, 'rgba(82,98,111,0)');
        bctx.fillStyle = g1;
        bctx.fillRect(0, 0, ow, oh);

        const g2 = bctx.createRadialGradient(ow * 0.85, oh * 0.8, 0, ow * 0.85, oh * 0.8, ow * 0.7);
        g2.addColorStop(0, '#345f63');
        g2.addColorStop(1, 'rgba(52,95,99,0)');
        bctx.fillStyle = g2;
        bctx.fillRect(0, 0, ow, oh);
      }
      cache.orbitBase = base;

      const shade = makeOffscreen(ow, oh);
      const sctx = shade.getContext('2d');
      if (sctx) {
        const sh1 = sctx.createLinearGradient(0, 0, ow * 0.94, oh * 0.34);
        sh1.addColorStop(0, 'rgba(7,18,26,0.36)');
        sh1.addColorStop(0.6, 'rgba(7,18,26,0.07)');
        sh1.addColorStop(1, 'rgba(7,18,26,0.17)');
        sctx.fillStyle = sh1;
        sctx.fillRect(0, 0, ow, oh);

        const sh2 = sctx.createLinearGradient(0, 0, 0, oh);
        sh2.addColorStop(0, 'rgba(7,18,26,0.094)');
        sh2.addColorStop(1, 'rgba(7,18,26,0.314)');
        sctx.fillStyle = sh2;
        sctx.fillRect(0, 0, ow, oh);
      }
      cache.orbitShade = shade;
      cache.orbitWork = makeOffscreen(ow, oh);
    }

    // Orbits have 24-33s period -> refreshing offscreen at ~60Hz is silky smooth & saves 75% work at 240Hz
    if (Math.abs(tSec - cache.lastOrbitTSec) >= 0.016 || cache.lastOrbitTex !== orbitTex) {
      cache.lastOrbitTSec = tSec;
      cache.lastOrbitTex = orbitTex;
      const wctx = cache.orbitWork.getContext('2d');
      if (wctx) {
        wctx.globalCompositeOperation = 'source-over';
        wctx.globalAlpha = 1;
        wctx.drawImage(cache.orbitBase, 0, 0);

        if (orbitTex) {
          const padRatio = 256 / 160;
          const drawOrbit = (
            boxL: number,
            boxT: number,
            boxW: number,
            boxH: number,
            tx: number,
            ty: number,
            rotDeg: number,
            sc: number,
            alpha: number,
            comp: GlobalCompositeOperation,
          ) => {
            const bw = boxW * ow;
            const bh = boxH * oh;
            const effBw = bw * padRatio;
            const effBh = bh * padRatio;
            const cx = boxL * ow + bw * 0.5 + tx * bw;
            const cy = boxT * oh + bh * 0.5 + ty * bh;
            wctx.save();
            wctx.globalCompositeOperation = comp;
            wctx.globalAlpha = alpha;
            wctx.translate(cx, cy);
            wctx.rotate((rotDeg * Math.PI) / 180);
            wctx.scale(sc * 1.15, sc * 1.15);
            wctx.drawImage(orbitTex, -effBw * 0.5, -effBh * 0.5, effBw, effBh);
            wctx.restore();
          };

          const p0 = alternatePhase(tSec, 24, false);
          drawOrbit(-0.15, -0.22, 1.15, 1.45, -0.06 + 0.18 * p0, -0.05 + 0.13 * p0, -14 + 36 * p0, 1.1 + 0.15 * p0, 0.85, 'source-over');
          const p1 = alternatePhase(tSec, 29, false);
          drawOrbit(0.3, -0.05, 0.9, 1.3, 0.08 - 0.24 * p1, 0.08 - 0.18 * p1, 20 - 45 * p1, 1.0 + 0.2 * p1, 0.6, 'screen');
          const p2 = alternatePhase(tSec, 33, true);
          drawOrbit(-0.3, 0.3, 0.95, 1.2, -0.06 + 0.18 * p2, -0.05 + 0.13 * p2, -14 + 36 * p2, 1.1 + 0.15 * p2, 0.55, 'soft-light');
        }

        wctx.globalCompositeOperation = 'source-over';
        wctx.globalAlpha = 1;
        wctx.drawImage(cache.orbitShade, 0, 0);
      }
    }

    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(cache.orbitWork, 0, 0, w, h);
  }

  // 2. Cover Art + Title + Artist (baked ONCE into tight offscreen sprite -> 0 shadowBlur per frame!)
  let portraitTopClip = 0;
  const metaFontStack = `"${cfg.fontFamily}", "Manrope", "Segoe UI", sans-serif`;
  if (hasMeta) {
    const coverSig = coverImg ? `${coverImg.width}x${coverImg.height}:${coverImg.src.slice(-48)}` : 'none';
    const mKey = `${isPortrait ? 1 : 0}|${w}x${h}|${cfg.showCover ? 1 : 0}|${cfg.showTitle ? 1 : 0}|${cfg.showArtist ? 1 : 0}|${cfg.coverScale}|${cfg.titleScale}|${cfg.artistScale}|${cfg.coverMetaGapPx}|${cfg.titleArtistGapPx}|${cfg.columnsGapScale}|${cfg.metaAlign}|${cfg.fontFamily}|${title}|${artist}|${coverSig}`;

    if (cache.metaKey !== mKey || !cache.metaCanvas) {
      if (isPortrait) {
        const padX = 68 * scaleFactor;
        const topY = 88 * scaleFactor;
        const miniCard = cfg.showCover
          ? Math.max(44 * scaleFactor, Math.min(240 * scaleFactor, 112 * (cfg.coverScale / 100) * scaleFactor))
          : 0;
        const radius = Math.min(16 * scaleFactor, miniCard * 0.22);

        const textGap = cfg.showCover && miniCard > 0 ? Math.max(0, cfg.coverMetaGapPx) * scaleFactor : 0;
        const textX = padX + miniCard + textGap;
        const textMaxW = Math.max(100 * scaleFactor, w - padX - textX);
        const titlePx = Math.max(10, 30 * (cfg.titleScale / 100) * scaleFactor);
        const artistPx = Math.max(8, 21 * (cfg.artistScale / 100) * scaleFactor);
        const titleText = cfg.showTitle ? title.trim() : '';
        const artistText = cfg.showArtist ? artist.trim() : '';

        ctx.font = `800 ${titlePx}px ${metaFontStack}`;
        const titleH = titleText ? wrapStaticLines(ctx, titleText, textMaxW).length * titlePx * 1.24 : 0;
        ctx.font = `500 ${artistPx}px ${metaFontStack}`;
        const artistH = artistText ? wrapStaticLines(ctx, artistText, textMaxW).length * artistPx * 1.3 : 0;
        const taGap = titleH > 0 && artistH > 0 ? Math.max(0, cfg.titleArtistGapPx) * scaleFactor : 0;
        const blockH = titleH + taGap + artistH;
        const headerH = Math.max(miniCard, blockH);

        const margin = Math.ceil(48 * scaleFactor);
        const drawX = Math.max(0, Math.floor(padX - margin));
        const drawY = Math.max(0, Math.floor(topY - margin));
        const boxW = Math.min(w - drawX, Math.ceil(w - padX * 2 + margin * 2));
        const boxH = Math.ceil(headerH + margin * 2 + 16 * scaleFactor);
        const off = makeOffscreen(boxW, boxH);
        const mctx = off.getContext('2d');
        if (mctx) {
          const lx = padX - drawX;
          const ly = topY - drawY;
          if (cfg.showCover && miniCard > 0) {
            mctx.save();
            mctx.shadowColor = 'rgba(0,0,0,0.24)';
            mctx.shadowBlur = 28 * scaleFactor;
            mctx.shadowOffsetY = 10 * scaleFactor;
            drawRoundedRectPath(mctx, lx, ly, miniCard, miniCard, radius);
            mctx.fillStyle = 'rgba(255,255,255,0.08)';
            mctx.fill();
            mctx.restore();

            if (coverImg) {
              mctx.save();
              drawRoundedRectPath(mctx, lx, ly, miniCard, miniCard, radius);
              mctx.clip();
              const side = Math.min(coverImg.width, coverImg.height);
              const sx = (coverImg.width - side) / 2;
              const sy = (coverImg.height - side) / 2;
              mctx.drawImage(coverImg, sx, sy, side, side, lx, ly, miniCard, miniCard);
              mctx.restore();
            }
          }

          let curTextY = ly + Math.max(0, (headerH - blockH) * 0.5);
          mctx.textBaseline = 'top';
          if (titleText) {
            mctx.fillStyle = '#f8f9f7';
            mctx.font = `800 ${titlePx}px ${metaFontStack}`;
            curTextY = drawWrappedStaticText(mctx, titleText, textX - drawX, curTextY, textMaxW, titlePx * 1.24, cfg.metaAlign);
            curTextY += taGap;
          }
          if (artistText) {
            mctx.fillStyle = 'rgba(255,255,255,0.68)';
            mctx.font = `500 ${artistPx}px ${metaFontStack}`;
            drawWrappedStaticText(mctx, artistText, textX - drawX, curTextY, textMaxW, artistPx * 1.3, cfg.metaAlign);
          }
        }

        cache.metaKey = mKey;
        cache.metaCanvas = off;
        cache.metaDrawX = drawX;
        cache.metaDrawY = drawY;
        cache.metaPivotX = w * 0.5;
        cache.metaPivotY = topY + headerH * 0.5;
        cache.metaPortraitTopClip = topY + headerH + 34 * scaleFactor;
      } else {
        const maxCoverH = Math.max(72 * scaleFactor, h - 140 * scaleFactor);
        const cardPx = cfg.showCover
          ? Math.max(
              64 * scaleFactor,
              Math.min(leftColW, maxCoverH, 390 * (cfg.coverScale / 100) * scaleFactor),
            )
          : 0;
        const metaW = cfg.showCover
          ? Math.min(leftColW, Math.max(240 * scaleFactor, cardPx))
          : leftColW;
        const titlePx = Math.max(10, 28 * (cfg.titleScale / 100) * scaleFactor);
        const artistPx = Math.max(8, 17 * (cfg.artistScale / 100) * scaleFactor);
        const titleText = cfg.showTitle ? title.trim() : '';
        const artistText = cfg.showArtist ? artist.trim() : '';

        ctx.font = `800 ${titlePx}px ${metaFontStack}`;
        const titleH = titleText ? wrapStaticLines(ctx, titleText, metaW).length * titlePx * 1.32 : 0;
        ctx.font = `500 ${artistPx}px ${metaFontStack}`;
        const artistH = artistText ? wrapStaticLines(ctx, artistText, metaW).length * artistPx * 1.45 : 0;
        const covGap = cfg.showCover && (titleH > 0 || artistH > 0) ? Math.max(0, cfg.coverMetaGapPx) * scaleFactor : 0;
        const taGap = titleH > 0 && artistH > 0 ? Math.max(0, cfg.titleArtistGapPx) * scaleFactor : 0;
        const totalLeftH = cardPx + covGap + titleH + taGap + artistH;

        const cardX = leftColX + (leftColW - cardPx) * 0.5;
        const metaX = leftColX + (leftColW - metaW) * 0.5;
        const topY = Math.max(36 * scaleFactor, (h - totalLeftH) * 0.5);

        const shadowPad = Math.ceil(92 * scaleFactor);
        const drawX = Math.floor(Math.min(cardX, metaX) - shadowPad);
        const drawY = Math.floor(topY - shadowPad);
        const boxW = Math.ceil(Math.max(cardPx, metaW) + shadowPad * 2);
        const boxH = Math.ceil(totalLeftH + shadowPad * 2 + 24 * scaleFactor);

        const off = makeOffscreen(boxW, boxH);
        const mctx = off.getContext('2d');
        if (mctx) {
          const lCardX = cardX - drawX;
          const lMetaX = metaX - drawX;
          const lTopY = topY - drawY;

          if (cfg.showCover && cardPx > 0) {
            const radius = Math.min(12 * scaleFactor, cardPx * 0.18);
            mctx.save();
            mctx.shadowColor = 'rgba(0,0,0,0.22)';
            mctx.shadowBlur = 55 * scaleFactor;
            mctx.shadowOffsetY = 18 * scaleFactor;
            drawRoundedRectPath(mctx, lCardX, lTopY, cardPx, cardPx, radius);
            mctx.fillStyle = 'rgba(255,255,255,0.08)';
            mctx.fill();
            mctx.restore();

            if (coverImg) {
              mctx.save();
              drawRoundedRectPath(mctx, lCardX, lTopY, cardPx, cardPx, radius);
              mctx.clip();
              const side = Math.min(coverImg.width, coverImg.height);
              const sx = (coverImg.width - side) / 2;
              const sy = (coverImg.height - side) / 2;
              mctx.drawImage(coverImg, sx, sy, side, side, lCardX, lTopY, cardPx, cardPx);
              mctx.restore();
            }
          }

          let curY = lTopY + cardPx + covGap;
          mctx.textBaseline = 'top';
          if (titleText) {
            mctx.fillStyle = '#f8f9f7';
            mctx.font = `800 ${titlePx}px ${metaFontStack}`;
            curY = drawWrappedStaticText(mctx, titleText, lMetaX, curY, metaW, titlePx * 1.32, cfg.metaAlign);
            curY += taGap;
          }
          if (artistText) {
            mctx.fillStyle = 'rgba(255,255,255,0.63)';
            mctx.font = `500 ${artistPx}px ${metaFontStack}`;
            drawWrappedStaticText(mctx, artistText, lMetaX, curY, metaW, artistPx * 1.45, cfg.metaAlign);
          }
        }

        cache.metaKey = mKey;
        cache.metaCanvas = off;
        cache.metaDrawX = drawX;
        cache.metaDrawY = drawY;
        cache.metaPivotX = leftColX + leftColW * 0.5;
        cache.metaPivotY = topY + totalLeftH * 0.5;
        cache.metaPortraitTopClip = 0;
      }
    }

    portraitTopClip = cache.metaPortraitTopClip;

    if (cache.metaCanvas) {
      if (coverSplit < 0.999) {
        ctx.save();
        if (isPortrait) {
          const topY = 88 * scaleFactor;
          const coverDy = (h * 0.36 - topY) * (1 - coverSplit);
          const coverSc = 1 + 0.16 * (1 - coverSplit);
          ctx.translate(cache.metaPivotX, cache.metaPivotY + coverDy);
          ctx.scale(coverSc, coverSc);
          ctx.translate(-cache.metaPivotX, -cache.metaPivotY);
        } else {
          const coverDx = (w * 0.5 - cache.metaPivotX) * (1 - coverSplit);
          const coverSc = 1 + 0.08 * (1 - coverSplit);
          ctx.translate(cache.metaPivotX + coverDx, cache.metaPivotY);
          ctx.scale(coverSc, coverSc);
          ctx.translate(-cache.metaPivotX, -cache.metaPivotY);
        }
        ctx.drawImage(cache.metaCanvas, cache.metaDrawX, cache.metaDrawY);
        ctx.restore();
      } else {
        ctx.drawImage(cache.metaCanvas, cache.metaDrawX, cache.metaDrawY);
      }
    }

    // Portrait bottom progress bar (lightweight 2 rects + 2 short strings)
    if (isPortrait) {
      const padX = 68 * scaleFactor;
      const barW = w - padX * 2;
      const barH = Math.max(3, 7 * scaleFactor);
      const barY = h - 108 * scaleFactor;
      const barR = barH * 0.5;
      const prog = Math.max(0, Math.min(1, tSec / Math.max(1, totalDurationSec)));

      ctx.save();
      drawRoundedRectPath(ctx, padX, barY, barW, barH, barR);
      ctx.fillStyle = 'rgba(255,255,255,0.22)';
      ctx.fill();
      if (prog > 0.002) {
        drawRoundedRectPath(ctx, padX, barY, Math.max(barH, barW * prog), barH, barR);
        ctx.fillStyle = 'rgba(255,255,255,0.88)';
        ctx.fill();
      }
      const clockPx = Math.max(9, 20 * scaleFactor);
      ctx.font = `500 ${clockPx}px ${metaFontStack}`;
      ctx.fillStyle = 'rgba(255,255,255,0.56)';
      ctx.textBaseline = 'top';
      const leftLbl = formatClockSec(tSec);
      const rightLbl = `-${formatClockSec(Math.max(0, totalDurationSec - tSec))}`;
      ctx.fillText(leftLbl, padX, barY + barH + 12 * scaleFactor);
      const rw = ctx.measureText(rightLbl).width;
      ctx.fillText(rightLbl, w - padX - rw, barY + barH + 12 * scaleFactor);
      ctx.restore();
    }
  }

  // 3. Empty/loading state inside the lyrics area (if no lyrics yet)
  if (rows.length === 0 && emptyMessage) {
    ctx.save();
    ctx.textBaseline = 'middle';
    const cx = lyricsX + lyricsW * 0.5;
    const cy = h * 0.48;
    const titleSz = Math.max(16, 30 * scaleFactor);
    const subSz = Math.max(12, 18 * scaleFactor);
    ctx.fillStyle = 'rgba(255,255,255,0.88)';
    ctx.font = `700 ${titleSz}px ${metaFontStack}`;
    ctx.textAlign = 'center';
    ctx.fillText(emptyMessage.title, cx, cy - (emptyMessage.subtitle ? subSz * 0.8 : 0));
    if (emptyMessage.subtitle) {
      ctx.fillStyle = 'rgba(255,255,255,0.54)';
      ctx.font = `500 ${subSz}px ${metaFontStack}`;
      ctx.fillText(emptyMessage.subtitle, cx, cy + titleSz * 0.85);
    }
    ctx.restore();
    ctx.restore();
    return;
  }

  // 4. Exact 1:1 TesifyV2 LyricStage — 240 FPS sprite & glyph-cached renderer!
  if (rows.length > 0 && lyricsVis > 0.004) {
    const lyricsSlideX =
      !isPortrait && lyricsVis < 0.999
        ? (w * 0.5 - (lyricsX + lyricsW * 0.38)) * 0.55 * (1 - lyricsVis)
        : 0;
    const lyricsSlideY =
      isPortrait && lyricsVis < 0.999
        ? 72 * scaleFactor * (1 - lyricsVis)
        : 0;
    const effLyricsX = lyricsX + lyricsSlideX;
    const timeS = tSec - cfg.offsetMs / 1000;
    const active = activeCueAt(cues, timeS);
    const anchorY = isPortrait && hasMeta
      ? Math.max(h * 0.36, portraitTopClip + 90 * scaleFactor)
      : h * 0.32;
    const transS = Math.max(0.12, cfg.rowTransitionMs / 1000);
    const staggerMs = Math.max(0, cfg.rowStaggerMs);
    const maxStaggerS = (5 * staggerMs) / 1000;
    const mode = cfg.animationMode;

    const sinceActiveChange = active >= 0 ? Math.max(0, timeS - cues[active].startS) : 10;
    const prevActive = Math.max(-1, active - 1);
    const pOp = EASE(sinceActiveChange / 0.4);
    const pBlur = EASE(sinceActiveChange / 0.5);
    const pScale = EASE_OUT(sinceActiveChange / 0.5);

    const lineHeight = pxSize * Math.max(1.0, Math.min(2.0, cfg.lineHeightMult));
    ctx.font = fontStr;
    ctx.textBaseline = 'alphabetic';
    const metrics = ctx.measureText('Нg');
    const fAsc = metrics.fontBoundingBoxAscent || pxSize * 1.066;
    const fDesc = metrics.fontBoundingBoxDescent || pxSize * 0.3;
    const ascent = (lineHeight - (fAsc + fDesc)) * 0.5 + fAsc;

    const bgLineHeight = bgPxSize * 1.32;
    ctx.font = bgFontStr;
    const bgMetrics = ctx.measureText('Нg');
    const bgFAsc = bgMetrics.fontBoundingBoxAscent || bgPxSize * 1.066;
    const bgFDesc = bgMetrics.fontBoundingBoxDescent || bgPxSize * 0.3;
    const bgAscent = (bgLineHeight - (bgFAsc + bgFDesc)) * 0.5 + bgFAsc;

    const romanLineHeight = romanPxSize * 1.35;
    ctx.font = romanFontStr;
    const rMetrics = ctx.measureText('Нg');
    const rFAsc = rMetrics.fontBoundingBoxAscent || romanPxSize * 1.066;
    const rFDesc = rMetrics.fontBoundingBoxDescent || romanPxSize * 0.3;
    const romanAscent = (romanLineHeight - (rFAsc + rFDesc)) * 0.5 + rFAsc;

    // Validate row sprite & glow glyph caches
    const activeColor = cfg.textColor || '#ffffff';
    const inactiveColor = cfg.inactiveTextColor || '#ffffff';
    const glowFactor = Math.max(0, Math.min(2, (cfg.glowIntensity ?? 100) / 100));
    const glowRgba = hexToRgba(cfg.glowColor || '#ffffff', Math.min(0.95, 0.34 * glowFactor));
    const glowBlur = 16 * scaleFactor * (0.75 + 0.25 * glowFactor);

    const rowStyleKey = `${inactiveColor}|${activeColor}|${cfg.glowColor}|${cfg.glowIntensity}|${isChromaActive ? 1 : 0}|${cfg.maxLineBlurPx}`;
    if (cache.rowLayoutRef !== layout || cache.rowStyleKey !== rowStyleKey) {
      cache.rowLayoutRef = layout;
      cache.rowStyleKey = rowStyleKey;
      cache.rowSprites.clear();
    }

    const glowKey = `${fontStr}|${bgFontStr}|${activeColor}|${inactiveColor}|${cfg.glowColor}|${cfg.glowIntensity}|${isChromaActive ? 1 : 0}`;
    if (cache.glowKey !== glowKey) {
      cache.glowKey = glowKey;
      cache.glowGlyphs.clear();
    }

    const spritePad = Math.ceil(Math.max(28, cfg.maxLineBlurPx * 3 + 14) * scaleFactor);
    const blurStep = Math.max(0.55, (cfg.maxLineBlurPx * scaleFactor) / 4);

    // Pre-accumulate all already-settled row transitions ONCE per frame!
    const baseOffset = -(rows[0].offsetTop - anchorY);
    let settledS = 1;
    let settledDelta = 0;
    while (settledS < rows.length && timeS - (cues[settledS].startS + maxStaggerS) >= transS) {
      settledDelta += -(rows[settledS].offsetTop - rows[settledS - 1].offsetTop);
      settledS++;
    }

    const portraitBottomClip = h - 148 * scaleFactor;
    const fadeZone = 110 * scaleFactor;

    const isManualScroll = Math.abs(manualScrollOffsetY) > 1;
    const startI = isManualScroll ? 0 : Math.max(0, active - 6);
    const endI = isManualScroll ? rows.length : Math.min(rows.length, Math.max(8, active + 10));

    for (let i = startI; i < endI; i++) {
      const row = rows[i];

      let rowTranslateY = baseOffset + settledDelta + manualScrollOffsetY;
      for (let s = settledS; s < rows.length; s++) {
        const delayS = rowStaggerDelayMs(i, s, staggerMs) / 1000;
        const dt = timeS - (cues[s].startS + delayS);
        if (dt <= 0) break;
        const delta = -(rows[s].offsetTop - rows[s - 1].offsetTop);
        if (dt >= transS) rowTranslateY += delta;
        else rowTranslateY += delta * EASE_DRAWER(dt / transS);
      }

      const screenY = row.offsetTop + rowTranslateY + lyricsSlideY;
      if (screenY > h + 100 || screenY + row.height < -140) continue;

      if (outHitBoxes && !row.isCountdown) {
        outHitBoxes.push({
          rowIdx: i,
          startS: row.startS,
          x: effLyricsX - 10 * scaleFactor,
          y: screenY,
          w: lyricsW + 20 * scaleFactor,
          h: row.height,
        });
      }

      const viewportFade =
        (isPortrait && hasMeta
          ? Math.min(
              Math.max(0, Math.min(1, (screenY - portraitTopClip) / fadeZone)),
              Math.max(0, Math.min(1, (portraitBottomClip - (screenY + row.height)) / fadeZone)),
            )
          : 1) * lyricsVis;
      if (viewportFade <= 0.005) continue;

      const isHovered = hoveredRowIdx === i && !row.isCountdown;
      const op0 = targetOpacity(i, prevActive, row.isCountdown, cfg);
      const op1 = targetOpacity(i, active, row.isCountdown, cfg);
      const rowOpacity = isHovered ? Math.max(0.88, op0 + (op1 - op0) * pOp) : op0 + (op1 - op0) * pOp;
      if (rowOpacity <= 0.005) continue;

      const bl0 = targetBlur(i, prevActive, row.isCountdown, cfg, scaleFactor);
      const bl1 = targetBlur(i, active, row.isCountdown, cfg, scaleFactor);
      const rowBlur = isHovered || isManualScroll ? 0 : bl0 + (bl1 - bl0) * pBlur;

      const sc0 = targetScale(i, prevActive);
      const sc1 = targetScale(i, active);
      const rowScale = isHovered ? Math.max(0.99, sc0 + (sc1 - sc0) * pScale) : sc0 + (sc1 - sc0) * pScale;

      const isActive = i === active;
      const isPast = i < active;

      const ox = effLyricsX + lyricsW * row.originRatioX;
      const oy = screenY + row.height * 0.5;

      ctx.save();
      if (isHovered && !isChromaActive) {
        ctx.fillStyle = 'rgba(255,255,255,0.08)';
        drawRoundedRectPath(
          ctx,
          effLyricsX - 10 * scaleFactor,
          screenY + 2 * scaleFactor,
          lyricsW + 20 * scaleFactor,
          Math.max(10, row.height - 4 * scaleFactor),
          14 * scaleFactor,
        );
        ctx.fill();
      }

      if (Math.abs(rowScale - 1) > 0.0005) {
        ctx.translate(ox, oy);
        ctx.scale(rowScale, rowScale);
        ctx.translate(-ox, -oy);
      }

      if (row.isCountdown) {
        const rem = isActive
          ? Math.max(0, Math.ceil(row.endS - timeS))
          : isPast
            ? 0
            : Math.max(0, Math.ceil(row.endS - Math.max(0, row.startS)));
        const label = `${Math.floor(rem / 60)}:${String(rem % 60).padStart(2, '0')}`;
        ctx.font = fontStr;
        const rw = ctx.measureText(label).width;
        const lx =
          resolvedAlign === 'center'
            ? effLyricsX + (lyricsW - rw) * 0.5
            : resolvedAlign === 'right'
              ? effLyricsX + Math.max(0, lyricsW - rw)
              : effLyricsX;
        ctx.globalAlpha = rowOpacity * viewportFade;
        ctx.fillStyle = isActive ? activeColor : inactiveColor;
        ctx.fillText(label, lx, screenY + Math.max(0, cfg.rowGapPx) * scaleFactor + ascent);
      } else if (!isActive || mode === 'line') {
        // FAST PATH: Pre-rendered row sprite + pre-blurred mip buckets (ZERO ctx.filter / fillText in RAF!)
        let entry = cache.rowSprites.get(i);
        if (!entry) {
          const sharpInactive = renderRowToCanvas(
            row,
            layout,
            spritePad,
            inactiveColor,
            ascent,
            bgAscent,
            romanAscent,
            null,
            0,
            isChromaActive,
          );
          entry = {
            pad: spritePad,
            sharpInactive,
            sharpActiveLine: null,
            blurLevels: new Map(),
          };
          cache.rowSprites.set(i, entry);
        }

        const drawX = effLyricsX - entry.pad;
        const drawY = screenY - entry.pad;

        if (isActive && mode === 'line') {
          if (!entry.sharpActiveLine) {
            entry.sharpActiveLine = renderRowToCanvas(
              row,
              layout,
              entry.pad,
              activeColor,
              ascent,
              bgAscent,
              romanAscent,
              glowFactor > 0.01 ? glowRgba : null,
              glowFactor > 0.01 ? glowBlur : 0,
              isChromaActive,
            );
          }
          ctx.globalAlpha = Math.max(0, Math.min(1, rowOpacity * viewportFade));
          ctx.drawImage(entry.sharpActiveLine, drawX, drawY);
        } else {
          const inactiveEff0 = prevActive < 0 || i > prevActive ? op0 * 0.55 : op0;
          const inactiveEff1 = isPast ? op1 : op1 * 0.55;
          const inactiveEffOpacity = isHovered ? 0.9 : inactiveEff0 + (inactiveEff1 - inactiveEff0) * pOp;
          const effAlpha = Math.max(0, Math.min(1, (mode === 'line' ? rowOpacity : inactiveEffOpacity) * viewportFade));

          if (rowBlur < 0.25) {
            ctx.globalAlpha = effAlpha;
            ctx.drawImage(entry.sharpInactive, drawX, drawY);
          } else {
            const rawB = rowBlur / blurStep;
            const b0 = Math.min(4, Math.floor(rawB));
            const b1 = Math.min(4, b0 + 1);
            const frac = Math.max(0, Math.min(1, rawB - b0));
            const c0 = getRowBlurBucket(entry, b0, b0 * blurStep);
            if (b1 === b0 || frac < 0.04) {
              ctx.globalAlpha = effAlpha;
              ctx.drawImage(c0, drawX, drawY);
            } else if (frac > 0.96) {
              const c1 = getRowBlurBucket(entry, b1, b1 * blurStep);
              ctx.globalAlpha = effAlpha;
              ctx.drawImage(c1, drawX, drawY);
            } else {
              const c1 = getRowBlurBucket(entry, b1, b1 * blurStep);
              ctx.globalAlpha = effAlpha * (1 - frac);
              ctx.drawImage(c0, drawX, drawY);
              ctx.globalAlpha = effAlpha * frac;
              ctx.drawImage(c1, drawX, drawY);
            }
          }
        }
      } else {
        // ACTIVE ROW in letter / word mode: zero ctx.shadowBlur (cached glow glyph sprites!)
        const unsungBase = op0 * 0.55 + (0.29 - op0 * 0.55) * pOp;
        const romanActiveAlpha = op0 * 0.55 * 0.62 + (0.68 - op0 * 0.55 * 0.62) * pOp;
        let curKind: LetterKind = 'main';
        ctx.font = fontStr;
        ctx.shadowColor = 'transparent';
        ctx.shadowBlur = 0;

        for (const lt of row.letters) {
          if (lt.kind !== curKind) {
            ctx.font =
              lt.kind === 'bg'
                ? bgFontStr
                : lt.kind === 'roman' || lt.kind === 'translation'
                  ? romanFontStr
                  : fontStr;
            curKind = lt.kind;
          }
          const curAscent =
            lt.kind === 'bg'
              ? bgAscent
              : lt.kind === 'roman' || lt.kind === 'translation'
                ? romanAscent
                : ascent;

          let finalAlpha = 0;
          let liftY = 0;
          let addGlow = false;
          let useActiveColor = true;

          if (lt.kind === 'roman' || lt.kind === 'translation') {
            finalAlpha = romanActiveAlpha;
          } else {
            const isBg = lt.kind === 'bg';
            const bgWeight = isBg ? 0.85 : 1;
            const baseUnsung = unsungBase * bgWeight;
            const litTarget = isBg ? 0.88 : 1;
            const liftMult = isBg ? 0.72 : 1;

            const wordSpan = Math.max(0.001, lt.wordEndS - lt.wordStartS);
            const wProg = Math.max(0, Math.min(1, (timeS - lt.wordStartS) / wordSpan));
            const isWordSinging = timeS >= lt.wordStartS && timeS < lt.wordEndS;

            if (mode === 'word') {
              let wp = 0;
              if (timeS >= lt.wordStartS) {
                wp = EASE_OUT(Math.min(1, (timeS - lt.wordStartS) / 0.14));
                finalAlpha = baseUnsung + (litTarget - baseUnsung) * wp;
              } else {
                finalAlpha = baseUnsung;
              }
              useActiveColor = wp >= 0.5;
              if (isWordSinging) {
                liftY = -2.0 * scaleFactor * liftMult * EASE_OUT(Math.min(1, (timeS - lt.wordStartS) / 0.3));
                addGlow = finalAlpha > 0.42 && glowFactor > 0.01;
              }
            } else {
              const count = lt.wordLetterCount;
              const litPos = timeS < lt.wordStartS ? 0 : wProg * count + 0.35;
              const tLit = Math.max(0, Math.min(1, litPos - lt.letterIdx));
              const smooth = tLit * tLit * (3 - 2 * tLit);
              finalAlpha = baseUnsung + (litTarget - baseUnsung) * smooth;
              useActiveColor = smooth >= 0.5;

              const slot = wordSpan / count;
              const lStart = lt.wordStartS + lt.letterIdx * slot;
              const waveDur = Math.max(0.22, slot * 1.45);
              const u = (timeS - lStart) / waveDur;
              if (u > 0 && u < 1) {
                const arch = Math.max(0, Math.sin(Math.PI * Math.pow(u, 0.72)));
                liftY = -3.2 * scaleFactor * liftMult * arch;
                addGlow = finalAlpha > 0.42 && glowFactor > 0.01;
              }
            }
          }

          const alpha = Math.max(0, Math.min(1, finalAlpha * viewportFade));
          const drawX = effLyricsX + lt.x;
          const drawY = screenY + lt.y + curAscent + liftY;
          const fillCol = useActiveColor ? activeColor : inactiveColor;

          if ((addGlow && glowFactor > 0.01) || isChromaActive) {
            const curFont =
              lt.kind === 'bg'
                ? bgFontStr
                : lt.kind === 'roman' || lt.kind === 'translation'
                  ? romanFontStr
                  : fontStr;
            const curPx =
              lt.kind === 'bg'
                ? bgPxSize
                : lt.kind === 'roman' || lt.kind === 'translation'
                  ? romanPxSize
                  : pxSize;
            const gKey = `${lt.kind}|${useActiveColor ? 1 : 0}|${addGlow ? 1 : 0}|${lt.ch}`;
            const shCol = addGlow && glowFactor > 0.01 ? glowRgba : 'rgba(0,0,0,0.65)';
            const shBlur = addGlow && glowFactor > 0.01 ? glowBlur : 8 * scaleFactor;
            const glyph = getCachedGlowGlyph(cache, gKey, lt.ch, curFont, curPx, fillCol, shCol, shBlur);
            ctx.globalAlpha = alpha;
            ctx.drawImage(glyph.canvas, drawX - glyph.padX, drawY - glyph.padY);
          } else {
            ctx.globalAlpha = alpha;
            ctx.fillStyle = fillCol;
            ctx.fillText(lt.ch, drawX, drawY);
          }
        }
      }

      ctx.restore();
    }
  }

  ctx.restore();
}
