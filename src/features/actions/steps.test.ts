import { describe, expect, it } from "vitest";
import type { Step } from "../../types";
import { kindOf, moveStep, sameSteps, stepOf, stepsReady } from "./steps";

describe("a step of an action", () => {
  it("is named by one word and made from it", () => {
    expect(kindOf({ kind: "upper" })).toBe("upper");
    expect(kindOf({ script: 7 })).toBe("script:7");
    expect(kindOf({ kind: "regexReplace", pattern: "a", replacement: "b" })).toBe("regexReplace");
    expect(stepOf("upper")).toEqual({ kind: "upper" });
    expect(stepOf("script:7")).toEqual({ script: 7 });
    expect(stepOf("regexReplace")).toEqual({ kind: "regexReplace", pattern: "", replacement: "" });
  });

  it("is not made from a word that names nothing", () => {
    expect(stepOf("nope")).toBeNull();
    expect(stepOf("script:x")).toBeNull();
  });
});

describe("the steps of an action", () => {
  const steps: Step[] = [{ kind: "trim" }, { kind: "upper" }, { script: 3 }];

  it("move up and down and stop at the ends", () => {
    expect(moveStep(steps, 1, -1)).toEqual([{ kind: "upper" }, { kind: "trim" }, { script: 3 }]);
    expect(moveStep(steps, 1, 1)).toEqual([{ kind: "trim" }, { script: 3 }, { kind: "upper" }]);
    expect(moveStep(steps, 0, -1)).toEqual(steps);
    expect(moveStep(steps, 2, 1)).toEqual(steps);
    expect(moveStep(steps, 1, -1)).not.toBe(steps);
  });

  it("are compared by what they do", () => {
    expect(sameSteps(steps, [...steps])).toBe(true);
    expect(sameSteps(steps, moveStep(steps, 0, 1))).toBe(false);
  });

  it("are ready when there is one and none lacks its pattern", () => {
    expect(stepsReady([])).toBe(false);
    expect(stepsReady(steps)).toBe(true);
    expect(stepsReady([{ kind: "regexReplace", pattern: "", replacement: "x" }])).toBe(false);
    expect(stepsReady([{ kind: "regexReplace", pattern: "a+", replacement: "" }])).toBe(true);
  });
});
