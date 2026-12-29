import { useEffect, useRef, useState } from 'react';
import {
  AlignLeft,
  AlignRight,
  Clock,
  Disc3,
  Pause,
  Play,
  Plus,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import type { LyricLine, LyricWord } from '../types';

interface LyricsEditorModalProps {
  open: boolean;
  lines: LyricLine[];
  currentTimeSec: number;
  isPlaying: boolean;
  onTogglePlay: () => void;
  onSeek: (sec: number) => void;
  onChangeLines: (next: LyricLine[]) => void;
  onClose: () => void;
}

function fmtMs(ms: number): string {
  const safe = Math.max(0, Math.round(ms));
  const min = Math.floor(safe / 60000);
  const sec = Math.floor((safe % 60000) / 1000);
  const cs = Math.floor((safe % 1000) / 10);
  return `${String(min).padStart(2, '0')}:${String(sec).padStart(2, '0')}.${String(cs).padStart(2, '0')}`;
}

function parseMs(val: string, fallback: number): number {
  const s = val.trim();
  const m = /^(\d{1,3}):(\d{2})(?:[.,](\d{1,3}))?$/.exec(s);
  if (m) {
    const min = Number(m[1]);
    const sec = Number(m[2]);
    const fracRaw = m[3] ?? '0';
    const frac =
      fracRaw.length === 1
        ? Number(fracRaw) * 100
        : fracRaw.length === 2
          ? Number(fracRaw) * 10
          : Number(fracRaw);
    return (min * 60 + sec) * 1000 + frac;
  }
  const num = Number(s.replace(',', '.'));
  if (Number.isFinite(num) && num >= 0) {
    return Math.round(num * 1000);
  }
  return fallback;
}

function rebuildWordsForEditedText(line: LyricLine, newText: string, nextStartMs?: number): LyricWord[] {
  const tokens = newText.trim().split(/\s+/).filter(Boolean);
  if (tokens.length === 0) return [];
  // Keep word-sync intact when word count didn't change
  if (line.words.length === tokens.length && line.words.length > 0) {
    return line.words.map((w, i) => ({
      ...w,
      text: tokens[i],
    }));
  }
  if (line.words.length === 0) return [];
  const start = line.timeMs;
  const end = Math.max(
    start + 400,
    line.endMs ?? line.words[line.words.length - 1]?.endMs ?? nextStartMs ?? start + 3000,
  );
  const span = end - start;
  const totalChars = Math.max(1, tokens.reduce((acc, t) => acc + t.length, 0));
  let acc = 0;
  return tokens.map((tok) => {
    const ws = Math.round(start + (span * acc) / totalChars);
    acc += tok.length;
    const we = Math.max(ws + 60, Math.round(start + (span * acc) / totalChars));
    return { startMs: ws, endMs: we, text: tok };
  });
}

function shiftLineTimes(line: LyricLine, deltaMs: number): LyricLine {
  const nextStart = Math.max(0, line.timeMs + deltaMs);
  const actualDelta = nextStart - line.timeMs;
  return {
    ...line,
    timeMs: nextStart,
    endMs: line.endMs !== undefined ? Math.max(nextStart + 150, line.endMs + actualDelta) : undefined,
    words: line.words.map((w) => ({
      ...w,
      startMs: Math.max(0, w.startMs + actualDelta),
      endMs: Math.max(0, w.endMs + actualDelta),
    })),
    background: line.background ? shiftLineTimes(line.background, actualDelta) : undefined,
  };
}

function isWrappedInParens(text: string): boolean {
  const t = text.trim();
  return (t.startsWith('(') && t.endsWith(')')) || (t.startsWith('（') && t.endsWith('）'));
}

export function LyricsEditorModal({
  open,
  lines,
  currentTimeSec,
  isPlaying,
  onTogglePlay,
  onSeek,
  onChangeLines,
  onClose,
}: LyricsEditorModalProps) {
  const [tapMode, setTapMode] = useState(false);
  const [tapIndex, setTapIndex] = useState(0);
  const [editingTimeIdx, setEditingTimeIdx] = useState<number | null>(null);
  const [timeDraft, setTimeDraft] = useState('');
  const rowRefs = useRef<Array<HTMLDivElement | null>>([]);
  const linesRef = useRef(lines);
  linesRef.current = lines;
  const curSecRef = useRef(currentTimeSec);
  curSecRef.current = currentTimeSec;
  const tapIndexRef = useRef(tapIndex);
  tapIndexRef.current = tapIndex;

  useEffect(() => {
    if (!open) {
      setTapMode(false);
      return;
    }
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        if (tapMode) {
          setTapMode(false);
        } else {
          onClose();
        }
        return;
      }
      if (tapMode && ev.code === 'Space') {
        const tag = (ev.target as HTMLElement | null)?.tagName;
        if (tag === 'INPUT' || tag === 'TEXTAREA') return;
        ev.preventDefault();
        stampTapAtCurrent();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, tapMode]);

  const stampTapAtCurrent = () => {
    const idx = tapIndexRef.current;
    const list = linesRef.current;
    if (idx < 0 || idx >= list.length) {
      setTapMode(false);
      return;
    }
    const nowMs = Math.max(0, Math.round(curSecRef.current * 1000));
    const next = list.map((l, i) => {
      if (i === idx) {
        const delta = nowMs - l.timeMs;
        return shiftLineTimes(l, delta);
      }
      if (i === idx - 1 && (l.endMs === undefined || l.endMs > nowMs)) {
        return { ...l, endMs: Math.max(l.timeMs + 200, nowMs) };
      }
      return l;
    });
    onChangeLines(next);
    const nextIdx = idx + 1;
    if (nextIdx >= list.length) {
      setTapMode(false);
    } else {
      setTapIndex(nextIdx);
      rowRefs.current[nextIdx]?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  };

  const toggleTapMode = () => {
    if (tapMode) {
      setTapMode(false);
      return;
    }
    // Start at the line closest to current playhead
    const curMs = currentTimeSec * 1000;
    let startIdx = lines.findIndex((l) => l.timeMs >= curMs - 200);
    if (startIdx < 0) startIdx = 0;
    setTapIndex(startIdx);
    setTapMode(true);
    if (!isPlaying) onTogglePlay();
    setTimeout(() => {
      rowRefs.current[startIdx]?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }, 60);
  };

  const updateLine = (idx: number, patch: (prev: LyricLine) => LyricLine) => {
    const next = lines.map((l, i) => (i === idx ? patch(l) : l));
    onChangeLines(next);
  };

  const handleTextChange = (idx: number, newText: string) => {
    const nextStart = lines[idx + 1]?.timeMs;
    updateLine(idx, (prev) => ({
      ...prev,
      text: newText,
      words: rebuildWordsForEditedText(prev, newText, nextStart),
    }));
  };

  const handleToggleBgVocal = (idx: number) => {
    updateLine(idx, (prev) => {
      const trimmed = prev.text.trim();
      const wrapped = isWrappedInParens(trimmed);
      const nextText = wrapped
        ? trimmed.slice(1, -1).trim()
        : `(${trimmed})`;
      return {
        ...prev,
        text: nextText,
        words: rebuildWordsForEditedText(prev, nextText, lines[idx + 1]?.timeMs),
      };
    });
  };

  const handleToggleDuet = (idx: number) => {
    updateLine(idx, (prev) => ({
      ...prev,
      alignment: prev.alignment === 'end' ? 'start' : 'end',
    }));
  };

  const handleDeleteLine = (idx: number) => {
    const next = lines.filter((_, i) => i !== idx);
    onChangeLines(next);
  };

  const handleAddLine = (afterIdx?: number) => {
    const insertAt = afterIdx !== undefined ? afterIdx + 1 : lines.length;
    const prev = lines[insertAt - 1];
    const nextLine = lines[insertAt];
    const defaultMs = prev
      ? Math.round(prev.endMs ?? (nextLine ? (prev.timeMs + nextLine.timeMs) / 2 : prev.timeMs + 2500))
      : Math.max(0, Math.round(currentTimeSec * 1000));
    const created: LyricLine = {
      timeMs: defaultMs,
      endMs: defaultMs + 2500,
      text: 'Новая строка',
      words: [],
    };
    const next = [...lines.slice(0, insertAt), created, ...lines.slice(insertAt)];
    onChangeLines(next);
  };

  const commitTimeDraft = (idx: number) => {
    const targetMs = parseMs(timeDraft, lines[idx].timeMs);
    const delta = targetMs - lines[idx].timeMs;
    const next = lines.map((l, i) => (i === idx ? shiftLineTimes(l, delta) : l));
    next.sort((a, b) => a.timeMs - b.timeMs);
    onChangeLines(next);
    setEditingTimeIdx(null);
  };

  if (!open) return null;

  return (
    <div className="audio-modal-backdrop" onClick={onClose}>
      <div className="editor-modal" onClick={(e) => e.stopPropagation()}>
        <div className="audio-modal-head">
          <div className="editor-head-left">
            <span className="audio-modal-title">Редактор строк и таймингов</span>
            <span className="editor-count">{lines.length} строк</span>
          </div>

          <div className="editor-head-actions">
            <button type="button" className="pill-btn" onClick={onTogglePlay}>
              {isPlaying ? <Pause size={13} /> : <Play size={13} />}
              <span>{fmtMs(currentTimeSec * 1000)}</span>
            </button>

            <button
              type="button"
              className={`pill-btn ${tapMode ? 'active-accent' : ''}`}
              onClick={toggleTapMode}
              title="Нажимайте Пробел под музыку, чтобы расставить тайминги строк"
            >
              <Disc3 size={13} className={tapMode ? 'spinner' : ''} />
              <span>{tapMode ? 'Стоп Tap-to-Sync' : 'Tap-to-Sync (Пробел)'}</span>
            </button>

            <button type="button" className="pill-btn" onClick={() => handleAddLine()}>
              <Plus size={13} />
              <span>Строка</span>
            </button>

            <button type="button" className="icon-btn" onClick={onClose} aria-label="Закрыть">
              <X size={16} />
            </button>
          </div>
        </div>

        {tapMode && (
          <div className="tap-banner">
            <div className="tap-banner-text">
              <Sparkles size={14} />
              <span>
                Режим <b>Tap-to-Sync</b>: жмите <b>Пробел</b> в момент начала выделенной строки (#{tapIndex + 1})
              </span>
            </div>
            <button type="button" className="submit-btn compact" onClick={stampTapAtCurrent}>
              Отметить сейчас ({fmtMs(currentTimeSec * 1000)})
            </button>
          </div>
        )}

        <div className="editor-list">
          {lines.map((line, idx) => {
            const isBg = isWrappedInParens(line.text);
            const isDuet = line.alignment === 'end';
            const isTapTarget = tapMode && idx === tapIndex;
            const isNow =
              currentTimeSec * 1000 >= line.timeMs &&
              currentTimeSec * 1000 < (lines[idx + 1]?.timeMs ?? line.endMs ?? line.timeMs + 4000);

            return (
              <div
                key={`${idx}-${line.timeMs}`}
                ref={(el) => {
                  rowRefs.current[idx] = el;
                }}
                className={`editor-row ${isTapTarget ? 'tap-target' : ''} ${isNow ? 'playing-now' : ''}`}
                onClick={() => {
                  if (tapMode) setTapIndex(idx);
                }}
              >
                <div className="editor-time-col">
                  {editingTimeIdx === idx ? (
                    <input
                      type="text"
                      className="editor-time-input"
                      value={timeDraft}
                      autoFocus
                      onChange={(e) => setTimeDraft(e.target.value)}
                      onBlur={() => commitTimeDraft(idx)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') commitTimeDraft(idx);
                        if (e.key === 'Escape') setEditingTimeIdx(null);
                      }}
                    />
                  ) : (
                    <button
                      type="button"
                      className="editor-time-chip"
                      onClick={(e) => {
                        e.stopPropagation();
                        onSeek(Math.max(0, line.timeMs / 1000));
                      }}
                      onDoubleClick={(e) => {
                        e.stopPropagation();
                        setEditingTimeIdx(idx);
                        setTimeDraft(fmtMs(line.timeMs));
                      }}
                      title="Клик — перемотать, двойной клик — изменить время"
                    >
                      <Clock size={11} />
                      <span>{fmtMs(line.timeMs)}</span>
                    </button>
                  )}

                  <div className="editor-nudge-group">
                    <button
                      type="button"
                      className="nudge-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        updateLine(idx, (prev) => shiftLineTimes(prev, -100));
                      }}
                      title="Сдвинуть на -100 мс"
                    >
                      −0.1
                    </button>
                    <button
                      type="button"
                      className="nudge-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        updateLine(idx, (prev) => shiftLineTimes(prev, 100));
                      }}
                      title="Сдвинуть на +100 мс"
                    >
                      +0.1
                    </button>
                  </div>
                </div>

                <div className="editor-text-col">
                  <input
                    type="text"
                    className="editor-text-input"
                    value={line.text}
                    onChange={(e) => handleTextChange(idx, e.target.value)}
                    placeholder="Текст строки..."
                  />
                  {line.translation !== undefined && line.translation !== '' && (
                    <input
                      type="text"
                      className="editor-sub-input"
                      value={line.translation}
                      onChange={(e) =>
                        updateLine(idx, (prev) => ({ ...prev, translation: e.target.value }))
                      }
                      placeholder="Перевод строки..."
                    />
                  )}
                </div>

                <div className="editor-row-actions">
                  <button
                    type="button"
                    className={`editor-flag-btn ${isBg ? 'active' : ''}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleToggleBgVocal(idx);
                    }}
                    title="Пометить как бэк-вокал (в скобках подстрочкой)"
                  >
                    (bg)
                  </button>

                  <button
                    type="button"
                    className={`editor-flag-btn ${isDuet ? 'active' : ''}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleToggleDuet(idx);
                    }}
                    title={isDuet ? 'Второй вокал (справа)' : 'Основной вокал (слева)'}
                  >
                    {isDuet ? <AlignRight size={13} /> : <AlignLeft size={13} />}
                  </button>

                  <button
                    type="button"
                    className="editor-flag-btn"
                    onClick={(e) => {
                      e.stopPropagation();
                      handleAddLine(idx);
                    }}
                    title="Вставить строку ниже"
                  >
                    <Plus size={13} />
                  </button>

                  <button
                    type="button"
                    className="editor-flag-btn danger"
                    onClick={(e) => {
                      e.stopPropagation();
                      handleDeleteLine(idx);
                    }}
                    title="Удалить строку"
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
