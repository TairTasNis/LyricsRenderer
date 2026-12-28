import { useLayoutEffect, useRef, useState } from 'react';

export interface SegmentedOption<T extends string | number> {
  value: T;
  label: string;
}

interface SegmentedControlProps<T extends string | number> {
  options: readonly SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  full?: boolean;
  compact?: boolean;
  darkIndicator?: boolean;
  disabled?: boolean;
  ariaLabel?: string;
}

export function SegmentedControl<T extends string | number>({
  options,
  value,
  onChange,
  full = false,
  compact = false,
  darkIndicator = false,
  disabled = false,
  ariaLabel,
}: SegmentedControlProps<T>) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const btnRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const hasMountedRef = useRef(false);
  const [pill, setPill] = useState<{ x: number; w: number; ready: boolean; animate: boolean }>({
    x: 0,
    w: 0,
    ready: false,
    animate: false,
  });

  const activeIdx = options.findIndex((o) => o.value === value);

  useLayoutEffect(() => {
    const update = (allowAnim: boolean) => {
      const btn = btnRefs.current[activeIdx];
      if (!btn) {
        setPill((p) => (p.ready ? { ...p, ready: false } : p));
        return;
      }
      const nextX = btn.offsetLeft;
      const nextW = btn.offsetWidth;
      setPill((prev) => {
        if (prev.ready && prev.x === nextX && prev.w === nextW) return prev;
        return { x: nextX, w: nextW, ready: true, animate: allowAnim && prev.ready };
      });
    };

    update(hasMountedRef.current);
    hasMountedRef.current = true;

    const track = trackRef.current;
    if (!track || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => update(false));
    ro.observe(track);
    return () => ro.disconnect();
  }, [activeIdx, options.length]);

  return (
    <div
      ref={trackRef}
      className={`segmented ${full ? 'full' : ''} ${compact ? 'compact' : ''} ${darkIndicator ? 'dark-pill' : ''}`}
      role="tablist"
      aria-label={ariaLabel}
    >
      {pill.ready && (
        <span
          className={`segmented-indicator ${pill.animate ? 'animated' : ''}`}
          style={{
            transform: `translate3d(${pill.x}px, 0, 0)`,
            width: `${pill.w}px`,
          }}
          aria-hidden="true"
        />
      )}
      {options.map((opt, idx) => {
        const isActive = opt.value === value;
        return (
          <button
            key={String(opt.value)}
            ref={(el) => {
              btnRefs.current[idx] = el;
            }}
            type="button"
            role="tab"
            aria-selected={isActive}
            className={isActive ? 'active' : ''}
            disabled={disabled}
            onClick={() => !disabled && onChange(opt.value)}
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}
