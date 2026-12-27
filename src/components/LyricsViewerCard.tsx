import { useState } from 'react';
import { Check, Copy, Sparkles } from 'lucide-react';
import type { ProviderResult } from '../types';
import { syncLabel } from './SourcesAccordion';

interface LyricsViewerCardProps {
  source: ProviderResult;
  resolvedTitle: string;
  resolvedArtist: string;
  resolvedDurationSec: number | null;
  onGenerate: () => void;
}

type ViewMode = 'clean' | 'timed' | 'raw';

function formatMs(ms: number): string {
  const totalSec = Math.max(0, ms) / 1000;
  const min = Math.floor(totalSec / 60);
  const sec = Math.floor(totalSec % 60);
  const cs = Math.floor((ms % 1000) / 10);
  return `${String(min).padStart(2, '0')}:${String(sec).padStart(2, '0')}.${String(cs).padStart(2, '0')}`;
}

function formatDuration(sec: number | null | undefined): string | null {
  if (!sec || sec <= 0) return null;
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export function LyricsViewerCard({
  source,
  resolvedTitle,
  resolvedArtist,
  resolvedDurationSec,
  onGenerate,
}: LyricsViewerCardProps) {
  const [mode, setMode] = useState<ViewMode>('clean');
  const [copied, setCopied] = useState(false);

  const title = source.matchedTitle || resolvedTitle;
  const artist = source.matchedArtist || resolvedArtist;
  const durStr = formatDuration(source.matchedDurationSec ?? resolvedDurationSec);

  const handleCopy = async () => {
    const content =
      mode === 'raw' && source.raw
        ? source.raw
        : source.lines.map((l) => l.text).join('\n');
    try {
      await navigator.clipboard.writeText(content);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore
    }
  };

  return (
    <div className="card">
      <div className="card-header">
        <div className="track-meta">
          <div className="track-title">{title || 'Результат'}</div>
          <div className="track-sub">
            {artist && <span>{artist}</span>}
            {durStr && <span>{durStr}</span>}
            <span className={`badge ${source.syncType}`}>
              <span className="badge-dot" />
              {syncLabel(source.syncType)}
            </span>
            <span>{source.name}</span>
          </div>
        </div>

        <div className="card-actions">
          <button type="button" className="generate-btn" onClick={onGenerate}>
            <Sparkles size={14} />
            Сгенерировать Lyrics
          </button>

          <div className="segmented" role="tablist" aria-label="Режим отображения">
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'clean'}
              className={mode === 'clean' ? 'active' : ''}
              onClick={() => setMode('clean')}
            >
              Текст
            </button>
            {source.syncType !== 'plain' && (
              <button
                type="button"
                role="tab"
                aria-selected={mode === 'timed'}
                className={mode === 'timed' ? 'active' : ''}
                onClick={() => setMode('timed')}
              >
                Тайминги
              </button>
            )}
            {source.raw && (
              <button
                type="button"
                role="tab"
                aria-selected={mode === 'raw'}
                className={mode === 'raw' ? 'active' : ''}
                onClick={() => setMode('raw')}
              >
                {source.format || 'Сырой'}
              </button>
            )}
          </div>

          <button type="button" className="pill-btn" onClick={handleCopy}>
            {copied ? <Check size={14} /> : <Copy size={14} />}
            {copied ? 'Скопировано' : 'Копировать'}
          </button>
        </div>
      </div>

      <div className="lyrics-body">
        {mode === 'raw' && source.raw ? (
          <pre className="raw-pre">{source.raw}</pre>
        ) : (
          <div className="lyrics-lines">
            {source.lines.map((line, idx) => (
              <div
                key={`${line.timeMs}-${idx}`}
                className={`lyric-line ${line.alignment === 'end' ? 'align-end' : ''}`}
              >
                {mode === 'timed' && source.syncType !== 'plain' && (
                  <span className="line-time">{formatMs(line.timeMs)}</span>
                )}
                <div className="line-content">
                  {line.words.length > 0 ? (
                    <div className="words-flow">
                      {line.words.map((w, wi) => (
                        <span
                          key={`${w.startMs}-${wi}`}
                          className="word-chip"
                          title={`${formatMs(w.startMs)} → ${formatMs(w.endMs)}`}
                        >
                          {mode === 'timed' && (
                            <span className="word-chip-ts">{formatMs(w.startMs)}</span>
                          )}
                          <span>{w.text}</span>
                        </span>
                      ))}
                    </div>
                  ) : (
                    <span>{line.text}</span>
                  )}

                  {line.background && (
                    <div className="bg-vocal">
                      {line.background.words.length > 0 ? (
                        <div className="words-flow">
                          {line.background.words.map((bw, bwi) => (
                            <span
                              key={`bg-${bw.startMs}-${bwi}`}
                              className="word-chip"
                              title={`${formatMs(bw.startMs)} → ${formatMs(bw.endMs)}`}
                            >
                              {mode === 'timed' && (
                                <span className="word-chip-ts">{formatMs(bw.startMs)}</span>
                              )}
                              <span>{bw.text}</span>
                            </span>
                          ))}
                        </div>
                      ) : (
                        <span>{line.background.text}</span>
                      )}
                    </div>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
