import { useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { Scissors, RotateCcw } from 'lucide-react';

interface TimelineABBarProps {
  currentSec: number;
  totalDurationSec: number;
  startSec: number | null;
  endSec: number | null;
  activeLineStartSec: number | null;
  activeLineEndSec: number | null;
  onSeek: (sec: number) => void;
  onChangeRange: (start: number | null, end: number | null) => void;
}

function fmtClock(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${m}:${String(r).padStart(2, '0')}`;
}

export function TimelineABBar({
  currentSec,
  totalDurationSec,
  startSec,
  endSec,
  activeLineStartSec,
  activeLineEndSec,
  onSeek,
  onChangeRange,
}: TimelineABBarProps) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const [dragging, setDragging] = useState<'playhead' | 'start' | 'end' | null>(null);

  const dur = Math.max(1, totalDurationSec);
  const hasRange = startSec !== null || endSec !== null;
  const effStart = startSec ?? 0;
  const effEnd = endSec ?? dur;

  const pct = (sec: number) => Math.max(0, Math.min(100, (sec / dur) * 100));

  const secFromClientX = (clientX: number): number => {
    const el = trackRef.current;
    if (!el) return 0;
    const rect = el.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / Math.max(1, rect.width)));
    return Math.round(ratio * dur * 20) / 20;
  };

  const handlePointerDown = (kind: 'playhead' | 'start' | 'end') => (e: ReactPointerEvent) => {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDragging(kind);
    const s = secFromClientX(e.clientX);
    if (kind === 'playhead') {
      onSeek(s);
    } else if (kind === 'start') {
      const clamped = Math.min(s, effEnd - 0.5);
      onChangeRange(Math.max(0, Math.round(clamped * 10) / 10), endSec);
    } else {
      const clamped = Math.max(s, effStart + 0.5);
      onChangeRange(startSec, Math.min(dur, Math.round(clamped * 10) / 10));
    }
  };

  const handlePointerMove = (e: ReactPointerEvent) => {
    if (!dragging) return;
    const s = secFromClientX(e.clientX);
    if (dragging === 'playhead') {
      onSeek(s);
    } else if (dragging === 'start') {
      const clamped = Math.max(0, Math.min(s, effEnd - 0.5));
      onChangeRange(Math.round(clamped * 10) / 10, endSec);
    } else {
      const clamped = Math.min(dur, Math.max(s, effStart + 0.5));
      onChangeRange(startSec, Math.round(clamped * 10) / 10);
    }
  };

  const handlePointerUp = () => {
    setDragging(null);
  };

  const setAFromLine = () => {
    const target = activeLineStartSec !== null ? Math.max(0, activeLineStartSec - 0.3) : currentSec;
    const nextStart = Math.round(target * 10) / 10;
    const nextEnd = endSec !== null && endSec <= nextStart + 0.5 ? null : endSec;
    onChangeRange(nextStart, nextEnd);
  };

  const setBFromLine = () => {
    const target = activeLineEndSec !== null ? Math.min(dur, activeLineEndSec + 0.6) : currentSec;
    const nextEnd = Math.round(target * 10) / 10;
    const nextStart = startSec !== null && startSec >= nextEnd - 0.5 ? null : startSec;
    onChangeRange(nextStart, nextEnd);
  };

  return (
    <div className="ab-timeline-wrap">
      <div
        ref={trackRef}
        className="ab-track"
        onPointerDown={handlePointerDown('playhead')}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
      >
        <div className="ab-track-rail" />
        <div
          className="ab-track-played"
          style={{ width: `${pct(currentSec)}%` }}
        />

        {hasRange && (
          <div
            className="ab-track-range"
            style={{
              left: `${pct(effStart)}%`,
              width: `${Math.max(0, pct(effEnd) - pct(effStart))}%`,
            }}
          />
        )}

        <div
          className={`ab-handle ab-handle-a ${startSec !== null ? 'active' : ''}`}
          style={{ left: `${pct(effStart)}%` }}
          onPointerDown={handlePointerDown('start')}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          title={`Начало отрезка A: ${fmtClock(effStart)}`}
        >
          <span>A</span>
        </div>

        <div
          className={`ab-handle ab-handle-b ${endSec !== null ? 'active' : ''}`}
          style={{ left: `${pct(effEnd)}%` }}
          onPointerDown={handlePointerDown('end')}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          title={`Конец отрезка B: ${fmtClock(effEnd)}`}
        >
          <span>B</span>
        </div>

        <div
          className="ab-playhead"
          style={{ left: `${pct(currentSec)}%` }}
        />
      </div>

      <div className="ab-actions-row">
        <button
          type="button"
          className="ab-mini-btn"
          onClick={setAFromLine}
          title="Поставить начало отрезка A с текущей поющейся строки"
        >
          <Scissors size={11} />
          <span>[ A с этой строки</span>
        </button>

        <button
          type="button"
          className="ab-mini-btn"
          onClick={setBFromLine}
          title="Поставить конец отрезка B на конце текущей строки"
        >
          <span>B ] до этой строки</span>
        </button>

        {hasRange && (
          <>
            <span className="ab-range-pill">
              Отрезок {fmtClock(effStart)} — {fmtClock(effEnd)}
            </span>
            <button
              type="button"
              className="ab-mini-btn ghost"
              onClick={() => onChangeRange(null, null)}
              title="Сбросить отрезок A–B (рендерить весь трек)"
            >
              <RotateCcw size={11} />
              <span>Весь трек</span>
            </button>
          </>
        )}
      </div>
    </div>
  );
}
