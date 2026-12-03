import { describe, expect, it } from "vitest";
import { initialValues, parseTags, snippetMatches } from "./variables";

describe("the values of a snippet", () => {
  it("start with what the snippet offers", () => {
    expect(
      initialValues([
        { name: "name", default: "" },
        { name: "city", default: "Riga" },
      ]),
    ).toEqual({ name: "", city: "Riga" });
    expect(initialValues([])).toEqual({});
  });
});

describe("a search among snippets", () => {
  const snippet = { name: "Greeting", body: "Hello, {name}!", tags: ["mail"] };

  it("looks at the name, the text and the tags", () => {
    expect(snippetMatches(snippet, "greet")).toBe(true);
    expect(snippetMatches(snippet, "HELLO")).toBe(true);
    expect(snippetMatches(snippet, "#mail")).toBe(true);
    expect(snippetMatches(snippet, "invoice")).toBe(false);
  });

  it("shows everything while nothing is typed", () => {
    expect(snippetMatches(snippet, "  ")).toBe(true);
  });
});

describe("tags typed into one field", () => {
  it("are separated by commas or written with a hash", () => {
    expect(parseTags("work, mail")).toEqual(["work", "mail"]);
    expect(parseTags("#work #mail")).toEqual(["work", "mail"]);
    expect(parseTags("two words, #x")).toEqual(["two words", "x"]);
  });

  it("are not repeated and are never empty", () => {
    expect(parseTags("a, a, , #")).toEqual(["a"]);
    expect(parseTags("")).toEqual([]);
  });
});
