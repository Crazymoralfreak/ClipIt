// Addresses of pictures served by the `clipit` protocol of the core.
// Windows reaches a custom scheme at http://clipit.localhost.
// macOS reaches it at clipit://localhost. The core accepts both.

import { isMac } from "../lib/platform";
import type { Entry } from "../types";

type Pictured = Pick<Entry, "id" | "hash">;

function origin(): string {
  return isMac() ? "clipit://localhost" : "http://clipit.localhost";
}

/** The hash of the picture makes equal addresses equal pictures, so the web view may keep them. */
function version(entry: Pictured): string {
  return encodeURIComponent(entry.hash.slice(0, 16));
}

/** A small copy of the picture of an entry that fits a square of `size` pixels. */
export function thumbUrl(entry: Pictured, size: number): string {
  return `${origin()}/thumb/${entry.id}?size=${Math.round(size)}&v=${version(entry)}`;
}

/** The text of an entry drawn as a QR code; every dot is `scale` pixels wide. */
export function qrUrl(entry: Pictured, scale: number): string {
  return `${origin()}/qr/${entry.id}?scale=${Math.round(scale)}&v=${version(entry)}`;
}

/** The picture of an entry itself. */
export function imageUrl(entry: Pictured): string {
  return `${origin()}/image/${entry.id}?v=${version(entry)}`;
}
