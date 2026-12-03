import { describe, expect, it } from "vitest";
import { hashOf, HOME, pageOf, PAGES } from "./pages";

describe("pages", () => {
  it("reads the page from the address", () => {
    expect(pageOf("#/about")).toBe("about");
    expect(pageOf("#about")).toBe("about");
    expect(pageOf("#/settings")).toBe("settings");
  });

  it("opens the home page for an address that names no page", () => {
    expect(pageOf("")).toBe(HOME);
    expect(pageOf("#/")).toBe(HOME);
    expect(pageOf("#/nowhere")).toBe(HOME);
    expect(pageOf("#/about/more")).toBe(HOME);
  });

  it("writes an address that reads back as the same page", () => {
    for (const page of PAGES) {
      expect(pageOf(`#${hashOf(page)}`)).toBe(page);
    }
  });
});
