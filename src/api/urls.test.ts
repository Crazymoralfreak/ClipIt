import { afterEach, describe, expect, it } from "vitest";
import { setPlatform } from "../lib/platform";
import { imageUrl, qrUrl, thumbUrl } from "./urls";

afterEach(() => setPlatform("windows"));

const entry = { id: 42, hash: "0123456789abcdef0123456789abcdef" };

describe("addresses of pictures", () => {
  it("name the entry, the size and the version of the picture", () => {
    expect(thumbUrl(entry, 96)).toBe("http://clipit.localhost/thumb/42?size=96&v=0123456789abcdef");
    expect(imageUrl(entry)).toBe("http://clipit.localhost/image/42?v=0123456789abcdef");
    expect(qrUrl(entry, 8)).toBe("http://clipit.localhost/qr/42?scale=8&v=0123456789abcdef");
  });

  it("change when the picture changes", () => {
    expect(thumbUrl({ id: 42, hash: "ffff" }, 96)).not.toBe(thumbUrl(entry, 96));
  });

  it("use the scheme itself on a Mac", () => {
    setPlatform("macos");
    expect(thumbUrl(entry, 192)).toBe("clipit://localhost/thumb/42?size=192&v=0123456789abcdef");
  });
});
