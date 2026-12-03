import { describe, expect, it } from "vitest";
import {
  colorOf,
  entryTitle,
  hasPicture,
  linkParts,
  moveActive,
  quickIndex,
  relativeTime,
  sizeLabel,
} from "./entryView";

describe("the line of an entry", () => {
  it("is its preview", () => {
    expect(entryTitle({ masked: false, preview: "https://example.com/", text: "https://example.com/" })).toBe(
      "https://example.com/",
    );
  });

  it("never shows a secret", () => {
    const title = entryTitle({ masked: true, preview: "sk-secret", text: "sk-secret-token" });
    expect(title).not.toContain("sk-");
    expect(title).toBe("••••••••");
  });
});

describe("the picture of an entry", () => {
  it("is shown for a stored picture only", () => {
    expect(hasPicture({ kind: "image", imagePath: "abc.png", id: 5 })).toBe(true);
    expect(hasPicture({ kind: "image", imagePath: null, id: 5 })).toBe(false);
    expect(hasPicture({ kind: "text", imagePath: null, id: 5 })).toBe(false);
    // An entry kept in memory only has no file to show.
    expect(hasPicture({ kind: "image", imagePath: "abc.png", id: -1 })).toBe(false);
  });
});

describe("the colour of an entry", () => {
  it("is taken from a colour entry", () => {
    expect(colorOf({ kind: "color", text: " #1E90FF ", masked: false })).toBe("#1E90FF");
    expect(colorOf({ kind: "color", text: "rgb(10, 20, 30)", masked: false })).toBe("rgb(10, 20, 30)");
    expect(colorOf({ kind: "color", text: "hsl(120 50% 50% / 0.5)", masked: false })).toBe("hsl(120 50% 50% / 0.5)");
  });

  it("is not taken from anything else", () => {
    expect(colorOf({ kind: "text", text: "#1E90FF", masked: false })).toBeNull();
    expect(colorOf({ kind: "color", text: "red; background: url(x)", masked: false })).toBeNull();
    expect(colorOf({ kind: "color", text: "#1E90FF", masked: true })).toBeNull();
  });
});

describe("a link", () => {
  it("is cut into the site and the rest", () => {
    expect(linkParts(" https://example.com/docs/page?x=1#top ")).toEqual({ site: "example.com", rest: "/docs/page?x=1#top" });
    expect(linkParts("https://example.com/")).toEqual({ site: "example.com", rest: "" });
    expect(linkParts("http://localhost:8080/a")).toEqual({ site: "localhost:8080", rest: "/a" });
  });

  it("is not made of other text", () => {
    expect(linkParts("just words")).toBeNull();
    expect(linkParts("mailto:someone@example.com")).toBeNull();
  });
});

describe("the age of an entry", () => {
  const now = Date.UTC(2026, 11, 3, 12, 0, 0);

  it("is told in the largest unit that fits", () => {
    expect(relativeTime(now, now - 5_000, "en")).toBe("now");
    expect(relativeTime(now, now - 5 * 60_000, "en")).toBe("5 min. ago");
    expect(relativeTime(now, now - 3 * 3_600_000, "en")).toBe("3 hr. ago");
    expect(relativeTime(now, now - 86_400_000, "en")).toBe("yesterday");
  });

  it("is told in the language of the interface", () => {
    expect(relativeTime(now, now - 5_000, "ru")).toBe("сейчас");
    expect(relativeTime(now, now - 5 * 60_000, "ru")).toBe("5 мин. назад");
  });

  it("does not go into the future when the clocks disagree", () => {
    expect(relativeTime(now, now + 60_000, "en")).toBe("now");
  });
});

describe("the size of an entry", () => {
  it("is short", () => {
    expect(sizeLabel(0)).toBe("0 B");
    expect(sizeLabel(900)).toBe("900 B");
    expect(sizeLabel(1536)).toBe("1.5 KB");
    expect(sizeLabel(250 * 1024)).toBe("250 KB");
    expect(sizeLabel(3 * 1024 * 1024)).toBe("3.0 MB");
  });
});

describe("the keyboard in a list", () => {
  it("moves the choice and stops at the ends", () => {
    expect(moveActive(0, 1, 3)).toBe(1);
    expect(moveActive(2, 1, 3)).toBe(2);
    expect(moveActive(0, -1, 3)).toBe(0);
    expect(moveActive(1, 8, 3)).toBe(2);
    expect(moveActive(5, 1, 0)).toBe(0);
  });

  it("chooses a row by its digit, whatever the layout", () => {
    expect(quickIndex("Digit1")).toBe(0);
    expect(quickIndex("Digit9")).toBe(8);
    expect(quickIndex("Digit0")).toBeNull();
    expect(quickIndex("KeyV")).toBeNull();
    expect(quickIndex("Numpad1")).toBeNull();
  });
});
