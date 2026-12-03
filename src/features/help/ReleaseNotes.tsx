// One release of the change log as text.

import { noteLines, type NoteLine, type Release } from "./changelog";
import "./help.css";

function Line({ line }: { line: NoteLine }) {
  switch (line.kind) {
    case "heading":
      return <h3 className="notes-heading">{line.text}</h3>;
    case "item":
      return <div className="notes-item">{line.text}</div>;
    case "text":
      return <p className="notes-text">{line.text}</p>;
    default: {
      const unreachable: never = line.kind;
      return unreachable;
    }
  }
}

export function ReleaseNotes({ release }: { release: Release }) {
  return (
    <div className="notes">
      {noteLines(release).map((line, index) => (
        <Line key={index} line={line} />
      ))}
    </div>
  );
}
