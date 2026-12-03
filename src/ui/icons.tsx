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
