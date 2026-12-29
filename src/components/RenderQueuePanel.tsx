import { CheckCircle2, FolderOpen, Layers, Loader2, Play, Square, Trash2, XCircle } from 'lucide-react';
import type { BatchRenderJob } from '../types';

interface RenderQueuePanelProps {
  jobs: BatchRenderJob[];
  running: boolean;
  onStartQueue: () => void;
  onCancelQueue: () => void;
  onRemoveJob: (id: string) => void;
  onClearDone: () => void;
  onOpenOutput: (path: string) => void;
}

export function RenderQueuePanel({
  jobs,
  running,
  onStartQueue,
  onCancelQueue,
  onRemoveJob,
  onClearDone,
  onOpenOutput,
}: RenderQueuePanelProps) {
  if (jobs.length === 0) return null;

  const queuedCount = jobs.filter((j) => j.status === 'queued').length;
  const doneCount = jobs.filter((j) => j.status === 'done' || j.status === 'error' || j.status === 'cancelled').length;

  return (
    <div className="queue-card">
      <div className="queue-head">
        <div className="queue-title">
          <Layers size={14} />
          <span>Очередь рендера ({jobs.length})</span>
        </div>

        <div className="queue-head-actions">
          {doneCount > 0 && !running && (
            <button type="button" className="ab-mini-btn ghost" onClick={onClearDone}>
              Очистить готовые
            </button>
          )}
          {running ? (
            <button type="button" className="render-btn cancel compact" onClick={onCancelQueue}>
              <Square size={12} />
              <span>Стоп очередь</span>
            </button>
          ) : (
            <button
              type="button"
              className="render-btn compact"
              disabled={queuedCount === 0}
              onClick={onStartQueue}
            >
              <Play size={12} />
              <span>Запустить ({queuedCount})</span>
            </button>
          )}
        </div>
      </div>

      <div className="queue-list">
        {jobs.map((job) => (
          <div key={job.id} className={`queue-item ${job.status}`}>
            <div className="queue-item-main">
              <div className="queue-item-title">{job.label}</div>
              <div className="queue-item-sub">
                {job.config.width}×{job.config.height} · {job.config.fps} fps
                {job.config.startSec !== null || job.config.endSec !== null
                  ? ` · ${job.config.startSec ?? 0}s–${job.config.endSec ?? 'end'}s`
                  : ''}
                {job.config.transparentBackground || job.config.bgType === 'transparent' ? ' · Alpha' : ''}
              </div>
              {job.status === 'rendering' && (
                <div className="progress-track compact">
                  <div className="progress-fill" style={{ width: `${Math.min(100, job.percent)}%` }} />
                </div>
              )}
              {job.status === 'error' && job.error && (
                <div className="queue-item-err">{job.error}</div>
              )}
            </div>

            <div className="queue-item-right">
              {job.status === 'rendering' && (
                <span className="queue-status-pill">
                  <Loader2 size={12} className="spinner" />
                  {Math.round(job.percent)}%
                </span>
              )}
              {job.status === 'done' && (
                <button
                  type="button"
                  className="ab-mini-btn"
                  onClick={() => onOpenOutput(job.outputPath)}
                  title={job.outputPath}
                >
                  <CheckCircle2 size={12} />
                  <FolderOpen size={12} />
                </button>
              )}
              {job.status === 'error' && <XCircle size={14} className="queue-err-icon" />}
              {job.status !== 'rendering' && (
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => onRemoveJob(job.id)}
                  aria-label="Удалить из очереди"
                >
                  <Trash2 size={13} />
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
