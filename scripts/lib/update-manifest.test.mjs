import { describe, expect, it } from "vitest";
import { isNewer, manifestOf, platformsOf } from "./update-manifest.mjs";

const FILES = [
  "ClipIt_1.2.0_x64-setup.exe",
  "ClipIt_1.2.0_x64-setup.exe.sig",
  "ClipIt_1.2.0_x64-portable.zip",
  "ClipIt_1.2.0_arm64-setup.exe",
  "ClipIt_1.2.0_arm64-setup.exe.sig",
  "ClipIt_1.2.0_arm64-portable.zip",
  "ClipIt_1.2.0_MacOS_Silicon.dmg",
  "ClipIt_darwin-aarch64.app.tar.gz",
  "ClipIt_darwin-aarch64.app.tar.gz.sig",
  "ClipIt_1.2.0_MacOS_Intel.dmg",
  "ClipIt_darwin-x86_64.app.tar.gz",
  "ClipIt_darwin-x86_64.app.tar.gz.sig",
];
const signature = (name) => `signature of ${name}\n`;
const BASE = "https://example.test/download";

describe("the platforms of an update", () => {
  it("cover both Windows processors and both Macs", () => {
    const platforms = platformsOf(FILES, signature, BASE);
    expect(Object.keys(platforms).sort()).toEqual([
      "darwin-aarch64",
      "darwin-x86_64",
      "windows-aarch64",
      "windows-aarch64-nsis",
      "windows-x86_64",
      "windows-x86_64-nsis",
    ]);
    expect(platforms["windows-x86_64"]).toEqual({
      signature: "signature of ClipIt_1.2.0_x64-setup.exe.sig",
      url: `${BASE}/ClipIt_1.2.0_x64-setup.exe`,
    });
    expect(platforms["windows-x86_64-nsis"]).toEqual(platforms["windows-x86_64"]);
    expect(platforms["darwin-x86_64"].url).toBe(`${BASE}/ClipIt_darwin-x86_64.app.tar.gz`);
  });

  it("refuse a release with a package missing", () => {
    const without = FILES.filter((name) => !name.includes("arm64-setup"));
    expect(() => platformsOf(without, signature, BASE)).toThrow(/0 packages match/);
  });

  it("refuse a package without a signature or with an empty one", () => {
    const unsigned = FILES.filter((name) => name !== "ClipIt_darwin-aarch64.app.tar.gz.sig");
    expect(() => platformsOf(unsigned, signature, BASE)).toThrow(/has no signature/);
    expect(() => platformsOf(FILES, () => "  \n", BASE)).toThrow(/is empty/);
  });

  it("refuse two packages for one system", () => {
    const twice = [...FILES, "ClipIt_1.1.0_x64-setup.exe"];
    expect(() => platformsOf(twice, signature, BASE)).toThrow(/2 packages match/);
  });
});

describe("the manifest of an update", () => {
  it("names the version, the release and the time", () => {
    const manifest = manifestOf(FILES, signature, "v1.2.0", "owner/name", new Date("2027-01-02T03:04:05.678Z"));
    expect(manifest.version).toBe("1.2.0");
    expect(manifest.notes).toBe("https://github.com/owner/name/releases/tag/v1.2.0");
    expect(manifest.pub_date).toBe("2027-01-02T03:04:05Z");
    expect(manifest.platforms["darwin-aarch64"].url).toBe(
      "https://github.com/owner/name/releases/download/v1.2.0/ClipIt_darwin-aarch64.app.tar.gz",
    );
  });

  it("keeps the suffix of a pre-release", () => {
    expect(manifestOf(FILES, signature, "v1.2.0-beta.1", "owner/name").version).toBe("1.2.0-beta.1");
  });

  it("is not written for something that is not a release tag", () => {
    expect(() => manifestOf(FILES, signature, "master", "owner/name")).toThrow(/Not a release tag/);
  });
});

describe("the order of versions", () => {
  it("compares numbers as numbers", () => {
    expect(isNewer("1.10.0", "1.9.0")).toBe(true);
    expect(isNewer("1.9.0", "1.10.0")).toBe(false);
    expect(isNewer("2.0.0", "1.99.99")).toBe(true);
    expect(isNewer("1.2.3", "1.2.3")).toBe(false);
  });

  it("puts a pre-release before its release", () => {
    expect(isNewer("1.0.0", "1.0.0-beta.2")).toBe(true);
    expect(isNewer("1.0.0-beta.2", "1.0.0")).toBe(false);
    expect(isNewer("1.0.1-beta.1", "1.0.0")).toBe(true);
  });

  it("orders pre-releases among themselves", () => {
    expect(isNewer("1.0.0-beta.10", "1.0.0-beta.9")).toBe(true);
    expect(isNewer("1.0.0-beta.1", "1.0.0-alpha.5")).toBe(true);
    expect(isNewer("1.0.0-beta.1", "1.0.0-beta")).toBe(true);
    expect(isNewer("1.0.0-beta", "1.0.0-beta.1")).toBe(false);
    expect(isNewer("1.0.0-beta", "1.0.0-1")).toBe(true);
    expect(isNewer("1.0.0-beta.1", "1.0.0-beta.1")).toBe(false);
  });
});
