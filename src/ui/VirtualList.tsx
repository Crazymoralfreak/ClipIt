// Virtualized list: only the visible rows (plus overscan) are mounted. It
// fills the box it is put in and follows its size.

import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { cx } from "./index";

const OVERSCAN = 8;
/** Rows left below the viewport when the next page is asked for. */
const END_MARGIN = 12;

export interface VirtualListProps<T> {
  items: readonly T[];
  rowHeight: number;
  keyOf: (item: T, index: number) => string | number;
  renderRow: (item: T, index: number) => ReactNode;
  className?: string;
  /** The row kept in view: the one the keyboard is on. */
  active?: number;
  /** Called when the end of the list comes near, to load what is below. */
  onEnd?: () => void;
  label?: string;
}

/** How many rows fit in a viewport of `height` with the given row height. */
export function visibleCount(height: number, rowHeight: number): number {
  return Math.max(1, Math.ceil(height / rowHeight) + OVERSCAN * 2);
}

/** The rows to mount: from `start` up to, not including, `end`. */
export function windowOf(
  scrollTop: number,
  height: number,
  rowHeight: number,
  count: number,
): { start: number; end: number } {
  const start = Math.min(count, Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN));
  return { start, end: Math.min(count, start + visibleCount(height, rowHeight)) };
}

/** Where to scroll so that a row is in view; null when it already is. */
export function scrollFor(index: number, scrollTop: number, height: number, rowHeight: number): number | null {
  const top = index * rowHeight;
  if (top < scrollTop) {
    return top;
  }
  if (top + rowHeight > scrollTop + height) {
    return top + rowHeight - height;
  }
  return null;
}

export function VirtualList<T>({
  items,
  rowHeight,
  keyOf,
  renderRow,
  className,
  active,
  onEnd,
  label,
}: VirtualListProps<T>) {
  const scroller = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(0);

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) {
      return;
    }
    setHeight(element.clientHeight);
    const observer = new ResizeObserver(() => setHeight(element.clientHeight));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const element = scroller.current;
    if (!element || active === undefined || active < 0 || height === 0) {
      return;
    }
    const target = scrollFor(active, element.scrollTop, height, rowHeight);
    if (target !== null) {
      element.scrollTop = target;
    }
  }, [active, height, rowHeight]);

  const { start, end } = windowOf(scrollTop, height, rowHeight, items.length);

  useEffect(() => {
    if (onEnd && items.length > 0 && end >= items.length - END_MARGIN) {
      onEnd();
    }
  }, [end, items.length, onEnd]);

  return (
    <div
      ref={scroller}
      className={cx("virtual-list", className)}
      role="listbox"
      aria-label={label}
      onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
    >
      <div style={{ height: items.length * rowHeight, position: "relative" }}>
        <div style={{ position: "absolute", top: start * rowHeight, left: 0, right: 0 }}>
          {items.slice(start, end).map((item, local) => {
            const index = start + local;
            return (
              <div key={keyOf(item, index)} style={{ height: rowHeight }}>
                {renderRow(item, index)}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
