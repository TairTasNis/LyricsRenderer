import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';

interface SmoothWidthProps {
  children: ReactNode;
  className?: string;
}

/**
 * Smoothly animates inline width whenever its children change size
 * (e.g. "Копировать" <-> "Скопировано", "Рендерить (Rust)" <-> "Отмена",
 * "Загрузка YT Music..." <-> "YT Music · 4:11").
 */
export function SmoothWidth({ children, className = '' }: SmoothWidthProps) {
  const innerRef = useRef<HTMLSpanElement | null>(null);
  const mountedRef = useRef(false);
  const [state, setState] = useState<{ w: number | null; anim: boolean }>({
    w: null,
    anim: false,
  });

  useLayoutEffect(() => {
    const el = innerRef.current;
    if (!el) return;

    const measure = () => {
      const nextW = Math.ceil(el.getBoundingClientRect().width);
      if (nextW <= 0) return;
      setState((prev) => {
        if (prev.w === nextW) return prev;
        return { w: nextW, anim: mountedRef.current && prev.w !== null };
      });
    };

    measure();
    mountedRef.current = true;

    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [children]);

  return (
    <span
      className={`smooth-width ${state.anim ? 'animated' : ''} ${className}`}
      style={state.w !== null ? { width: `${state.w}px` } : undefined}
    >
      <span ref={innerRef} className="smooth-width-inner">
        {children}
      </span>
    </span>
  );
}
