// Small line icons for icon buttons. They take the button's text colour.

import type { ReactNode, SVGProps } from "react";

function Glyph({ children, ...rest }: SVGProps<SVGSVGElement> & { children: ReactNode }) {
  return (
    <svg
      viewBox="0 0 24 24"
      width="16"
      height="16"
      aria-hidden="true"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      {...rest}
    >
      {children}
    </svg>
  );
}

/** The mark of ClipIt: the letter on its plate, as on the application icon. */
export function BrandMark() {
  return (
    <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true" className="brand-mark">
      <rect x="1" y="1" width="22" height="22" rx="5.5" fill="currentColor" />
      <path d="M16.5 7.5h-6a3 3 0 0 0-3 3v3a3 3 0 0 0 3 3h6" fill="none" stroke="#ffffff" strokeWidth="2.6" />
    </svg>
  );
}

export function FolderIcon() {
  return (
    <Glyph>
      <path d="M3 7.5h6l2 2H21v9.5H3z" />
    </Glyph>
  );
}

export function RefreshIcon() {
  return (
    <Glyph>
      <path d="M20 12a8 8 0 1 1-2.3-5.7" />
      <path d="M20 4v6h-6" />
    </Glyph>
  );
}

export function PinIcon({ filled = false }: { filled?: boolean }) {
  return (
    <Glyph fill={filled ? "currentColor" : "none"}>
      <path d="M12 17v5M9 3h6l-1 7h4l-6 6-6-6h4z" />
    </Glyph>
  );
}

export function TrashIcon() {
  return (
    <Glyph>
      <path d="M4 7h16M9 7V5h6v2M8 7l1 12h6l1-12" />
    </Glyph>
  );
}

export function SearchIcon() {
  return (
    <Glyph>
      <circle cx="11" cy="11" r="6.5" />
      <path d="M16 16l4.5 4.5" />
    </Glyph>
  );
}

/** Two sheets: put on the clipboard without pasting. */
export function CopyIcon() {
  return (
    <Glyph>
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3" />
    </Glyph>
  );
}

/** The Enter arrow: paste where the user was typing. */
export function PasteIcon() {
  return (
    <Glyph>
      <path d="M20 5v7a3 3 0 0 1-3 3H5" />
      <path d="M9 11l-4 4 4 4" />
    </Glyph>
  );
}

/** A letter: text, and "as text". */
export function TextIcon() {
  return (
    <Glyph>
      <path d="M5 6V5h14v1M12 5v14M9 19h6" />
    </Glyph>
  );
}

/** A crossed eye: nothing is recorded. */
export function IncognitoIcon() {
  return (
    <Glyph>
      <path d="M3 12s3.5-6 9-6c1.6 0 3 .5 4.2 1.2M21 12s-3.5 6-9 6c-1.6 0-3-.5-4.2-1.2" />
      <circle cx="12" cy="12" r="2.5" />
      <path d="M4 4l16 16" />
    </Glyph>
  );
}

/** A brush: the clipboard is emptied. */
export function ClearIcon() {
  return (
    <Glyph>
      <path d="M14 4l6 6-9 9H6l-2-2z" />
      <path d="M9 9l6 6M12 20h8" />
    </Glyph>
  );
}

/** A window: the main window of ClipIt. */
export function WindowIcon() {
  return (
    <Glyph>
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <path d="M3 9h18" />
    </Glyph>
  );
}

export function ImageIcon() {
  return (
    <Glyph>
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <circle cx="8.5" cy="10" r="1.5" />
      <path d="M21 16l-5-5-8 8" />
    </Glyph>
  );
}

export function LinkIcon() {
  return (
    <Glyph>
      <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1" />
      <path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />
    </Glyph>
  );
}

export function CodeIcon() {
  return (
    <Glyph>
      <path d="M8 7l-5 5 5 5M16 7l5 5-5 5M13.5 5l-3 14" />
    </Glyph>
  );
}

export function FileIcon() {
  return (
    <Glyph>
      <path d="M6 3h8l5 5v13H6z" />
      <path d="M14 3v5h5" />
    </Glyph>
  );
}

export function MailIcon() {
  return (
    <Glyph>
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <path d="M3 7l9 6 9-6" />
    </Glyph>
  );
}

/** A label on a string: tags. */
export function TagIcon() {
  return (
    <Glyph>
      <path d="M3 4h8l10 10-7 7L4 11z" />
      <circle cx="8" cy="8.5" r="1.3" />
    </Glyph>
  );
}

/** Three dots: more things to do. */
export function MoreIcon() {
  return (
    <Glyph>
      <circle cx="5" cy="12" r="1" />
      <circle cx="12" cy="12" r="1" />
      <circle cx="19" cy="12" r="1" />
    </Glyph>
  );
}

/** Sheets on top of each other: several copies gathered into one. */
export function StackIcon() {
  return (
    <Glyph>
      <path d="M12 3l9 5-9 5-9-5z" />
      <path d="M3 13l9 5 9-5" />
    </Glyph>
  );
}

/** A bookmark: a snippet kept to be pasted again. */
export function SnippetIcon() {
  return (
    <Glyph>
      <path d="M6 3h12v18l-6-4.5L6 21z" />
    </Glyph>
  );
}

/** An eye: show what is hidden. */
export function EyeIcon() {
  return (
    <Glyph>
      <path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z" />
      <circle cx="12" cy="12" r="2.5" />
    </Glyph>
  );
}

export function PlusIcon() {
  return (
    <Glyph>
      <path d="M12 5v14M5 12h14" />
    </Glyph>
  );
}

export function UpIcon() {
  return (
    <Glyph>
      <path d="M6 14l6-6 6 6" />
    </Glyph>
  );
}

export function DownIcon() {
  return (
    <Glyph>
      <path d="M6 10l6 6 6-6" />
    </Glyph>
  );
}

/** A lock: a secret, shown under a mask. */
export function LockIcon() {
  return (
    <Glyph>
      <rect x="5" y="11" width="14" height="9" rx="2" />
      <path d="M8 11V8a4 4 0 0 1 8 0v3" />
    </Glyph>
  );
}
