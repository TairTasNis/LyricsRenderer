import { useEffect, useMemo, useRef, useState, type ClipboardEvent, type FormEvent } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { openPath, revealItemInDir } from '@tauri-apps/plugin-opener';
import {
  ArrowLeft,
  Bookmark,
  Check,
  Download,
  FileText,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Languages,
  Layers,
  Loader2,
  Music2,
  Pause,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  Square,
  Trash2,
  Upload,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import {
  DEFAULT_ANIMATION_CONFIG,
  type AnimationConfig,
  type AudioSearchCandidate,
  type AudioTrackInfo,
  type BackgroundType,
  type BatchRenderJob,
  type CustomFontInfo,
  type LocalMediaInfo,
  type LyricLine,
  type LyricsAlign,
  type LyricsAnimationMode,
  type ProviderResult,
  type RenderProgressEvent,
  type ResolvedTrackLink,
  type StylePreset,
} from '../types';
import { buildTranscription } from '../utils/translit';
import { LyricsEditorModal } from './LyricsEditorModal';
import { RenderQueuePanel } from './RenderQueuePanel';
import { SegmentedControl } from './SegmentedControl';
import { SmoothWidth } from './SmoothWidth';
import { TimelineABBar } from './TimelineABBar';

interface LyricsStudioProps {
  source: ProviderResult;
  title: string;
  artist: string;
  durationSec: number | null;
  preferredVideoId?: string | null;
  preferredCoverUrl?: string | null;
  initialConfig?: Partial<AnimationConfig> | null;
  initialAudioInfo?: AudioTrackInfo | null;
  batchJobs: BatchRenderJob[];
  batchRunning: boolean;
  onAddBatchJob: (job: BatchRenderJob) => void;
  onStartBatch: () => void;
  onCancelBatch: () => void;
  onRemoveBatchJob: (id: string) => void;
  onClearDoneBatch: () => void;
  onSaveHistory?: (snapshot: {
    source: ProviderResult;
    title: string;
    artist: string;
    durationSec: number | null;
    coverUrl: string | null;
    preferredVideoId: string | null;
    config: AnimationConfig;
  }) => void;
  onBack: () => void;
}

const BUILTIN_PRESETS: StylePreset[] = [
  {
    id: 'builtin_tesify',
    name: 'TesifyV2 (Стандарт)',
    config: { ...DEFAULT_ANIMATION_CONFIG },
    createdAtMs: 0,
    builtin: true,
  },
  {
    id: 'builtin_reels',
    name: 'Reels / Shorts 9:16',
    config: {
      ...DEFAULT_ANIMATION_CONFIG,
      width: 1080,
      height: 1920,
      fps: 60,
      textScale: 105,
      introOutroSplit: true,
      bgType: 'orbits',
      transparentBackground: false,
    },
    createdAtMs: 0,
    builtin: true,
  },
  {
    id: 'builtin_4k',
    name: 'YouTube 4K 60fps',
    config: {
      ...DEFAULT_ANIMATION_CONFIG,
      width: 3840,
      height: 2160,
      fps: 60,
      introOutroSplit: true,
      bgType: 'orbits',
      transparentBackground: false,
    },
    createdAtMs: 0,
    builtin: true,
  },
  {
    id: 'builtin_alpha',
    name: 'Alpha для монтажа (MOV)',
    config: {
      ...DEFAULT_ANIMATION_CONFIG,
      width: 1920,
      height: 1080,
      fps: 60,
      bgType: 'transparent',
      transparentBackground: true,
      showCover: false,
      showTitle: false,
      showArtist: false,
      textAlign: 'center',
      textScale: 120,
    },
    createdAtMs: 0,
    builtin: true,
  },
];

const TRANSLATION_LANGS: Array<{ code: string; label: string }> = [
  { code: 'ru', label: 'Русский' },
  { code: 'en', label: 'English' },
  { code: 'uk', label: 'Українська' },
  { code: 'kk', label: 'Қазақша' },
  { code: 'es', label: 'Español' },
  { code: 'de', label: 'Deutsch' },
  { code: 'fr', label: 'Français' },
  { code: 'ja', label: '日本語' },
  { code: 'ko', label: '한국어' },
];

const BG_TYPE_OPTIONS: Array<{ value: BackgroundType; label: string }> = [
  { value: 'orbits', label: 'Орбиты' },
  { value: 'solid', label: 'Цвет' },
  { value: 'gradient', label: 'Градиент' },
  { value: 'image', label: 'Фото/Видео' },
  { value: 'transparent', label: 'Alpha' },
];

function hexToRgba(hex: string, alpha: number): string {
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

// ============================================================================
// Exact CSS cubic-bezier solver (1:1 TesifyV2 global.css + Rust renderer.rs!)
// ============================================================================
function createBezier(x1: number, y1: number, x2: number, y2: number) {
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

const EASE_DRAWER = createBezier(0.32, 0.72, 0, 1);
const EASE_OUT = createBezier(0.23, 1, 0.32, 1);
const EASE_IN_OUT = createBezier(0.77, 0, 0.175, 1);
const EASE = createBezier(0.25, 0.1, 0.25, 1);

function alternatePhase(tSec: number, periodSec: number, reverse: boolean): number {
  const cyc = ((tSec / periodSec) % 2 + 2) % 2;
  const raw = cyc <= 1 ? cyc : 2 - cyc;
  return EASE_IN_OUT(reverse ? 1 - raw : raw);
}

function rowStaggerDelayMs(index: number, lead: number, staggerMs: number): number {
  return Math.min(5, Math.max(0, index - lead)) * staggerMs;
}

function formatClock(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${m}:${String(rem).padStart(2, '0')}`;
}

interface CueWord {
  text: string;
  startS: number;
  endS: number;
}

type LetterKind = 'main' | 'bg' | 'roman' | 'translation';

interface Cue {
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

interface LayoutLetter {
  ch: string;
  x: number;
  y: number;
  letterIdx: number;
  wordLetterCount: number;
  wordStartS: number;
  wordEndS: number;
  kind: LetterKind;
}

interface LayoutRow {
  offsetTop: number;
  height: number;
  isCountdown: boolean;
  isDuetRight: boolean;
  originRatioX: number;
  startS: number;
  endS: number;
  letters: LayoutLetter[];
}

interface LayoutCache {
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
          if (delta <= 3.2) we = ws + delta;
          else if (wExpEnd > ws + 0.05) we = wExpEnd;
          else we = ws + 1.5;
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
      words.push({ text: w.text, startS: ws, endS: Math.max(we, ws + 0.04) });
    }
  } else {
    const explicitEndS = line.endMs && line.endMs > line.timeMs ? line.endMs / 1000 : null;
    const spanEnd = explicitEndS ?? nextStartS;
    const span = Math.max(0.3, spanEnd - startS) * 0.92;
    const rawWords = line.text.trim().split(/\s+/).filter(Boolean);
    const totalChars = Math.max(1, rawWords.reduce((s, w) => s + [...w].length, 0));
    let cursor = 0;
    for (const rw of rawWords) {
      const len = Math.max(1, [...rw].length);
      const ws = startS + (span * cursor) / totalChars;
      const we = startS + (span * (cursor + len)) / totalChars;
      words.push({ text: rw, startS: ws, endS: Math.max(we, ws + 0.04) });
      cursor += len;
    }
  }
  return words;
}

const isOpenParen = (c: string) => c === '(' || c === '（';
const isCloseParen = (c: string) => c === ')' || c === '）';
const isOrphanPunct = (s: string) => s.length > 0 && /^[,.;:!?—–-]+$/.test(s);

function stripOuterParensFromBg(bgWords: CueWord[]): CueWord[] {
  if (bgWords.length === 0) return bgWords;
  const firstChars = [...bgWords[0].text];
  const lastChars = [...bgWords[bgWords.length - 1].text];
  if (
    firstChars.length > 0 &&
    lastChars.length > 0 &&
    isOpenParen(firstChars[0]) &&
    isCloseParen(lastChars[lastChars.length - 1])
  ) {
    const out = bgWords.map((w) => ({ ...w }));
    out[0].text = [...out[0].text].slice(1).join('').trimStart();
    const lc = [...out[out.length - 1].text];
    out[out.length - 1].text = lc.slice(0, -1).join('').trimEnd();
    return out.filter((w) => w.text.trim().length > 0);
  }
  return bgWords;
}

function splitParenthesizedWords(words: CueWord[]): { main: CueWord[]; bg: CueWord[] } {
  if (words.length === 0) return { main: words, bg: [] };
  const wordChars = words.map((w) => [...w.text]);
  const totalChars = wordChars.reduce((s, v) => s + v.length, 0);
  const inBg = new Uint8Array(totalChars);
  const outerParen = new Uint8Array(totalChars);
  const stack: number[] = [];
  let flatIdx = 0;
  let anyBg = false;

  for (const chars of wordChars) {
    for (const ch of chars) {
      if (isOpenParen(ch)) {
        stack.push(flatIdx);
      } else if (isCloseParen(ch)) {
        const openIdx = stack.pop();
        if (openIdx !== undefined && stack.length === 0 && flatIdx > openIdx + 1) {
          outerParen[openIdx] = 1;
          outerParen[flatIdx] = 1;
          for (let k = openIdx + 1; k < flatIdx; k++) inBg[k] = 1;
          anyBg = true;
        }
      }
      flatIdx++;
    }
  }

  if (!anyBg) return { main: words, bg: [] };

  const mainOut: CueWord[] = [];
  const bgOut: CueWord[] = [];
  let cursor = 0;

  for (let wi = 0; wi < words.length; wi++) {
    const w = words[wi];
    const chars = wordChars[wi];
    const runs: Array<{ bg: boolean; text: string }> = [];

    for (let ci = 0; ci < chars.length; ci++) {
      const gidx = cursor + ci;
      if (outerParen[gidx]) continue;
      const bg = inBg[gidx] === 1;
      const last = runs[runs.length - 1];
      if (last && last.bg === bg) {
        last.text += chars[ci];
      } else {
        runs.push({ bg, text: chars[ci] });
      }
    }
    cursor += chars.length;

    if (runs.length === 2 && runs[0].bg && !runs[1].bg && isOrphanPunct(runs[1].text.trim())) {
      runs[0].text += runs.pop()!.text;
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
      const sumLen = Math.max(1, cleaned.reduce((s, r) => s + [...r.text].length, 0));
      let acc = 0;
      for (const r of cleaned) {
        const len = Math.max(1, [...r.text].length);
        const rs = w.startS + (span * acc) / sumLen;
        const re = w.startS + (span * (acc + len)) / sumLen;
        const cw: CueWord = { text: r.text, startS: rs, endS: Math.max(re, rs + 0.04) };
        if (r.bg) bgOut.push(cw);
        else mainOut.push(cw);
        acc += len;
      }
    }
  }

  if (bgOut.length === 0) return { main: words, bg: [] };
  return { main: mainOut, bg: bgOut };
}

function buildLyricCues(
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
    const explicitEndS = line.endMs && line.endMs > line.timeMs ? line.endMs / 1000 : null;
    const baseEndS = explicitEndS ?? Math.min(nextStartS, startS + 4);

    const rawWords = buildLineWords(line, nextStartS);
    let mainWords = rawWords;
    let bgWords: CueWord[] = [];

    if (splitBgVocals) {
      const split = splitParenthesizedWords(rawWords);
      mainWords = split.main;
      bgWords = split.bg;
      if (line.background) {
        const structBg = stripOuterParensFromBg(buildLineWords(line.background, nextStartS));
        bgWords = [...bgWords, ...structBg];
      }
      bgWords.sort((a, b) => a.startS - b.startS);
    }

    // Merge overlapping all-parenthesized / bg-only line directly onto the previous main vocal cue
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

function activeCueAt(cues: Cue[], timeS: number): number {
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
  const lines: Array<{ line: string; width: number }> = [];
  let cur = '';
  for (const w of words) {
    const test = cur ? `${cur} ${w}` : w;
    if (cur && ctx.measureText(test).width > maxW) {
      lines.push({ line: cur, width: ctx.measureText(cur).width });
      cur = w;
    } else {
      cur = test;
    }
  }
  if (cur) lines.push({ line: cur, width: ctx.measureText(cur).width });
  return lines.slice(0, 3);
}

function drawWrappedStaticText(
  ctx: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
  maxW: number,
  lineHeight: number,
  align: LyricsAlign = 'left',
): number {
  const lines = wrapStaticLines(ctx, text, maxW);
  let cy = y;
  for (const item of lines) {
    const xOff =
      align === 'center'
        ? Math.max(0, (maxW - item.width) * 0.5)
        : align === 'right'
          ? Math.max(0, maxW - item.width)
          : 0;
    ctx.fillText(item.line, x + xOff, cy);
    cy += lineHeight;
  }
  return cy;
}

const QUALITY_TIERS = [
  { id: '720p', label: '720p', shortSide: 720, longSide: 1280 },
  { id: '1080p', label: '1080p', shortSide: 1080, longSide: 1920 },
  { id: '2k', label: '2K', shortSide: 1440, longSide: 2560 },
  { id: '4k', label: '4K', shortSide: 2160, longSide: 3840 },
] as const;

const FPS_OPTIONS = [30, 60, 120] as const;

const ASPECT_OPTIONS = [
  { value: 'landscape', label: '16:9' },
  { value: 'portrait', label: '9:16' },
] as const;

const QUALITY_OPTIONS = QUALITY_TIERS.map((q) => ({ value: q.id, label: q.label }));
const FPS_SEG_OPTIONS = FPS_OPTIONS.map((f) => ({ value: f, label: `${f} fps` }));

const TAB_OPTIONS = [
  { value: 'motion' as const, label: 'Анимация' },
  { value: 'style' as const, label: 'Внешний вид' },
  { value: 'export' as const, label: 'Тайминг' },
];

const ANIM_MODE_OPTIONS: ReadonlyArray<{ value: LyricsAnimationMode; label: string }> = [
  { value: 'letter', label: 'Побуквенно' },
  { value: 'word', label: 'Пословно' },
  { value: 'line', label: 'Построчно' },
];

const ALIGN_OPTIONS: ReadonlyArray<{ value: LyricsAlign; label: string }> = [
  { value: 'left', label: 'Слева' },
  { value: 'center', label: 'Центр' },
  { value: 'right', label: 'Справа' },
];

const PICKER_SOURCE_OPTIONS = [
  { value: 'youtube_music' as const, label: 'YouTube Music' },
  { value: 'youtube' as const, label: 'YouTube' },
];

function introOutroProgress(
  tS: number,
  firstLyricT: number,
  lastLyricEndT: number,
  enabled: boolean,
): { coverSplit: number; lyricsVis: number } {
  if (!enabled) return { coverSplit: 1, lyricsVis: 1 };
  const introDur = firstLyricT < 1.2 ? Math.max(0.55, Math.min(0.95, firstLyricT * 0.85)) : 0.95;
  const introStart = firstLyricT < 1.2 ? 0 : Math.max(0.35, firstLyricT - 1.05);
  const outroDur = 1.05;
  const outroStart = lastLyricEndT + 0.45;

  const pIntro = EASE_DRAWER(Math.max(0, Math.min(1, (tS - introStart) / introDur)));
  const pOutro = EASE_DRAWER(Math.max(0, Math.min(1, (tS - outroStart) / outroDur)));
  const coverSplit = pIntro * (1 - pOutro);

  const lIn = EASE_DRAWER(Math.max(0, Math.min(1, (tS - (introStart + 0.1)) / (introDur * 0.92))));
  const lOut = EASE_DRAWER(Math.max(0, Math.min(1, (tS - (outroStart - 0.08)) / (outroDur * 0.82))));
  const lyricsVis = lIn * (1 - lOut);

  return { coverSplit, lyricsVis };
}

function isTrackUrlInput(raw: string): boolean {
  const s = raw.trim();
  if (!s) return false;
  return (
    /^spotify:track:[A-Za-z0-9]{22}/i.test(s) ||
    /^https?:\/\/(?:open|play)\.spotify\.com\/(?:intl-[a-z-]+\/)?(?:embed\/)?track\/[A-Za-z0-9]{22}/i.test(s) ||
    /^https?:\/\/(?:spotify\.link|spoti\.fi|spotify\.app\.link)\/\S+/i.test(s) ||
    /^https?:\/\/(?:music\.|(?:www|m)\.)?youtube\.com\/(?:watch\?[^\s]*v=|shorts\/|embed\/|live\/)/i.test(s) ||
    /^https?:\/\/(?:www\.)?youtu\.be\/[A-Za-z0-9_-]{11}/i.test(s)
  );
}

type SettingsTab = 'motion' | 'style' | 'export';

export function LyricsStudio({
  source,
  title,
  artist,
  durationSec,
  preferredVideoId,
  preferredCoverUrl,
  initialConfig,
  initialAudioInfo,
  batchJobs,
  batchRunning,
  onAddBatchJob,
  onStartBatch,
  onCancelBatch,
  onRemoveBatchJob,
  onClearDoneBatch,
  onSaveHistory,
  onBack,
}: LyricsStudioProps) {
  const [config, setConfig] = useState<AnimationConfig>(() => ({
    ...DEFAULT_ANIMATION_CONFIG,
    ...(initialConfig ?? {}),
  }));
  const [tab, setTab] = useState<SettingsTab>('motion');

  // Editable lyrics state (supports editor, Tap-to-Sync, translation, and local file import)
  const [editableLines, setEditableLines] = useState<LyricLine[]>(() => source.lines);
  const [editorOpen, setEditorOpen] = useState(false);

  // Translation state
  const [translating, setTranslating] = useState(false);
  const [translateError, setTranslateError] = useState<string | null>(null);
  const translatedLangRef = useRef<string | null>(null);

  // Presets state
  const [userPresets, setUserPresets] = useState<StylePreset[]>([]);
  const [selectedPresetId, setSelectedPresetId] = useState<string>('builtin_tesify');
  const [savingPreset, setSavingPreset] = useState(false);
  const [presetNameDraft, setPresetNameDraft] = useState('');

  // Subtitle export feedback
  const [subExportMsg, setSubExportMsg] = useState<string | null>(null);

  const [audioInfo, setAudioInfo] = useState<AudioTrackInfo | null>(initialAudioInfo ?? null);
  const [audioLoading, setAudioLoading] = useState(false);
  const [audioError, setAudioError] = useState<string | null>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const bgImgRef = useRef<HTMLImageElement | null>(null);
  const bgVideoRef = useRef<HTMLVideoElement | null>(null);
  const [bgMediaKind, setBgMediaKind] = useState<'image' | 'video'>('image');
  const [bgMediaName, setBgMediaName] = useState<string | null>(null);

  // Persistent custom fonts imported by the user (.ttf / .otf saved in app data dir)
  const [customFonts, setCustomFonts] = useState<CustomFontInfo[]>([]);
  const [fontRev, setFontRev] = useState(0);
  const [fontError, setFontError] = useState<string | null>(null);

  // Manual audio track picker (opened silently by clicking the YT Music status badge)
  const [audioOverride, setAudioOverride] = useState<{
    videoId: string | null;
    coverUrl: string | null;
  }>({
    videoId: preferredVideoId ?? null,
    coverUrl: preferredCoverUrl ?? null,
  });
  const [pickerOpen, setPickerOpen] = useState(false);
  const [pickerQuery, setPickerQuery] = useState('');
  const [pickerSource, setPickerSource] = useState<'youtube_music' | 'youtube'>('youtube_music');
  const [pickerLoading, setPickerLoading] = useState(false);
  const [pickerError, setPickerError] = useState<string | null>(null);
  const [pickerResults, setPickerResults] = useState<AudioSearchCandidate[]>([]);
  const pickerReqRef = useRef(0);

  // Loaded cover image + pre-blurred orbit proxy canvas for buttery 60fps preview!
  const coverImgRef = useRef<HTMLImageElement | null>(null);
  const orbitTexRef = useRef<HTMLCanvasElement | null>(null);

  const initialSec = useMemo(() => {
    const firstMs = editableLines[0]?.timeMs ?? 0;
    return Math.max(0, firstMs / 1000 - 0.8);
  }, [editableLines]);

  const [isPlaying, setIsPlaying] = useState(false);
  const [uiSec, setUiSec] = useState(initialSec);
  const [muted, setMuted] = useState(false);
  const [volume, setVolume] = useState(0.85);

  const timeRef = useRef(initialSec);
  const isPlayingRef = useRef(isPlaying);
  isPlayingRef.current = isPlaying;
  const configRef = useRef(config);
  configRef.current = config;
  const audioInfoRef = useRef(audioInfo);
  audioInfoRef.current = audioInfo;
  const titleRef = useRef(title);
  titleRef.current = title;
  const artistRef = useRef(artist);
  artistRef.current = artist;

  const [rendering, setRendering] = useState(false);
  const [renderProgress, setRenderProgress] = useState<RenderProgressEvent | null>(null);
  const [renderError, setRenderError] = useState<string | null>(null);

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const layoutRef = useRef<LayoutCache | null>(null);

  const totalDurationSec = useMemo(() => {
    if (audioInfo?.durationSec && audioInfo.durationSec > 0) return audioInfo.durationSec;
    if (durationSec && durationSec > 0) return durationSec;
    const last = editableLines[editableLines.length - 1];
    if (last) return Math.max(30, ((last.endMs ?? last.timeMs + 4000) + 2500) / 1000);
    return 180;
  }, [audioInfo, durationSec, editableLines]);
  const totalDurRef = useRef(totalDurationSec);
  totalDurRef.current = totalDurationSec;

  const audioReqRef = useRef(0);

  const loadAudio = async (override?: {
    title?: string;
    artist?: string;
    durationSec?: number | null;
    videoId?: string | null;
    coverUrl?: string | null;
  }): Promise<AudioTrackInfo | null> => {
    const myReq = ++audioReqRef.current;
    setAudioLoading(true);
    setAudioError(null);
    const useVideoId = override && 'videoId' in override ? override.videoId ?? null : audioOverride.videoId;
    const useCoverUrl = override && 'coverUrl' in override ? override.coverUrl ?? null : audioOverride.coverUrl;
    try {
      const info = await invoke<AudioTrackInfo>('load_yt_audio', {
        title: override?.title ?? title,
        artist: override?.artist ?? artist,
        durationSec: override && 'durationSec' in override ? override.durationSec ?? null : durationSec ?? null,
        preferredVideoId: useVideoId,
        preferredCoverUrl: useCoverUrl,
      });
      if (myReq !== audioReqRef.current) return null;
      setAudioInfo(info);
      setAudioOverride({ videoId: info.videoId, coverUrl: useCoverUrl });
      return info;
    } catch (err) {
      if (myReq !== audioReqRef.current) return null;
      setAudioError(err instanceof Error ? err.message : String(err));
      return null;
    } finally {
      if (myReq === audioReqRef.current) {
        setAudioLoading(false);
      }
    }
  };

  useEffect(() => {
    if (initialAudioInfo) {
      setAudioInfo(initialAudioInfo);
      return;
    }
    setAudioOverride({
      videoId: preferredVideoId ?? null,
      coverUrl: preferredCoverUrl ?? null,
    });
    if (title || artist || preferredVideoId) {
      loadAudio({
        videoId: preferredVideoId ?? null,
        coverUrl: preferredCoverUrl ?? null,
      });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [title, artist, durationSec, preferredVideoId, preferredCoverUrl]);

  // Load saved user style presets on mount
  useEffect(() => {
    invoke<StylePreset[]>('list_presets')
      .then((list) => setUserPresets(list))
      .catch(() => {});
  }, []);

  // Load custom background image into ref when bgType === 'image'
  useEffect(() => {
    if (config.bgType !== 'image' || !config.bgMediaUrl) {
      bgImgRef.current = null;
      return;
    }
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      bgImgRef.current = img;
    };
    img.src = config.bgMediaUrl;
  }, [config.bgType, config.bgMediaUrl]);

  // Persist current track + edited lines + config to recent history (debounced)
  useEffect(() => {
    if (!onSaveHistory) return;
    const timer = setTimeout(() => {
      onSaveHistory({
        source: { ...source, lines: editableLines, lineCount: editableLines.length },
        title,
        artist,
        durationSec: audioInfo?.durationSec ? Math.round(audioInfo.durationSec) : durationSec,
        coverUrl: audioInfo?.coverUrl ?? preferredCoverUrl ?? null,
        preferredVideoId: audioOverride.videoId ?? preferredVideoId ?? null,
        config,
      });
    }, 900);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editableLines, config, audioInfo?.videoId, audioInfo?.coverUrl]);

  // Free zero-API-key translation of all lyric lines
  const runTranslation = async (lang: string, force = false) => {
    if (translating) return;
    if (!force && translatedLangRef.current === lang && editableLines.some((l) => l.translation)) {
      return;
    }
    setTranslating(true);
    setTranslateError(null);
    try {
      const texts = editableLines.map((l) => l.text);
      const translated = await invoke<string[]>('translate_lyrics', {
        lines: texts,
        targetLang: lang,
      });
      translatedLangRef.current = lang;
      setEditableLines((prev) =>
        prev.map((line, i) => ({
          ...line,
          translation: translated[i]?.trim() || line.translation,
        })),
      );
    } catch (err) {
      setTranslateError(err instanceof Error ? err.message : String(err));
    } finally {
      setTranslating(false);
    }
  };

  useEffect(() => {
    if (config.showTranslation) {
      runTranslation(config.translationLang, false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [config.showTranslation, config.translationLang]);

  const handleLoadLocalAudio = async () => {
    setAudioError(null);
    try {
      const picked = await open({
        multiple: false,
        filters: [
          {
            name: 'Аудиофайлы',
            extensions: ['mp3', 'wav', 'flac', 'm4a', 'aac', 'ogg', 'opus'],
          },
        ],
      });
      if (!picked || Array.isArray(picked)) return;
      const info = await invoke<AudioTrackInfo>('load_local_audio', { sourcePath: picked });
      setAudioInfo((prev) => ({
        ...info,
        coverPath: prev?.coverPath ?? null,
        coverUrl: prev?.coverUrl ?? null,
      }));
      setPickerOpen(false);
    } catch (err) {
      setAudioError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleLoadLocalCover = async () => {
    setAudioError(null);
    try {
      const picked = await open({
        multiple: false,
        filters: [{ name: 'Изображения', extensions: ['jpg', 'jpeg', 'png', 'webp'] }],
      });
      if (!picked || Array.isArray(picked)) return;
      const info = await invoke<LocalMediaInfo>('load_local_cover', { sourcePath: picked });
      setAudioOverride((prev) => ({ ...prev, coverUrl: info.url }));
      setAudioInfo((prev) =>
        prev
          ? { ...prev, coverPath: info.filePath, coverUrl: info.url }
          : {
              videoId: 'local_cover',
              title,
              artist,
              durationSec: totalDurationSec,
              filePath: '',
              streamUrl: '',
              coverPath: info.filePath,
              coverUrl: info.url,
              sourceKind: 'local',
            },
      );
    } catch (err) {
      setAudioError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleLoadLocalBackground = async () => {
    try {
      const picked = await open({
        multiple: false,
        filters: [
          {
            name: 'Фото и видео для фона',
            extensions: ['jpg', 'jpeg', 'png', 'webp', 'mp4', 'mov', 'webm', 'mkv'],
          },
        ],
      });
      if (!picked || Array.isArray(picked)) return;
      const info = await invoke<LocalMediaInfo>('load_local_background', { sourcePath: picked });
      const kind = info.kind === 'video' ? 'video' : 'image';
      setBgMediaKind(kind);
      setBgMediaName(info.fileName);
      setConfig((prev) => ({
        ...prev,
        bgType: kind,
        bgMediaPath: info.filePath,
        bgMediaUrl: info.url,
        transparentBackground: false,
      }));
    } catch (err) {
      setRenderError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleImportLyricsFile = async () => {
    try {
      const picked = await open({
        multiple: false,
        filters: [{ name: 'Файлы текста', extensions: ['lrc', 'ttml', 'xml', 'srt', 'txt'] }],
      });
      if (!picked || Array.isArray(picked)) return;
      const imported = await invoke<ProviderResult>('import_lyrics_file', { sourcePath: picked });
      setEditableLines(imported.lines);
      translatedLangRef.current = null;
    } catch (err) {
      setRenderError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleExportSubtitles = async (fmt: 'ass' | 'srt' | 'lrc') => {
    setSubExportMsg(null);
    try {
      const safeName = `${artist ? `${artist} - ` : ''}${title || 'lyrics'}`
        .replace(/[<>:"/\\|?*]+/g, '_')
        .trim();
      const dest = await save({
        defaultPath: `${safeName}.${fmt}`,
        filters: [{ name: `${fmt.toUpperCase()} субтитры`, extensions: [fmt] }],
      });
      if (!dest) return;
      const saved = await invoke<string>('export_subtitles', {
        lines: editableLines,
        format: fmt,
        outputPath: dest,
        offsetMs: config.offsetMs,
        width: config.width,
        height: config.height,
        title: title || '',
        fontFamily: config.fontFamily,
      });
      setSubExportMsg(`Сохранено: ${saved.split(/[\\/]/).pop()}`);
    } catch (err) {
      setSubExportMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const allPresets = useMemo(() => [...BUILTIN_PRESETS, ...userPresets], [userPresets]);

  const handleSelectPreset = (id: string) => {
    setSelectedPresetId(id);
    const found = allPresets.find((p) => p.id === id);
    if (!found) return;
    setConfig((prev) => ({
      ...DEFAULT_ANIMATION_CONFIG,
      ...found.config,
      // Keep track-specific trim & offset unless preset explicitly sets them
      offsetMs: prev.offsetMs,
      startSec: prev.startSec,
      endSec: prev.endSec,
      bgMediaPath: found.config.bgMediaPath ?? prev.bgMediaPath,
      bgMediaUrl: found.config.bgMediaUrl ?? prev.bgMediaUrl,
    }));
  };

  const handleSavePreset = async () => {
    const name = presetNameDraft.trim();
    if (!name) return;
    try {
      const { startSec: _s, endSec: _e, offsetMs: _o, ...styleConfig } = config;
      const saved = await invoke<StylePreset>('save_preset', {
        name,
        config: styleConfig,
        id: null,
      });
      const updated = await invoke<StylePreset[]>('list_presets');
      setUserPresets(updated);
      setSelectedPresetId(saved.id);
      setSavingPreset(false);
      setPresetNameDraft('');
    } catch (err) {
      setRenderError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDeletePreset = async (id: string) => {
    try {
      await invoke('delete_preset', { id });
      const updated = await invoke<StylePreset[]>('list_presets');
      setUserPresets(updated);
      setSelectedPresetId('builtin_tesify');
    } catch {
      // ignore
    }
  };

  const runPickerSearch = async (q: string, src: 'youtube_music' | 'youtube') => {
    const trimmed = q.trim();
    if (!trimmed) return;
    const myId = ++pickerReqRef.current;
    setPickerLoading(true);
    setPickerError(null);
    try {
      const items = await invoke<AudioSearchCandidate[]>('search_yt_tracks', {
        query: trimmed,
        source: src,
      });
      if (myId !== pickerReqRef.current) return;
      setPickerResults(items);
      if (items.length === 0) {
        setPickerError('Ничего не найдено. Попробуйте другой запрос или вставьте ссылку.');
      }
    } catch (err) {
      if (myId !== pickerReqRef.current) return;
      setPickerError(err instanceof Error ? err.message : String(err));
    } finally {
      if (myId === pickerReqRef.current) setPickerLoading(false);
    }
  };

  const applyPickerLink = async (rawUrl: string) => {
    const myId = ++pickerReqRef.current;
    setPickerLoading(true);
    setPickerError(null);
    try {
      const resolved = await invoke<ResolvedTrackLink>('resolve_track_link', { url: rawUrl.trim() });
      if (myId !== pickerReqRef.current) return;
      setPickerOpen(false);
      await loadAudio({
        title: resolved.title,
        artist: resolved.artist,
        durationSec: resolved.durationSec ?? null,
        videoId: resolved.youtubeVideoId ?? null,
        coverUrl: resolved.coverUrl ?? null,
      });
    } catch (err) {
      if (myId !== pickerReqRef.current) return;
      setPickerError(err instanceof Error ? err.message : String(err));
    } finally {
      if (myId === pickerReqRef.current) setPickerLoading(false);
    }
  };

  const openAudioPicker = () => {
    const defaultQ = `${artist} ${title}`.trim();
    setPickerQuery(defaultQ);
    setPickerError(null);
    setPickerOpen(true);
    if (defaultQ) {
      runPickerSearch(defaultQ, pickerSource);
    }
  };

  const handlePickerSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = pickerQuery.trim();
    if (!trimmed || pickerLoading) return;
    if (isTrackUrlInput(trimmed)) {
      await applyPickerLink(trimmed);
      return;
    }
    await runPickerSearch(trimmed, pickerSource);
  };

  const handlePickerPaste = (e: ClipboardEvent<HTMLInputElement>) => {
    const pasted = e.clipboardData.getData('text').trim();
    if (isTrackUrlInput(pasted)) {
      e.preventDefault();
      setPickerQuery(pasted);
      applyPickerLink(pasted);
    }
  };

  const handlePickCandidate = async (cand: AudioSearchCandidate) => {
    setPickerOpen(false);
    await loadAudio({
      title: cand.title || title,
      artist: cand.artist || artist,
      durationSec: cand.durationSec ? Math.round(cand.durationSec) : durationSec ?? null,
      videoId: cand.videoId,
      coverUrl: cand.thumbnailUrl ?? null,
    });
  };

  useEffect(() => {
    if (!pickerOpen) return;
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') setPickerOpen(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [pickerOpen]);

  // Load cover image + build padded feathered-blur orbit texture (exact TesifyV2 blur(60px) saturate(1.65)!)
  // Drawing inner 160x160 centered inside a 256x256 transparent canvas eliminates ALL sharp diagonal edges!
  useEffect(() => {
    if (!audioInfo?.coverUrl) {
      coverImgRef.current = null;
      orbitTexRef.current = null;
      return;
    }
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      coverImgRef.current = img;
      const inner = 160;
      const pad = 48;
      const total = inner + pad * 2; // 256x256
      const off = document.createElement('canvas');
      off.width = total;
      off.height = total;
      const octx = off.getContext('2d');
      if (octx) {
        const side = Math.min(img.width, img.height);
        const sx = (img.width - side) / 2;
        const sy = (img.height - side) / 2;
        octx.filter = 'blur(18px) saturate(1.65)';
        octx.drawImage(img, sx, sy, side, side, pad, pad, inner, inner);
        orbitTexRef.current = off;
      }
    };
    img.src = audioInfo.coverUrl;
  }, [audioInfo?.coverUrl]);

  // Auto-sync audio when loaded while already playing
  useEffect(() => {
    const el = audioRef.current;
    if (!el || !audioInfo) return;
    el.volume = muted ? 0 : volume;
    if (isPlayingRef.current) {
      el.currentTime = timeRef.current;
      el.play().catch(() => {});
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [audioInfo]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    listen<RenderProgressEvent>('render-progress', (ev) => {
      setRenderProgress(ev.payload);
      if (ev.payload.status === 'done' || ev.payload.status === 'cancelled') {
        setRendering(false);
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    if (audioRef.current) {
      audioRef.current.volume = muted ? 0 : volume;
    }
  }, [muted, volume]);

  // Load persisted custom fonts on mount & register them as FontFace for instant Canvas rendering!
  const registerFontFace = async (f: CustomFontInfo) => {
    try {
      const face = new FontFace(f.name, `url("${f.fontUrl}")`);
      const loaded = await face.load();
      document.fonts.add(loaded);
      setFontRev((r) => r + 1);
    } catch {
      // fallback if already loaded
    }
  };

  useEffect(() => {
    let active = true;
    invoke<CustomFontInfo[]>('list_custom_fonts')
      .then(async (list) => {
        if (!active) return;
        setCustomFonts(list);
        await Promise.all(list.map(registerFontFace));
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const handleAddCustomFont = async () => {
    setFontError(null);
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: 'Шрифты (TTF / OTF)', extensions: ['ttf', 'otf'] }],
      });
      if (!selected || typeof selected !== 'string') return;
      const imported = await invoke<CustomFontInfo>('import_custom_font', {
        sourcePath: selected,
      });
      await registerFontFace(imported);
      setCustomFonts((prev) => {
        const filtered = prev.filter((f) => f.fileName !== imported.fileName);
        return [...filtered, imported].sort((a, b) => a.name.localeCompare(b.name));
      });
      update('fontFamily', imported.name);
    } catch (err) {
      setFontError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDeleteCustomFont = async (font: CustomFontInfo) => {
    try {
      await invoke('delete_custom_font', { fileName: font.fileName });
      setCustomFonts((prev) => prev.filter((f) => f.fileName !== font.fileName));
      if (config.fontFamily === font.name) {
        update('fontFamily', 'Manrope');
      }
    } catch (err) {
      setFontError(err instanceof Error ? err.message : String(err));
    }
  };

  // Precompute TesifyV2 1:1 layout ONLY when typography/geometry changes
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const isPortrait = config.height > config.width;
    const previewW = isPortrait ? 540 : 960;
    const previewH = Math.round((previewW * config.height) / config.width);
    if (canvas.width !== previewW || canvas.height !== previewH) {
      canvas.width = previewW;
      canvas.height = previewH;
    }

    const scaleFactor = Math.min(previewW, previewH) / 1080;
    const hasMeta = config.showCover || config.showTitle || config.showArtist;
    const resolvedAlign: 'left' | 'center' | 'right' = config.textAlign;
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
      editableLines,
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

      // 1. Wrap main vocal words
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

      // 2. Wrap parallel backing vocal sub-line words (smaller font, tight vertical gap!)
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

      // 3. Wrap optional transcription / romanization sub-line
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

      const mainLines = wrappedMain.length;
      const bgLines = wrappedBg.length;
      const romanLines = wrappedRoman.length;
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

      // 4. Wrap optional translation sub-line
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

      const transLines = wrappedTrans.length;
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

    layoutRef.current = {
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
  }, [
    editableLines,
    config.width,
    config.height,
    config.fontFamily,
    config.textScale,
    config.coverScale,
    config.rowGapPx,
    config.lineHeightMult,
    config.bgVocalGapPx,
    config.bgVocalScale,
    config.romanGapPx,
    config.translationGapPx,
    config.columnsGapScale,
    config.textAlign,
    config.showCover,
    config.showTitle,
    config.showArtist,
    config.splitBgVocals,
    config.duetAlignment,
    config.showRomanization,
    config.showTranslation,
    config.introOutroSplit,
    config.offsetMs,
    fontRev,
  ]);

  // 1:1 TesifyV2 60/120fps Canvas preview loop
  useEffect(() => {
    let rafId = 0;
    let lastTs = performance.now();
    let lastUiSync = 0;

    const drawFrame = (now: number) => {
      const dtSec = Math.min(0.1, (now - lastTs) / 1000);
      lastTs = now;

      if (isPlayingRef.current) {
        const el = audioRef.current;
        if (el && audioInfoRef.current && !el.paused && !Number.isNaN(el.currentTime)) {
          timeRef.current = el.currentTime;
        } else {
          timeRef.current += dtSec;
          if (timeRef.current >= totalDurRef.current) {
            timeRef.current = totalDurRef.current;
            setIsPlaying(false);
          }
        }
        if (now - lastUiSync > 90) {
          lastUiSync = now;
          setUiSec(timeRef.current);
        }
      }

      const canvas = canvasRef.current;
      const layout = layoutRef.current;
      const cfg = configRef.current;
      if (canvas && layout) {
        const ctx = canvas.getContext('2d');
        if (ctx) {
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

          const tSec = timeRef.current;
          const hasMeta = cfg.showCover || cfg.showTitle || cfg.showArtist;
          const { coverSplit, lyricsVis } = introOutroProgress(
            tSec,
            firstLyricT,
            lastLyricEndT,
            cfg.introOutroSplit && hasMeta,
          );

          // 1. Background (Transparent / Solid / Gradient / Image / Video / TesifyV2 3-Orbit)
          ctx.save();
          ctx.filter = 'none';
          ctx.globalAlpha = 1;
          ctx.globalCompositeOperation = 'source-over';
          const effBgType: BackgroundType = cfg.transparentBackground ? 'transparent' : cfg.bgType;

          if (effBgType === 'transparent') {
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
          } else if (effBgType === 'solid') {
            ctx.fillStyle = cfg.bgSolidColor || '#121212';
            ctx.fillRect(0, 0, w, h);
          } else if (effBgType === 'gradient') {
            const rad = ((cfg.bgGradientAngle ?? 135) * Math.PI) / 180;
            const dx = Math.sin(rad);
            const dy = -Math.cos(rad);
            const halfW = w * 0.5;
            const halfH = h * 0.5;
            const grad = ctx.createLinearGradient(
              halfW - dx * halfW,
              halfH - dy * halfH,
              halfW + dx * halfW,
              halfH + dy * halfH,
            );
            grad.addColorStop(0, cfg.bgGradientStart || '#1e293b');
            grad.addColorStop(1, cfg.bgGradientEnd || '#0f172a');
            ctx.fillStyle = grad;
            ctx.fillRect(0, 0, w, h);
          } else if (effBgType === 'image' || effBgType === 'video') {
            ctx.fillStyle = cfg.bgSolidColor || '#121212';
            ctx.fillRect(0, 0, w, h);
            const mediaEl = effBgType === 'video' ? bgVideoRef.current : bgImgRef.current;
            let mw = 0;
            let mh = 0;
            if (effBgType === 'video' && mediaEl instanceof HTMLVideoElement) {
              if (mediaEl.readyState >= 2) {
                mw = mediaEl.videoWidth;
                mh = mediaEl.videoHeight;
                if (isPlayingRef.current) {
                  if (mediaEl.paused) mediaEl.play().catch(() => {});
                } else {
                  if (!mediaEl.paused) mediaEl.pause();
                  if (mediaEl.duration > 0) {
                    const targetT = tSec % mediaEl.duration;
                    if (Math.abs(mediaEl.currentTime - targetT) > 0.25) {
                      try {
                        mediaEl.currentTime = targetT;
                      } catch {
                        // ignore seek while loading
                      }
                    }
                  }
                }
              }
            } else if (mediaEl instanceof HTMLImageElement && mediaEl.complete) {
              mw = mediaEl.naturalWidth;
              mh = mediaEl.naturalHeight;
            }
            if (mediaEl && mw > 0 && mh > 0) {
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
              ctx.save();
              const blurPx = Math.max(0, cfg.bgBlurPx) * scaleFactor;
              if (blurPx >= 0.4) {
                ctx.filter = `blur(${blurPx.toFixed(1)}px)`;
                const pad = blurPx * 2.2;
                ctx.drawImage(mediaEl, sx, sy, sw, sh, -pad, -pad, w + pad * 2, h + pad * 2);
              } else {
                ctx.drawImage(mediaEl, sx, sy, sw, sh, 0, 0, w, h);
              }
              ctx.restore();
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
            ctx.fillStyle = '#26353b';
            ctx.fillRect(0, 0, w, h);

            const g1 = ctx.createRadialGradient(w * 0.2, h * 0.3, 0, w * 0.2, h * 0.3, w * 0.65);
            g1.addColorStop(0, '#52626f');
            g1.addColorStop(1, 'rgba(82,98,111,0)');
            ctx.fillStyle = g1;
            ctx.fillRect(0, 0, w, h);

            const g2 = ctx.createRadialGradient(w * 0.85, h * 0.8, 0, w * 0.85, h * 0.8, w * 0.7);
            g2.addColorStop(0, '#345f63');
            g2.addColorStop(1, 'rgba(52,95,99,0)');
            ctx.fillStyle = g2;
            ctx.fillRect(0, 0, w, h);

            const orbitTex = orbitTexRef.current;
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
                const bw = boxW * w;
                const bh = boxH * h;
                const effBw = bw * padRatio;
                const effBh = bh * padRatio;
                const cx = boxL * w + bw * 0.5 + tx * bw;
                const cy = boxT * h + bh * 0.5 + ty * bh;
                ctx.save();
                ctx.globalCompositeOperation = comp;
                ctx.globalAlpha = alpha;
                ctx.translate(cx, cy);
                ctx.rotate((rotDeg * Math.PI) / 180);
                ctx.scale(sc * 1.15, sc * 1.15);
                ctx.drawImage(orbitTex, -effBw * 0.5, -effBh * 0.5, effBw, effBh);
                ctx.restore();
              };

              const p0 = alternatePhase(tSec, 24, false);
              drawOrbit(-0.15, -0.22, 1.15, 1.45, -0.06 + 0.18 * p0, -0.05 + 0.13 * p0, -14 + 36 * p0, 1.1 + 0.15 * p0, 0.85, 'source-over');
              const p1 = alternatePhase(tSec, 29, false);
              drawOrbit(0.3, -0.05, 0.9, 1.3, 0.08 - 0.24 * p1, 0.08 - 0.18 * p1, 20 - 45 * p1, 1.0 + 0.2 * p1, 0.6, 'screen');
              const p2 = alternatePhase(tSec, 33, true);
              drawOrbit(-0.3, 0.3, 0.95, 1.2, -0.06 + 0.18 * p2, -0.05 + 0.13 * p2, -14 + 36 * p2, 1.1 + 0.15 * p2, 0.55, 'soft-light');
            }

            // Shade overlay (`.lyrics-background-shade`)
            const sh1 = ctx.createLinearGradient(0, 0, w * 0.94, h * 0.34);
            sh1.addColorStop(0, 'rgba(7,18,26,0.36)');
            sh1.addColorStop(0.6, 'rgba(7,18,26,0.07)');
            sh1.addColorStop(1, 'rgba(7,18,26,0.17)');
            ctx.fillStyle = sh1;
            ctx.fillRect(0, 0, w, h);

            const sh2 = ctx.createLinearGradient(0, 0, 0, h);
            sh2.addColorStop(0, 'rgba(7,18,26,0.094)');
            sh2.addColorStop(1, 'rgba(7,18,26,0.314)');
            ctx.fillStyle = sh2;
            ctx.fillRect(0, 0, w, h);
          }

          // 2. Cover Art + Title + Artist (Landscape left column OR Portrait 9:16 top header + bottom bar!)
          let portraitTopClip = 0;
          const metaFontStack = `"${cfg.fontFamily}", "Manrope", "Segoe UI", sans-serif`;
          if (hasMeta && isPortrait) {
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
            const titleText = cfg.showTitle ? (titleRef.current || '').trim() : '';
            const artistText = cfg.showArtist ? (artistRef.current || '').trim() : '';

            ctx.font = `800 ${titlePx}px ${metaFontStack}`;
            const titleH = titleText ? wrapStaticLines(ctx, titleText, textMaxW).length * titlePx * 1.24 : 0;
            ctx.font = `500 ${artistPx}px ${metaFontStack}`;
            const artistH = artistText ? wrapStaticLines(ctx, artistText, textMaxW).length * artistPx * 1.3 : 0;
            const taGap = titleH > 0 && artistH > 0 ? Math.max(0, cfg.titleArtistGapPx) * scaleFactor : 0;
            const blockH = titleH + taGap + artistH;
            const headerH = Math.max(miniCard, blockH);

            const coverDy = (h * 0.36 - topY) * (1 - coverSplit);
            const coverSc = 1 + 0.16 * (1 - coverSplit);
            const headerCx = w * 0.5;
            const headerCy = topY + headerH * 0.5;

            ctx.save();
            if (coverSplit < 0.999) {
              ctx.translate(headerCx, headerCy + coverDy);
              ctx.scale(coverSc, coverSc);
              ctx.translate(-headerCx, -headerCy);
            }

            if (cfg.showCover && miniCard > 0) {
              ctx.save();
              ctx.shadowColor = 'rgba(0,0,0,0.24)';
              ctx.shadowBlur = 28 * scaleFactor;
              ctx.shadowOffsetY = 10 * scaleFactor;
              drawRoundedRectPath(ctx, padX, topY, miniCard, miniCard, radius);
              ctx.fillStyle = 'rgba(255,255,255,0.08)';
              ctx.fill();
              ctx.restore();

              const covImg = coverImgRef.current;
              if (covImg) {
                ctx.save();
                drawRoundedRectPath(ctx, padX, topY, miniCard, miniCard, radius);
                ctx.clip();
                const side = Math.min(covImg.width, covImg.height);
                const sx = (covImg.width - side) / 2;
                const sy = (covImg.height - side) / 2;
                ctx.drawImage(covImg, sx, sy, side, side, padX, topY, miniCard, miniCard);
                ctx.restore();
              }
            }

            let curTextY = topY + Math.max(0, (headerH - blockH) * 0.5);
            ctx.save();
            ctx.textBaseline = 'top';
            if (titleText) {
              ctx.fillStyle = '#f8f9f7';
              ctx.font = `800 ${titlePx}px ${metaFontStack}`;
              curTextY = drawWrappedStaticText(ctx, titleText, textX, curTextY, textMaxW, titlePx * 1.24, cfg.metaAlign);
              curTextY += taGap;
            }
            if (artistText) {
              ctx.fillStyle = 'rgba(255,255,255,0.68)';
              ctx.font = `500 ${artistPx}px ${metaFontStack}`;
              drawWrappedStaticText(ctx, artistText, textX, curTextY, textMaxW, artistPx * 1.3, cfg.metaAlign);
            }
            ctx.restore();
            ctx.restore();

            portraitTopClip = topY + headerH + 34 * scaleFactor;

            // Portrait bottom Apple Music progress bar
            const barW = w - padX * 2;
            const barH = Math.max(3, 7 * scaleFactor);
            const barY = h - 108 * scaleFactor;
            const barR = barH * 0.5;
            const prog = Math.max(0, Math.min(1, tSec / Math.max(1, totalDurRef.current)));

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
            const leftLbl = formatClock(tSec);
            const rightLbl = `-${formatClock(Math.max(0, totalDurRef.current - tSec))}`;
            ctx.fillText(leftLbl, padX, barY + barH + 12 * scaleFactor);
            const rw = ctx.measureText(rightLbl).width;
            ctx.fillText(rightLbl, w - padX - rw, barY + barH + 12 * scaleFactor);
            ctx.restore();
          } else if (hasMeta && !isPortrait) {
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
            const titleText = cfg.showTitle ? (titleRef.current || '').trim() : '';
            const artistText = cfg.showArtist ? (artistRef.current || '').trim() : '';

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

            const leftCenterX = leftColX + leftColW * 0.5;
            const coverDx = (w * 0.5 - leftCenterX) * (1 - coverSplit);
            const coverSc = 1 + 0.08 * (1 - coverSplit);
            const pivotX = leftCenterX;
            const pivotY = topY + totalLeftH * 0.5;

            ctx.save();
            if (coverSplit < 0.999) {
              ctx.translate(pivotX + coverDx, pivotY);
              ctx.scale(coverSc, coverSc);
              ctx.translate(-pivotX, -pivotY);
            }

            if (cfg.showCover && cardPx > 0) {
              const radius = Math.min(12 * scaleFactor, cardPx * 0.18);
              ctx.save();
              ctx.shadowColor = 'rgba(0,0,0,0.22)';
              ctx.shadowBlur = 55 * scaleFactor;
              ctx.shadowOffsetY = 18 * scaleFactor;
              drawRoundedRectPath(ctx, cardX, topY, cardPx, cardPx, radius);
              ctx.fillStyle = 'rgba(255,255,255,0.08)';
              ctx.fill();
              ctx.restore();

              const covImg = coverImgRef.current;
              if (covImg) {
                ctx.save();
                drawRoundedRectPath(ctx, cardX, topY, cardPx, cardPx, radius);
                ctx.clip();
                const side = Math.min(covImg.width, covImg.height);
                const sx = (covImg.width - side) / 2;
                const sy = (covImg.height - side) / 2;
                ctx.drawImage(covImg, sx, sy, side, side, cardX, topY, cardPx, cardPx);
                ctx.restore();
              }
            }

            let curY = topY + cardPx + covGap;
            ctx.save();
            ctx.textBaseline = 'top';
            if (titleText) {
              ctx.fillStyle = '#f8f9f7';
              ctx.font = `800 ${titlePx}px ${metaFontStack}`;
              curY = drawWrappedStaticText(ctx, titleText, metaX, curY, metaW, titlePx * 1.32, cfg.metaAlign);
              curY += taGap;
            }
            if (artistText) {
              ctx.fillStyle = 'rgba(255,255,255,0.63)';
              ctx.font = `500 ${artistPx}px ${metaFontStack}`;
              drawWrappedStaticText(ctx, artistText, metaX, curY, metaW, artistPx * 1.45, cfg.metaAlign);
            }
            ctx.restore();
            ctx.restore();
          }

          // 3. Exact TesifyV2 LyricStage!
          if (rows.length > 0 && lyricsVis > 0.004) {
            const lyricsSlideX = !isPortrait && lyricsVis < 0.999
              ? (w * 0.5 - (lyricsX + lyricsW * 0.38)) * 0.55 * (1 - lyricsVis)
              : 0;
            const lyricsSlideY = isPortrait && lyricsVis < 0.999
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

            ctx.font = fontStr;
            const baseOffset = -(rows[0].offsetTop - anchorY);

            const portraitBottomClip = h - 148 * scaleFactor;
            const fadeZone = 110 * scaleFactor;

            const startI = Math.max(0, active - 6);
            const endI = Math.min(rows.length, Math.max(8, active + 10));

            for (let i = startI; i < endI; i++) {
              const row = rows[i];

              let rowTranslateY = baseOffset;
              for (let s = 1; s < rows.length; s++) {
                const delta = -(rows[s].offsetTop - rows[s - 1].offsetTop);
                const delayS = rowStaggerDelayMs(i, s, staggerMs) / 1000;
                const dt = timeS - (cues[s].startS + delayS);
                if (dt <= 0) break;
                if (dt >= transS) rowTranslateY += delta;
                else rowTranslateY += delta * EASE_DRAWER(dt / transS);
              }

              const screenY = row.offsetTop + rowTranslateY + lyricsSlideY;
              if (screenY > h + 100 || screenY + row.height < -140) continue;

              const viewportFade =
                (isPortrait && hasMeta
                  ? Math.min(
                      Math.max(0, Math.min(1, (screenY - portraitTopClip) / fadeZone)),
                      Math.max(0, Math.min(1, (portraitBottomClip - (screenY + row.height)) / fadeZone)),
                    )
                  : 1) * lyricsVis;
              if (viewportFade <= 0.005) continue;

              const op0 = targetOpacity(i, prevActive, row.isCountdown, cfg);
              const op1 = targetOpacity(i, active, row.isCountdown, cfg);
              const rowOpacity = op0 + (op1 - op0) * pOp;
              if (rowOpacity <= 0.005) continue;

              const bl0 = targetBlur(i, prevActive, row.isCountdown, cfg, scaleFactor);
              const bl1 = targetBlur(i, active, row.isCountdown, cfg, scaleFactor);
              const rowBlur = bl0 + (bl1 - bl0) * pBlur;

              const sc0 = targetScale(i, prevActive);
              const sc1 = targetScale(i, active);
              const rowScale = sc0 + (sc1 - sc0) * pScale;

              const isActive = i === active;
              const isPast = i < active;

              const ox = effLyricsX + lyricsW * row.originRatioX;
              const oy = screenY + row.height * 0.5;

              ctx.save();
              ctx.filter = rowBlur >= 0.3 ? `blur(${rowBlur.toFixed(2)}px)` : 'none';
              ctx.translate(ox, oy);
              ctx.scale(rowScale, rowScale);
              ctx.translate(-ox, -oy);

              if (row.isCountdown) {
                const rem = isActive
                  ? Math.max(0, Math.ceil(row.endS - timeS))
                  : isPast
                    ? 0
                    : Math.max(0, Math.ceil(row.endS - Math.max(0, row.startS)));
                const label = `${Math.floor(rem / 60)}:${String(rem % 60).padStart(2, '0')}`;
                const rw = ctx.measureText(label).width;
                const lx =
                  resolvedAlign === 'center'
                    ? effLyricsX + (lyricsW - rw) * 0.5
                    : resolvedAlign === 'right'
                      ? effLyricsX + Math.max(0, lyricsW - rw)
                      : effLyricsX;
                ctx.globalAlpha = rowOpacity * viewportFade;
                ctx.fillStyle = isActive ? (cfg.textColor || '#ffffff') : (cfg.inactiveTextColor || '#ffffff');
                ctx.fillText(label, lx, screenY + Math.max(0, cfg.rowGapPx) * scaleFactor + ascent);
              } else {
                const unsungBase = op0 * 0.55 + (0.29 - op0 * 0.55) * pOp;
                const romanActiveAlpha = op0 * 0.55 * 0.62 + (0.68 - op0 * 0.55 * 0.62) * pOp;
                const inactiveEff0 = prevActive < 0 || i > prevActive ? op0 * 0.55 : op0;
                const inactiveEff1 = isPast ? op1 : op1 * 0.55;
                const inactiveEffOpacity = inactiveEff0 + (inactiveEff1 - inactiveEff0) * pOp;
                const activeColor = cfg.textColor || '#ffffff';
                const inactiveColor = cfg.inactiveTextColor || '#ffffff';
                const glowFactor = Math.max(0, Math.min(2, (cfg.glowIntensity ?? 100) / 100));
                const glowRgba = hexToRgba(cfg.glowColor || '#ffffff', Math.min(0.95, 0.34 * glowFactor));
                const glowBlur = 16 * scaleFactor * (0.75 + 0.25 * glowFactor);
                let curKind: LetterKind = 'main';
                ctx.font = fontStr;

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
                  let useActiveColor = isActive;

                  if (lt.kind === 'roman' || lt.kind === 'translation') {
                    finalAlpha = isActive && mode !== 'line'
                      ? romanActiveAlpha
                      : (mode === 'line' ? rowOpacity : inactiveEffOpacity) * 0.65;
                  } else {
                    const isBg = lt.kind === 'bg';
                    const bgWeight = isBg ? 0.85 : 1;
                    const baseUnsung = unsungBase * bgWeight;
                    const litTarget = isBg ? 0.88 : 1;
                    const liftMult = isBg ? 0.72 : 1;

                    const wordSpan = Math.max(0.001, lt.wordEndS - lt.wordStartS);
                    const wProg = Math.max(0, Math.min(1, (timeS - lt.wordStartS) / wordSpan));
                    const isWordSinging = isActive && timeS >= lt.wordStartS && timeS < lt.wordEndS;

                    if (mode === 'line') {
                      finalAlpha = rowOpacity * bgWeight;
                      addGlow = isActive && glowFactor > 0.01;
                    } else if (!isActive) {
                      finalAlpha = inactiveEffOpacity * bgWeight;
                    } else if (mode === 'word') {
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

                  if (addGlow && glowFactor > 0.01) {
                    ctx.shadowColor = glowRgba;
                    ctx.shadowBlur = glowBlur;
                  } else {
                    ctx.shadowColor = 'transparent';
                    ctx.shadowBlur = 0;
                  }

                  ctx.globalAlpha = Math.max(0, Math.min(1, finalAlpha * viewportFade));
                  ctx.fillStyle = useActiveColor ? activeColor : inactiveColor;
                  ctx.fillText(lt.ch, effLyricsX + lt.x, screenY + lt.y + curAscent + liftY);
                }
                if (curKind !== 'main') ctx.font = fontStr;
              }

              ctx.restore();
            }
          }

          ctx.restore();
        }
      }

      rafId = requestAnimationFrame(drawFrame);
    };

    rafId = requestAnimationFrame(drawFrame);
    return () => cancelAnimationFrame(rafId);
  }, []);

  const togglePlay = async () => {
    const el = audioRef.current;
    if (isPlaying) {
      if (el) el.pause();
      setUiSec(timeRef.current);
      setIsPlaying(false);
    } else {
      if (el && audioInfo) {
        if (Math.abs(el.currentTime - timeRef.current) > 0.15) {
          el.currentTime = timeRef.current;
        }
        try {
          await el.play();
        } catch {
          // fallback
        }
      }
      setIsPlaying(true);
    }
  };

  const handleSeek = (sec: number) => {
    timeRef.current = sec;
    setUiSec(sec);
    if (audioRef.current && audioInfo) {
      audioRef.current.currentTime = sec;
    }
  };

  const handleRender = async () => {
    setRenderError(null);
    setRenderProgress(null);

    try {
      const isAlpha = config.transparentBackground || config.bgType === 'transparent';
      const defaultPath = await invoke<string>('get_default_output_path', {
        title: title || 'lyrics',
        artist: artist || '',
        transparent: isAlpha,
      });
      const chosenPath = await save({
        defaultPath,
        filters: isAlpha
          ? [
              { name: 'MOV ProRes 4444 (Прозрачный фон)', extensions: ['mov'] },
              { name: 'WebM VP9 (Прозрачный фон)', extensions: ['webm'] },
            ]
          : [{ name: 'MP4 Video', extensions: ['mp4'] }],
      });
      if (!chosenPath) return;

      setRendering(true);

      let resolvedAudioPath: string | null = audioInfo?.filePath ?? null;
      let resolvedCoverPath: string | null = audioInfo?.coverPath ?? null;
      if ((config.includeAudio && !resolvedAudioPath) || (config.showCover && !resolvedCoverPath)) {
        const loaded = await loadAudio();
        resolvedAudioPath = resolvedAudioPath ?? loaded?.filePath ?? null;
        resolvedCoverPath = resolvedCoverPath ?? loaded?.coverPath ?? null;
      }

      await invoke<string>('render_lyrics_video', {
        lines: editableLines,
        config: { ...config, transparentBackground: isAlpha },
        audioPath: config.includeAudio ? resolvedAudioPath : null,
        coverPath: resolvedCoverPath,
        title: title || null,
        artist: artist || null,
        durationSec: durationSec ?? null,
        preferredVideoId: audioOverride.videoId ?? null,
        preferredCoverUrl: audioOverride.coverUrl ?? null,
        outputPath: chosenPath,
      });
    } catch (err) {
      setRendering(false);
      const msg = err instanceof Error ? err.message : String(err);
      if (!msg.includes('отменён')) {
        setRenderError(msg);
      }
    }
  };

  const handleAddToQueue = async () => {
    try {
      const isAlpha = config.transparentBackground || config.bgType === 'transparent';
      const defaultPath = await invoke<string>('get_default_output_path', {
        title: title || 'lyrics',
        artist: artist || '',
        transparent: isAlpha,
      });
      const aspectTag = config.height > config.width ? '9x16' : '16x9';
      const shortSide = Math.min(config.width, config.height);
      const qTag = shortSide >= 2160 ? '4K' : shortSide >= 1440 ? '2K' : `${shortSide}p`;
      const suffix = `_${aspectTag}_${qTag}_${config.fps}fps_${Date.now() % 10000}`;
      const dotIdx = defaultPath.lastIndexOf('.');
      const autoPath =
        dotIdx > 0
          ? `${defaultPath.slice(0, dotIdx)}${suffix}${defaultPath.slice(dotIdx)}`
          : `${defaultPath}${suffix}.mp4`;

      const job: BatchRenderJob = {
        id: `job_${Date.now()}_${Math.random().toString(36).slice(2, 7)}`,
        label: `${artist ? `${artist} — ` : ''}${title || 'Трек'}`,
        title: title || 'Трек',
        artist: artist || '',
        durationSec: durationSec ?? null,
        preferredVideoId: audioOverride.videoId ?? null,
        preferredCoverUrl: audioOverride.coverUrl ?? null,
        audioPath: audioInfo?.filePath ?? null,
        coverPath: audioInfo?.coverPath ?? null,
        lines: editableLines.map((l) => ({ ...l })),
        config: { ...config, transparentBackground: isAlpha },
        outputPath: autoPath,
        status: 'queued',
        percent: 0,
      };
      onAddBatchJob(job);
    } catch (err) {
      setRenderError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCancelRender = async () => {
    await invoke('cancel_render');
  };

  const update = <K extends keyof AnimationConfig>(key: K, value: AnimationConfig[K]) => {
    setConfig((prev) => ({ ...prev, [key]: value }));
  };

  return (
    <div className="studio-page">
      <div className="studio-topbar">
        <button type="button" className="pill-btn" onClick={onBack}>
          <ArrowLeft size={15} />
          Назад к поиску
        </button>

        <div className="studio-track-pill">
          <span className="studio-track-title">{title || 'Lyrics Studio'}</span>
          {artist && <span className="studio-track-artist">{artist}</span>}
        </div>

        <div className="studio-audio-status">
          <button
            type="button"
            className="pill-btn"
            onClick={() => setEditorOpen(true)}
            title="Редактор строк, таймингов и Tap-to-Sync"
          >
            <Pencil size={13} />
            <span>Редактор</span>
          </button>

          {audioLoading || audioInfo ? (
            <span
              className={`badge ${audioLoading ? 'plain' : 'word'}`}
              onClick={openAudioPicker}
            >
              <SmoothWidth>
                {audioLoading ? (
                  <>
                    <Loader2 size={12} className="spinner" />
                    <span>Загрузка YT Music...</span>
                  </>
                ) : (
                  <>
                    <Music2 size={12} />
                    <span>
                      {audioInfo!.sourceKind === 'local' ? 'Локально' : 'YT Music'} ·{' '}
                      {formatClock(audioInfo!.durationSec)}
                    </span>
                  </>
                )}
              </SmoothWidth>
            </span>
          ) : (
            <button type="button" className="pill-btn" onClick={openAudioPicker}>
              <RefreshCw size={13} />
              Загрузить аудио
            </button>
          )}
        </div>
      </div>

      {audioInfo && audioInfo.streamUrl && (
        <audio
          ref={audioRef}
          src={audioInfo.streamUrl}
          preload="auto"
          onEnded={() => setIsPlaying(false)}
        />
      )}

      {config.bgType === 'video' && config.bgMediaUrl && (
        <video
          ref={bgVideoRef}
          src={config.bgMediaUrl}
          muted
          loop
          playsInline
          preload="auto"
          style={{ display: 'none' }}
        />
      )}

      <div className="studio-grid">
        <div className="studio-main">
          <div className="preview-shell">
            <canvas
              ref={canvasRef}
              className={`preview-canvas ${config.height > config.width ? 'vertical' : ''}`}
            />
          </div>

          <div className="transport-card">
            <div className="transport-bar">
              <button
                type="button"
                className="play-btn"
                onClick={togglePlay}
                aria-label={isPlaying ? 'Пауза' : 'Воспроизвести'}
              >
                {isPlaying ? <Pause size={16} /> : <Play size={16} />}
              </button>

              <span className="time-label">{formatClock(uiSec)}</span>

              <div className="transport-timeline-slot">
                {(() => {
                  const cues = layoutRef.current?.cues ?? [];
                  const tS = uiSec - config.offsetMs / 1000;
                  const actIdx = activeCueAt(cues, tS);
                  const actCue = actIdx >= 0 ? cues[actIdx] : null;
                  return (
                    <TimelineABBar
                      currentSec={uiSec}
                      totalDurationSec={totalDurationSec}
                      startSec={config.startSec}
                      endSec={config.endSec}
                      activeLineStartSec={actCue && !actCue.isCountdown ? actCue.startS + config.offsetMs / 1000 : null}
                      activeLineEndSec={actCue && !actCue.isCountdown ? actCue.endS + config.offsetMs / 1000 : null}
                      onSeek={handleSeek}
                      onChangeRange={(s, e) =>
                        setConfig((prev) => ({ ...prev, startSec: s, endSec: e }))
                      }
                    />
                  );
                })()}
              </div>

              <span className="time-label">{formatClock(totalDurationSec)}</span>

              <button
                type="button"
                className="icon-btn"
                onClick={() => setMuted((m) => !m)}
                title={muted ? 'Включить звук' : 'Выключить звук'}
              >
                {muted ? <VolumeX size={16} /> : <Volume2 size={16} />}
              </button>
              <input
                type="range"
                className="vol-slider"
                min={0}
                max={1}
                step={0.05}
                value={muted ? 0 : volume}
                onChange={(e) => {
                  setMuted(false);
                  setVolume(Number(e.target.value));
                }}
              />
            </div>
          </div>

          {audioError && <div className="studio-note warn">{audioError}</div>}

          <div className="render-card">
            <div className="render-row">
              <div className="render-presets">
                <SegmentedControl
                  options={ASPECT_OPTIONS}
                  value={config.height > config.width ? 'portrait' : 'landscape'}
                  onChange={(aspect) => {
                    const shortSide = Math.min(config.width, config.height);
                    const longSide = Math.max(config.width, config.height);
                    setConfig((p) => ({
                      ...p,
                      width: aspect === 'portrait' ? shortSide : longSide,
                      height: aspect === 'portrait' ? longSide : shortSide,
                    }));
                  }}
                  compact
                  darkIndicator
                  disabled={rendering}
                  ariaLabel="Соотношение сторон"
                />
                <SegmentedControl
                  options={QUALITY_OPTIONS}
                  value={
                    QUALITY_TIERS.find((q) => q.shortSide === Math.min(config.width, config.height))?.id ??
                    '1080p'
                  }
                  onChange={(qid) => {
                    const q = QUALITY_TIERS.find((t) => t.id === qid) ?? QUALITY_TIERS[1];
                    const portrait = config.height > config.width;
                    setConfig((p) => ({
                      ...p,
                      width: portrait ? q.shortSide : q.longSide,
                      height: portrait ? q.longSide : q.shortSide,
                    }));
                  }}
                  compact
                  darkIndicator
                  disabled={rendering}
                  ariaLabel="Разрешение"
                />
                <SegmentedControl
                  options={FPS_SEG_OPTIONS}
                  value={config.fps as 30 | 60 | 120}
                  onChange={(f) => update('fps', f)}
                  compact
                  darkIndicator
                  disabled={rendering}
                  ariaLabel="Частота кадров"
                />
              </div>

              <div className="render-cta-group">
                <button
                  type="button"
                  className="pill-btn queue-add-btn"
                  disabled={rendering || batchRunning}
                  onClick={handleAddToQueue}
                  title="Добавить текущие настройки и отрезок в пакетную очередь рендера"
                >
                  <Layers size={14} />
                  <span>+ В очередь</span>
                </button>

                <button
                  type="button"
                  className={`render-action-btn ${rendering ? 'cancel' : ''}`}
                  disabled={batchRunning}
                  onClick={rendering ? handleCancelRender : handleRender}
                >
                  <SmoothWidth>
                    {rendering ? (
                      <>
                        <Square size={13} />
                        <span>Отмена</span>
                      </>
                    ) : (
                      <>
                        <Film size={15} />
                        <span>
                          {config.transparentBackground || config.bgType === 'transparent'
                            ? 'Рендер Alpha'
                            : 'Рендерить (Rust)'}
                        </span>
                      </>
                    )}
                  </SmoothWidth>
                </button>
              </div>
            </div>

            <div className={`render-progress-collapse ${renderProgress ? 'open' : ''}`} aria-hidden={!renderProgress}>
              <div className="render-progress-inner">
                {renderProgress && (
                  <div className="render-progress">
                    <div className="progress-track">
                      <div
                        className="progress-fill"
                        style={{ width: `${Math.min(100, renderProgress.percent)}%` }}
                      />
                    </div>
                    <div className="progress-meta">
                      <span>
                        {renderProgress.status === 'done'
                          ? 'Готово'
                          : renderProgress.message ||
                            `Кадр ${renderProgress.frame} / ${renderProgress.totalFrames}`}
                      </span>
                      <span>
                        {renderProgress.percent.toFixed(0)}% · {renderProgress.fps.toFixed(1)} fps
                      </span>
                    </div>

                    {renderProgress.status === 'done' && (
                      <div className="done-actions">
                        <button
                          type="button"
                          className="pill-btn"
                          onClick={() => openPath(renderProgress.outputPath)}
                        >
                          <Play size={13} />
                          Открыть видео
                        </button>
                        <button
                          type="button"
                          className="pill-btn"
                          onClick={() => revealItemInDir(renderProgress.outputPath)}
                        >
                          <FolderOpen size={13} />
                          Показать в папке
                        </button>
                      </div>
                    )}
                  </div>
                )}
              </div>
            </div>

            {renderError && <div className="studio-note error">{renderError}</div>}
          </div>

          <RenderQueuePanel
            jobs={batchJobs}
            running={batchRunning}
            onStartQueue={onStartBatch}
            onCancelQueue={onCancelBatch}
            onRemoveJob={onRemoveBatchJob}
            onClearDone={onClearDoneBatch}
            onOpenOutput={(p) => revealItemInDir(p)}
          />
        </div>

        <aside className="studio-controls">
          <div className="preset-bar">
            <div className="preset-bar-row">
              <Bookmark size={13} className="preset-icon" />
              <select
                className="select-pill preset-select"
                value={selectedPresetId}
                onChange={(e) => handleSelectPreset(e.target.value)}
                aria-label="Пресет настроек"
              >
                <optgroup label="Готовые пресеты">
                  {BUILTIN_PRESETS.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </optgroup>
                {userPresets.length > 0 && (
                  <optgroup label="Мои пресеты">
                    {userPresets.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </optgroup>
                )}
              </select>
              <button
                type="button"
                className="icon-btn"
                onClick={() => setSavingPreset((v) => !v)}
                title="Сохранить текущие настройки как пресет"
                aria-label="Сохранить пресет"
              >
                <Save size={14} />
              </button>
              {userPresets.some((p) => p.id === selectedPresetId) && (
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => handleDeletePreset(selectedPresetId)}
                  title="Удалить пресет"
                  aria-label="Удалить пресет"
                >
                  <Trash2 size={14} />
                </button>
              )}
            </div>

            {savingPreset && (
              <div className="preset-save-row">
                <input
                  type="text"
                  className="extra-input"
                  placeholder="Название пресета..."
                  value={presetNameDraft}
                  autoFocus
                  onChange={(e) => setPresetNameDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') handleSavePreset();
                    if (e.key === 'Escape') setSavingPreset(false);
                  }}
                />
                <button type="button" className="pill-btn" onClick={handleSavePreset}>
                  <Check size={13} />
                </button>
              </div>
            )}
          </div>

          <div className="controls-header">
            <SegmentedControl
              options={TAB_OPTIONS}
              value={tab}
              onChange={setTab}
              full
              ariaLabel="Раздел настроек"
            />
          </div>

          <div className="controls-body">
            {tab === 'motion' && (
              <>
                <div className="control-field">
                  <div className="control-label">
                    <span>Режим подсветки (TesifyV2)</span>
                  </div>
                  <SegmentedControl
                    options={ANIM_MODE_OPTIONS}
                    value={config.animationMode}
                    onChange={(v) => update('animationMode', v)}
                    full
                    ariaLabel="Режим подсветки"
                  />
                </div>

                <label className="toggle-row">
                  <span>Въезд обложки и текста (интро/аутро)</span>
                  <input
                    type="checkbox"
                    checked={config.introOutroSplit}
                    onChange={(e) => {
                      const next = e.target.checked;
                      update('introOutroSplit', next);
                      if (next && !isPlayingRef.current) {
                        handleSeek(0);
                      }
                    }}
                  />
                </label>

                <SliderControl
                  label="Переход строк (--ease-drawer)"
                  value={config.rowTransitionMs}
                  min={240}
                  max={1200}
                  step={20}
                  display={`${config.rowTransitionMs} ms`}
                  onChange={(v) => update('rowTransitionMs', v)}
                />
                <SliderControl
                  label="Каскад строк (stagger)"
                  value={config.rowStaggerMs}
                  min={0}
                  max={140}
                  step={5}
                  display={`${config.rowStaggerMs} ms`}
                  onChange={(v) => update('rowStaggerMs', v)}
                />
                <SliderControl
                  label="Макс. блюр дальних строк"
                  value={config.maxLineBlurPx}
                  min={0}
                  max={12}
                  step={0.5}
                  display={`${config.maxLineBlurPx.toFixed(1)} px`}
                  onChange={(v) => update('maxLineBlurPx', v)}
                />
                <SliderControl
                  label="Мин. прозрачность спетых строк"
                  value={config.pastMinOpacity}
                  min={0}
                  max={0.5}
                  step={0.02}
                  display={`${Math.round(config.pastMinOpacity * 100)}%`}
                  onChange={(v) => update('pastMinOpacity', v)}
                />
                <SliderControl
                  label="Прозрачность будущих строк"
                  value={config.upcomingBaseOpacity}
                  min={0.25}
                  max={0.85}
                  step={0.02}
                  display={`${Math.round(config.upcomingBaseOpacity * 100)}%`}
                  onChange={(v) => update('upcomingBaseOpacity', v)}
                />
              </>
            )}

            {tab === 'style' && (
              <>
                <label className="toggle-row">
                  <span>Показывать обложку</span>
                  <input
                    type="checkbox"
                    checked={config.showCover}
                    onChange={(e) => update('showCover', e.target.checked)}
                  />
                </label>

                <label className="toggle-row">
                  <span>Показывать название песни</span>
                  <input
                    type="checkbox"
                    checked={config.showTitle}
                    onChange={(e) => update('showTitle', e.target.checked)}
                  />
                </label>

                <label className="toggle-row">
                  <span>Показывать автора</span>
                  <input
                    type="checkbox"
                    checked={config.showArtist}
                    onChange={(e) => update('showArtist', e.target.checked)}
                  />
                </label>

                <div className="control-section-title">Фон и цвета</div>

                <div className="control-field">
                  <div className="control-label">
                    <span>Тип фона</span>
                  </div>
                  <SegmentedControl
                    options={BG_TYPE_OPTIONS}
                    value={config.transparentBackground ? 'transparent' : config.bgType === 'video' ? 'image' : config.bgType}
                    onChange={(v) => {
                      if (v === 'transparent') {
                        setConfig((p) => ({ ...p, bgType: 'transparent', transparentBackground: true }));
                      } else if (v === 'image') {
                        setConfig((p) => ({
                          ...p,
                          bgType: p.bgMediaPath ? bgMediaKind : 'image',
                          transparentBackground: false,
                        }));
                      } else {
                        setConfig((p) => ({
                          ...p,
                          bgType: v,
                          transparentBackground: false,
                          animatedBackground: v === 'orbits' ? true : p.animatedBackground,
                        }));
                      }
                    }}
                    compact
                    full
                    ariaLabel="Тип фона"
                  />
                </div>

                {config.bgType === 'orbits' && !config.transparentBackground && (
                  <label className="toggle-row">
                    <span>Живой фон из обложки (3 орбиты)</span>
                    <input
                      type="checkbox"
                      checked={config.animatedBackground}
                      onChange={(e) => update('animatedBackground', e.target.checked)}
                    />
                  </label>
                )}

                {config.bgType === 'solid' && !config.transparentBackground && (
                  <div className="color-row">
                    <span>Цвет фона</span>
                    <label className="color-chip">
                      <input
                        type="color"
                        value={config.bgSolidColor}
                        onChange={(e) => update('bgSolidColor', e.target.value)}
                      />
                      <span>{config.bgSolidColor.toUpperCase()}</span>
                    </label>
                  </div>
                )}

                {config.bgType === 'gradient' && !config.transparentBackground && (
                  <>
                    <div className="color-pair-row">
                      <label className="color-chip">
                        <input
                          type="color"
                          value={config.bgGradientStart}
                          onChange={(e) => update('bgGradientStart', e.target.value)}
                        />
                        <span>Цвет 1</span>
                      </label>
                      <label className="color-chip">
                        <input
                          type="color"
                          value={config.bgGradientEnd}
                          onChange={(e) => update('bgGradientEnd', e.target.value)}
                        />
                        <span>Цвет 2</span>
                      </label>
                    </div>
                    <SliderControl
                      label="Угол градиента"
                      value={config.bgGradientAngle}
                      min={0}
                      max={360}
                      step={5}
                      display={`${config.bgGradientAngle}°`}
                      onChange={(v) => update('bgGradientAngle', v)}
                    />
                  </>
                )}

                {(config.bgType === 'image' || config.bgType === 'video') && !config.transparentBackground && (
                  <>
                    <button
                      type="button"
                      className="pill-btn full-width"
                      onClick={handleLoadLocalBackground}
                    >
                      <ImageIcon size={13} />
                      <span>{bgMediaName ? `Фон: ${bgMediaName}` : 'Выбрать фото или видео с диска'}</span>
                    </button>
                    <SliderControl
                      label="Размытие фона"
                      value={config.bgBlurPx}
                      min={0}
                      max={40}
                      step={1}
                      display={`${config.bgBlurPx} px`}
                      onChange={(v) => update('bgBlurPx', v)}
                    />
                    <SliderControl
                      label="Затемнение фона"
                      value={config.bgDimOpacity}
                      min={0}
                      max={0.9}
                      step={0.05}
                      display={`${Math.round(config.bgDimOpacity * 100)}%`}
                      onChange={(v) => update('bgDimOpacity', v)}
                    />
                  </>
                )}

                <div className="color-grid">
                  <div className="color-row">
                    <span>Активный текст</span>
                    <label className="color-chip">
                      <input
                        type="color"
                        value={config.textColor}
                        onChange={(e) => update('textColor', e.target.value)}
                      />
                    </label>
                  </div>
                  <div className="color-row">
                    <span>Неактивный</span>
                    <label className="color-chip">
                      <input
                        type="color"
                        value={config.inactiveTextColor}
                        onChange={(e) => update('inactiveTextColor', e.target.value)}
                      />
                    </label>
                  </div>
                  <div className="color-row">
                    <span>Свечение (Glow)</span>
                    <label className="color-chip">
                      <input
                        type="color"
                        value={config.glowColor}
                        onChange={(e) => update('glowColor', e.target.value)}
                      />
                    </label>
                  </div>
                </div>

                <SliderControl
                  label="Сила свечения букв"
                  value={config.glowIntensity}
                  min={0}
                  max={200}
                  step={5}
                  display={`${config.glowIntensity}%`}
                  onChange={(v) => update('glowIntensity', v)}
                />

                <div className="control-section-title">Вокал, транскрипция и перевод</div>

                <label className="toggle-row">
                  <span>Бэк-вокал в скобках подстрочкой</span>
                  <input
                    type="checkbox"
                    checked={config.splitBgVocals}
                    onChange={(e) => update('splitBgVocals', e.target.checked)}
                  />
                </label>

                <label className="toggle-row">
                  <span>Дуэты (второй вокал справа)</span>
                  <input
                    type="checkbox"
                    checked={config.duetAlignment}
                    onChange={(e) => update('duetAlignment', e.target.checked)}
                  />
                </label>

                <label className="toggle-row">
                  <span>Транскрипция под строкой</span>
                  <input
                    type="checkbox"
                    checked={config.showRomanization}
                    onChange={(e) => update('showRomanization', e.target.checked)}
                  />
                </label>

                <label className="toggle-row">
                  <span>Перевод под строкой (бесплатно)</span>
                  <input
                    type="checkbox"
                    checked={config.showTranslation}
                    onChange={(e) => update('showTranslation', e.target.checked)}
                  />
                </label>

                {config.showTranslation && (
                  <div className="control-field">
                    <div className="font-row">
                      <select
                        className="select-pill"
                        value={config.translationLang}
                        onChange={(e) => {
                          const lang = e.target.value;
                          update('translationLang', lang);
                          translatedLangRef.current = null;
                        }}
                      >
                        {TRANSLATION_LANGS.map((l) => (
                          <option key={l.code} value={l.code}>
                            {l.label}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        className="pill-btn font-add-btn"
                        disabled={translating}
                        onClick={() => runTranslation(config.translationLang, true)}
                      >
                        {translating ? <Loader2 size={13} className="spinner" /> : <Languages size={13} />}
                        <span>{translating ? 'Перевод...' : 'Перевести'}</span>
                      </button>
                    </div>
                    {translateError && <div className="studio-note error">{translateError}</div>}
                  </div>
                )}

                <div className="control-field">
                  <div className="control-label">
                    <span>Шрифт</span>
                  </div>
                  <div className="font-row">
                    <select
                      className="select-pill"
                      value={config.fontFamily}
                      onChange={(e) => update('fontFamily', e.target.value)}
                    >
                      {customFonts.length > 0 && (
                        <optgroup label="Мои шрифты">
                          {customFonts.map((f) => (
                            <option key={f.fileName} value={f.name}>
                              {f.name}
                            </option>
                          ))}
                        </optgroup>
                      )}
                      <optgroup label="Встроенные">
                        <option value="Manrope">Manrope (TesifyV2)</option>
                        <option value="Segoe UI">Segoe UI</option>
                        <option value="Arial">Arial</option>
                        <option value="Calibri">Calibri</option>
                        <option value="Verdana">Verdana</option>
                        <option value="Georgia">Georgia</option>
                      </optgroup>
                    </select>
                    <button
                      type="button"
                      className="pill-btn font-add-btn"
                      onClick={handleAddCustomFont}
                      title="Добавить шрифт (.ttf / .otf)"
                    >
                      <Plus size={14} />
                      <span>Шрифт</span>
                    </button>
                    {(() => {
                      const activeCustom = customFonts.find((f) => f.name === config.fontFamily);
                      return activeCustom ? (
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => handleDeleteCustomFont(activeCustom)}
                          title="Удалить сохранённый шрифт"
                          aria-label="Удалить шрифт"
                        >
                          <Trash2 size={14} />
                        </button>
                      ) : null;
                    })()}
                  </div>
                  {fontError && <div className="studio-note error">{fontError}</div>}
                </div>

                <div className="control-field">
                  <div className="control-label">
                    <span>Выравнивание текста</span>
                  </div>
                  <SegmentedControl
                    options={ALIGN_OPTIONS}
                    value={config.textAlign}
                    onChange={(v) => update('textAlign', v)}
                    full
                    ariaLabel="Выравнивание текста"
                  />
                </div>

                {(config.showTitle || config.showArtist) && (
                  <div className="control-field">
                    <div className="control-label">
                      <span>Выравнивание названия и автора</span>
                    </div>
                    <SegmentedControl
                      options={ALIGN_OPTIONS}
                      value={config.metaAlign}
                      onChange={(v) => update('metaAlign', v)}
                      full
                      ariaLabel="Выравнивание названия и автора"
                    />
                  </div>
                )}

                <SliderControl
                  label="Размер текста песни"
                  value={config.textScale}
                  min={50}
                  max={240}
                  step={5}
                  display={`${config.textScale}%`}
                  onChange={(v) => update('textScale', v)}
                />
                {config.showCover && (
                  <SliderControl
                    label="Размер обложки"
                    value={config.coverScale}
                    min={40}
                    max={200}
                    step={5}
                    display={`${config.coverScale}%`}
                    onChange={(v) => update('coverScale', v)}
                  />
                )}
                {config.showTitle && (
                  <SliderControl
                    label="Размер названия песни"
                    value={config.titleScale}
                    min={50}
                    max={220}
                    step={5}
                    display={`${config.titleScale}%`}
                    onChange={(v) => update('titleScale', v)}
                  />
                )}
                {config.showArtist && (
                  <SliderControl
                    label="Размер автора"
                    value={config.artistScale}
                    min={50}
                    max={220}
                    step={5}
                    display={`${config.artistScale}%`}
                    onChange={(v) => update('artistScale', v)}
                  />
                )}

                <div className="control-section-title">Отступы и интервалы</div>

                <SliderControl
                  label="Расстояние между строками"
                  value={config.rowGapPx}
                  min={0}
                  max={48}
                  step={1}
                  display={`${config.rowGapPx} px`}
                  onChange={(v) => update('rowGapPx', v)}
                />

                <SliderControl
                  label="Межстрочный интервал"
                  value={config.lineHeightMult}
                  min={1.0}
                  max={2.0}
                  step={0.05}
                  display={`${config.lineHeightMult.toFixed(2)}×`}
                  onChange={(v) => update('lineHeightMult', v)}
                />

                {config.splitBgVocals && (
                  <>
                    <SliderControl
                      label="Отступ до бэк-вокала"
                      value={config.bgVocalGapPx}
                      min={-12}
                      max={32}
                      step={1}
                      display={`${config.bgVocalGapPx > 0 ? '+' : ''}${config.bgVocalGapPx} px`}
                      onChange={(v) => update('bgVocalGapPx', v)}
                    />
                    <SliderControl
                      label="Размер бэк-вокала"
                      value={config.bgVocalScale}
                      min={45}
                      max={100}
                      step={2}
                      display={`${config.bgVocalScale}%`}
                      onChange={(v) => update('bgVocalScale', v)}
                    />
                  </>
                )}

                {config.showRomanization && (
                  <SliderControl
                    label="Отступ до транскрипции"
                    value={config.romanGapPx}
                    min={-8}
                    max={28}
                    step={1}
                    display={`${config.romanGapPx > 0 ? '+' : ''}${config.romanGapPx} px`}
                    onChange={(v) => update('romanGapPx', v)}
                  />
                )}

                {config.showTranslation && (
                  <SliderControl
                    label="Отступ до перевода"
                    value={config.translationGapPx}
                    min={-8}
                    max={28}
                    step={1}
                    display={`${config.translationGapPx > 0 ? '+' : ''}${config.translationGapPx} px`}
                    onChange={(v) => update('translationGapPx', v)}
                  />
                )}

                {config.showCover && (config.showTitle || config.showArtist) && (
                  <SliderControl
                    label="Отступ от обложки до названия"
                    value={config.coverMetaGapPx}
                    min={0}
                    max={72}
                    step={2}
                    display={`${config.coverMetaGapPx} px`}
                    onChange={(v) => update('coverMetaGapPx', v)}
                  />
                )}

                {config.showTitle && config.showArtist && (
                  <SliderControl
                    label="Отступ между названием и автором"
                    value={config.titleArtistGapPx}
                    min={0}
                    max={40}
                    step={1}
                    display={`${config.titleArtistGapPx} px`}
                    onChange={(v) => update('titleArtistGapPx', v)}
                  />
                )}

                {(config.showCover || config.showTitle || config.showArtist) &&
                  config.width >= config.height && (
                    <SliderControl
                      label="Отступ между обложкой и текстом"
                      value={config.columnsGapScale}
                      min={0}
                      max={220}
                      step={5}
                      display={`${config.columnsGapScale}%`}
                      onChange={(v) => update('columnsGapScale', v)}
                    />
                  )}
              </>
            )}

            {tab === 'export' && (
              <>
                <SliderControl
                  label="Сдвиг синхронизации"
                  value={config.offsetMs}
                  min={-2000}
                  max={2000}
                  step={25}
                  display={`${config.offsetMs > 0 ? '+' : ''}${config.offsetMs} ms`}
                  onChange={(v) => update('offsetMs', v)}
                />

                <div className="control-field">
                  <div className="control-label">
                    <span>Отрезок для рендера (сек, пусто = весь трек)</span>
                  </div>
                  <div className="trim-row">
                    <input
                      type="number"
                      className="extra-input"
                      placeholder="Начало (0)"
                      min={0}
                      max={totalDurationSec}
                      value={config.startSec ?? ''}
                      onChange={(e) =>
                        update('startSec', e.target.value === '' ? null : Number(e.target.value))
                      }
                    />
                    <input
                      type="number"
                      className="extra-input"
                      placeholder={`Конец (${Math.round(totalDurationSec)})`}
                      min={0}
                      max={totalDurationSec}
                      value={config.endSec ?? ''}
                      onChange={(e) =>
                        update('endSec', e.target.value === '' ? null : Number(e.target.value))
                      }
                    />
                  </div>
                </div>

                <label className="toggle-row">
                  <span>Добавить аудио в видео</span>
                  <input
                    type="checkbox"
                    checked={config.includeAudio}
                    onChange={(e) => update('includeAudio', e.target.checked)}
                  />
                </label>

                <div className="control-section-title">Свои файлы с диска</div>

                <div className="local-io-grid">
                  <button type="button" className="pill-btn" onClick={handleLoadLocalAudio}>
                    <Upload size={13} />
                    <span>Аудио (.mp3/.wav)</span>
                  </button>
                  <button type="button" className="pill-btn" onClick={handleLoadLocalCover}>
                    <ImageIcon size={13} />
                    <span>Своя обложка</span>
                  </button>
                  <button type="button" className="pill-btn full-span" onClick={handleImportLyricsFile}>
                    <FileText size={13} />
                    <span>Импорт текста (.lrc / .ttml / .srt)</span>
                  </button>
                </div>

                <div className="control-section-title">Экспорт караоке-субтитров</div>

                <div className="sub-export-row">
                  <button type="button" className="pill-btn" onClick={() => handleExportSubtitles('ass')}>
                    <Download size={12} />
                    <span>.ASS (\kf)</span>
                  </button>
                  <button type="button" className="pill-btn" onClick={() => handleExportSubtitles('srt')}>
                    <Download size={12} />
                    <span>.SRT</span>
                  </button>
                  <button type="button" className="pill-btn" onClick={() => handleExportSubtitles('lrc')}>
                    <Download size={12} />
                    <span>.LRC</span>
                  </button>
                </div>
                {subExportMsg && <div className="studio-note">{subExportMsg}</div>}

                <button
                  type="button"
                  className="pill-btn full-width"
                  onClick={() => {
                    setConfig(DEFAULT_ANIMATION_CONFIG);
                    setSelectedPresetId('builtin_tesify');
                  }}
                >
                  <RotateCcw size={13} />
                  Сбросить к стандарту TesifyV2
                </button>
              </>
            )}
          </div>
        </aside>
      </div>

      {pickerOpen && (
        <div className="audio-modal-backdrop" onClick={() => setPickerOpen(false)}>
          <div className="audio-modal" onClick={(e) => e.stopPropagation()}>
            <div className="audio-modal-head">
              <span className="audio-modal-title">Выбрать аудио</span>
              <button
                type="button"
                className="icon-btn"
                onClick={() => setPickerOpen(false)}
                aria-label="Закрыть"
              >
                <X size={16} />
              </button>
            </div>

            <form className="audio-modal-search" onSubmit={handlePickerSubmit}>
              <div className="audio-modal-input-wrap">
                <Search size={15} className="search-icon" />
                <input
                  type="text"
                  className="audio-modal-input"
                  value={pickerQuery}
                  onChange={(e) => setPickerQuery(e.target.value)}
                  onPaste={handlePickerPaste}
                  placeholder="Поиск или ссылка Spotify / YouTube..."
                  autoFocus
                />
                <span className={`reveal-slot compact ${pickerQuery ? 'open' : ''}`}>
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => setPickerQuery('')}
                    aria-label="Очистить"
                    tabIndex={pickerQuery ? 0 : -1}
                  >
                    <X size={14} />
                  </button>
                </span>
              </div>
              <button
                type="submit"
                className={`submit-btn ${pickerLoading ? 'is-loading' : ''}`}
                disabled={!pickerQuery.trim() || pickerLoading}
                aria-label={pickerLoading ? 'Поиск...' : 'Найти'}
              >
                <span className="submit-btn-label">Найти</span>
                <span className="submit-btn-spinner" aria-hidden={!pickerLoading}>
                  <Loader2 size={15} className="spinner" />
                </span>
              </button>
            </form>

            <SegmentedControl
              options={PICKER_SOURCE_OPTIONS}
              value={pickerSource}
              onChange={(src) => {
                setPickerSource(src);
                if (pickerQuery.trim() && !isTrackUrlInput(pickerQuery)) {
                  runPickerSearch(pickerQuery, src);
                }
              }}
              full
              ariaLabel="Источник аудио"
            />

            <div className="picker-local-row">
              <button type="button" className="pill-btn" onClick={handleLoadLocalAudio}>
                <Upload size={13} />
                <span>Загрузить аудио с диска</span>
              </button>
              <button type="button" className="pill-btn" onClick={handleLoadLocalCover}>
                <ImageIcon size={13} />
                <span>Своя обложка</span>
              </button>
            </div>

            {pickerError && <div className="studio-note error">{pickerError}</div>}

            <div className="audio-modal-results">
              {pickerLoading && pickerResults.length === 0 ? (
                <div className="audio-modal-empty">
                  <Loader2 size={16} className="spinner" />
                  <span>Поиск...</span>
                </div>
              ) : (
                pickerResults.map((cand) => {
                  const isCurrent = audioInfo?.videoId === cand.videoId;
                  return (
                    <button
                      key={cand.videoId}
                      type="button"
                      className={`audio-result-row ${isCurrent ? 'current' : ''}`}
                      onClick={() => handlePickCandidate(cand)}
                    >
                      {cand.thumbnailUrl ? (
                        <img src={cand.thumbnailUrl} alt="" className="audio-result-thumb" />
                      ) : (
                        <div className="audio-result-thumb placeholder">
                          <Music2 size={15} />
                        </div>
                      )}
                      <div className="audio-result-info">
                        <span className="audio-result-title">{cand.title}</span>
                        <span className="audio-result-sub">{cand.artist || 'YouTube'}</span>
                      </div>
                      <div className="audio-result-right">
                        {cand.durationSec ? (
                          <span className="audio-result-dur">{formatClock(cand.durationSec)}</span>
                        ) : null}
                        {isCurrent && <Check size={14} className="audio-result-check" />}
                      </div>
                    </button>
                  );
                })
              )}
            </div>
          </div>
        </div>
      )}

      <LyricsEditorModal
        open={editorOpen}
        lines={editableLines}
        currentTimeSec={uiSec}
        isPlaying={isPlaying}
        onTogglePlay={togglePlay}
        onSeek={handleSeek}
        onChangeLines={setEditableLines}
        onClose={() => setEditorOpen(false)}
      />
    </div>
  );
}

function SliderControl({
  label,
  value,
  min,
  max,
  step,
  display,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  display: string;
  onChange: (val: number) => void;
}) {
  return (
    <div className="control-field">
      <div className="control-label">
        <span>{label}</span>
        <span className="control-val">{display}</span>
      </div>
      <input
        type="range"
        className="studio-slider"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
      />
    </div>
  );
}
