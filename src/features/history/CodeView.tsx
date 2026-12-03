// The text of an entry, coloured by the core. Only the lines on the screen
// are asked for and mounted, so a text of a hundred thousand lines opens as
// fast as a short one.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../../api";
import { Lru } from "../../lib/lru";
import type { Entry, Span } from "../../types";
import { cx } from "../../ui";
import { windowOf } from "../../ui/VirtualList";

/** Lines asked from the core at once; the core gives no more than this. */
export const CHUNK = 400;
const LINE = 19;
/** A text no longer than this is shown whole and may wrap its lines. */
const WRAP_LIMIT = CHUNK;

/** Lines already coloured, by entry, version of its text and place. */
const chunks = new Lru<string, Span[][]>(32);
const totals = new Lru<string, number>(64);

type Shown = Pick<Entry, "id" | "hash">;

function nameOf(entry: Shown): string {
  return `${entry.id}:${entry.hash}`;
}

function Line({ spans }: { spans: Span[] | undefined }) {
  if (!spans) {
    return null;
  }
  return (
    <>
      {spans.map((span, index) =>
        span.class === "" ? span.text : (
          <span key={index} className={`hl-${span.class}`}>
            {span.text}
          </span>
        ),
      )}
    </>
  );
}

export function CodeView({
  entry,
  numbered,
  wrap,
  onError,
}: {
  entry: Shown;
  /** Line numbers in front of the lines: for code. */
  numbered: boolean;
  /** Long lines of a short text continue on the next line instead of running off. */
  wrap: boolean;
  onError: (error: unknown) => void;
}) {
  const name = nameOf(entry);
  const scroller = useRef<HTMLDivElement>(null);
  const asked = useRef(new Set<string>());
  const [total, setTotal] = useState<number | null>(() => totals.get(name) ?? null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(0);
  /** Counts the chunks that have arrived: a new one draws the lines again. */
  const [, setArrived] = useState(0);
  const failed = useRef(onError);
  failed.current = onError;

  const want = (chunk: number) => {
    const key = `${name}:${chunk}`;
    if (chunks.get(key) !== undefined || asked.current.has(key)) {
      return;
    }
    asked.current.add(key);
    api
      .entryHighlight(entry.id, chunk * CHUNK, CHUNK)
      .then((lines) => {
        chunks.set(key, lines.lines);
        totals.set(name, lines.total);
        setTotal(lines.total);
        setArrived((count) => count + 1);
      })
      .catch((error: unknown) => failed.current(error))
      .finally(() => asked.current.delete(key));
  };

  useEffect(() => {
    setTotal(totals.get(name) ?? null);
    setScrollTop(0);
    if (scroller.current) {
      scroller.current.scrollTop = 0;
    }
    want(0);
    // A new text starts from its first lines.
  }, [name]);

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

  const count = total ?? 0;
  const whole = wrap && count <= WRAP_LIMIT;
  const { start, end } = whole ? { start: 0, end: count } : windowOf(scrollTop, height, LINE, count);

  useEffect(() => {
    if (count === 0) {
      return;
    }
    for (let chunk = Math.floor(start / CHUNK); chunk * CHUNK < end; chunk += 1) {
      want(chunk);
    }
  });

  const lines = [];
  for (let index = start; index < end; index += 1) {
    const spans = chunks.get(`${name}:${Math.floor(index / CHUNK)}`)?.[index % CHUNK];
    lines.push(
      <div key={index} className="code-line" style={whole ? undefined : { height: LINE }}>
        {numbered ? <span className="code-no">{index + 1}</span> : null}
        <span className="code-text">
          <Line spans={spans} />
        </span>
      </div>,
    );
  }

  return (
    <div
      ref={scroller}
      className={cx("code-view", whole && "code-view-wrap")}
      onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
    >
      {whole ? (
        lines
      ) : (
        <div style={{ height: count * LINE, position: "relative" }}>
          <div className="code-window" style={{ top: start * LINE }}>
            {lines}
          </div>
        </div>
      )}
    </div>
  );
}
