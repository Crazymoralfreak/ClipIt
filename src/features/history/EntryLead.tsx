// What stands at the start of the row of an entry: its picture, its colour
// or the sign of its kind. The same in the main window and in the overlay.

import { thumbUrl } from "../../api/urls";
import type { ContentKind, Entry } from "../../types";
import { CodeIcon, FileIcon, FolderIcon, ImageIcon, LinkIcon, LockIcon, MailIcon, TextIcon } from "../../ui/icons";
import { colorOf, hasPicture } from "./entryView";

/** Side of the small copies asked from the core; a row shows them smaller for sharp screens. */
const THUMB = 192;

export function KindIcon({ kind }: { kind: ContentKind }) {
  switch (kind) {
    case "text":
    case "html":
    case "rtf":
    case "color":
      return <TextIcon />;
    case "image":
      return <ImageIcon />;
    case "files":
      return <FileIcon />;
    case "path":
      return <FolderIcon />;
    case "link":
      return <LinkIcon />;
    case "code":
      return <CodeIcon />;
    case "email":
      return <MailIcon />;
    default: {
      const unreachable: never = kind;
      return unreachable;
    }
  }
}

export function EntryLead({ entry }: { entry: Entry }) {
  if (entry.masked) {
    return (
      <span className="entry-icon">
        <LockIcon />
      </span>
    );
  }
  if (hasPicture(entry)) {
    return (
      <span className="entry-thumb">
        <img src={thumbUrl(entry, THUMB)} alt="" loading="lazy" decoding="async" draggable={false} />
      </span>
    );
  }
  const color = colorOf(entry);
  return (
    <span className="entry-icon">
      {color !== null ? <span className="entry-swatch" style={{ background: color }} /> : <KindIcon kind={entry.kind} />}
    </span>
  );
}
