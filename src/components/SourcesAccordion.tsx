import { ChevronDown } from 'lucide-react';
import type { ProviderResult, SyncType } from '../types';

interface SourcesAccordionProps {
  sources: ProviderResult[];
  selectedSourceId: string | null;
  expanded: boolean;
  onToggle: () => void;
  onSelectSource: (id: string) => void;
  foundCount: number;
  wordSyncedCount: number;
  lineSyncedCount: number;
}

export function syncLabel(syncType: SyncType): string {
  switch (syncType) {
    case 'word':
      return 'По словам';
    case 'line':
      return 'По строчке';
    case 'plain':
      return 'Текст';
    default:
      return 'Не найдено';
  }
}

export function SourcesAccordion({
  sources,
  selectedSourceId,
  expanded,
  onToggle,
  onSelectSource,
  foundCount,
  wordSyncedCount,
  lineSyncedCount,
}: SourcesAccordionProps) {
  return (
    <div className="sources-bar">
      <button
        type="button"
        className="sources-toggle"
        onClick={onToggle}
        aria-expanded={expanded}
      >
        <div className="sources-toggle-left">
          <span className="sources-title">
            Источники ({foundCount} из {sources.length})
          </span>
          {wordSyncedCount > 0 && (
            <span className="badge word">
              <span className="badge-dot" />
              По словам: {wordSyncedCount}
            </span>
          )}
          {lineSyncedCount > 0 && (
            <span className="badge line">
              <span className="badge-dot" />
              По строчке: {lineSyncedCount}
            </span>
          )}
        </div>
        <span className={`sources-chevron ${expanded ? 'open' : ''}`}>
          <ChevronDown size={18} />
        </span>
      </button>

      <div className={`sources-collapse ${expanded ? 'open' : ''}`} aria-hidden={!expanded}>
        <div className="sources-collapse-inner">
          <div className="sources-list" role="list">
            {sources.map((src) => {
              const clickable = src.status === 'found';
              const isSelected = src.id === selectedSourceId;
              return (
                <button
                  key={src.id}
                  type="button"
                  className={`source-row ${isSelected ? 'selected' : ''}`}
                  disabled={!clickable}
                  tabIndex={expanded && clickable ? 0 : -1}
                  onClick={() => clickable && onSelectSource(src.id)}
                >
                  <div className="source-row-left">
                    <span className="source-name">{src.name}</span>
                    {src.format && <span className="source-format">{src.format}</span>}
                  </div>
                  <div className="source-row-right">
                    {clickable && (
                      <span className="source-stat">
                        {src.syncType === 'word'
                          ? `${src.wordCount} сл.`
                          : `${src.lineCount} стр.`}
                      </span>
                    )}
                    <span className="source-stat">{src.latencyMs}ms</span>
                    <span className={`badge ${src.syncType}`}>
                      {src.syncType !== 'none' && <span className="badge-dot" />}
                      {syncLabel(src.syncType)}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
