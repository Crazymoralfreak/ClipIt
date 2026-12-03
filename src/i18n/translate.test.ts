import { beforeAll, describe, expect, it } from "vitest";
import { LANGUAGES } from "../types";
import { errorText, fill, loadDictionary, translate } from "./translate";

beforeAll(async () => {
  await Promise.all(LANGUAGES.map(({ code }) => loadDictionary(code)));
});

describe("texts", () => {
  it("come in the language asked for", () => {
    expect(translate("en", "common.cancel")).toBe("Cancel");
    expect(translate("ru", "common.cancel")).toBe("Отмена");
  });

  it("exist in every language of the settings", () => {
    for (const { code } of LANGUAGES) {
      expect(translate(code, "nav.settings")).not.toBe("nav.settings");
    }
  });

  it("fall back to the given text, or to the key, when there is none", () => {
    expect(translate("en", "no.such.key")).toBe("no.such.key");
    expect(translate("en", "no.such.key", undefined, "Fallback")).toBe("Fallback");
    expect(translate("en", "common")).toBe("common");
    expect(translate("en", "common.cancel.deeper")).toBe("common.cancel.deeper");
  });

  it("take values into their places", () => {
    expect(translate("en", "settings.version", { version: "1.2.3" })).toBe("Version 1.2.3");
    expect(fill("{done} of {total}", { done: 2, total: 5 })).toBe("2 of 5");
  });

  it("keep a place without a value as it is", () => {
    expect(fill("{done} of {total}", { done: 2 })).toBe("2 of {total}");
    expect(fill("{done} of {total}")).toBe("{done} of {total}");
  });
});

describe("texts of errors", () => {
  it("are found by the code of the error", () => {
    expect(errorText("en", { code: "cancelled" })).toBe(translate("en", "errors.cancelled"));
  });

  it("show the path the text has no place for", () => {
    expect(errorText("en", { code: "notFound", params: { path: "C:\\gone" } })).toBe(
      `${translate("en", "errors.notFound")} (C:\\gone)`,
    );
  });

  it("name an unknown code instead of showing a key", () => {
    const text = errorText("en", { code: "somethingNew" });
    expect(text).toContain("somethingNew");
    expect(text).not.toContain("errors.");
  });
});
