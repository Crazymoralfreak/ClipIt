// The steps of an action as the editor works with them.

import { SIMPLE_TRANSFORMS, type SimpleTransform, type Step } from "../../types";

/** What a step does, as one word a list can choose from: `upper`, `regexReplace`, `script:7`. */
export function kindOf(step: Step): string {
  return "script" in step ? `script:${step.script}` : step.kind;
}

function isSimple(kind: string): kind is SimpleTransform {
  return (SIMPLE_TRANSFORMS as readonly string[]).includes(kind);
}

/** A new step of the kind chosen in a list; null for a word that names none. */
export function stepOf(kind: string): Step | null {
  const script = /^script:(\d+)$/.exec(kind);
  if (script) {
    return { script: Number(script[1]) };
  }
  if (kind === "regexReplace") {
    return { kind, pattern: "", replacement: "" };
  }
  return isSimple(kind) ? { kind } : null;
}

/** The steps with one of them moved up (`by` below zero) or down; unchanged at an end. */
export function moveStep(steps: readonly Step[], index: number, by: number): Step[] {
  const target = index + by;
  const moved = [...steps];
  if (index < 0 || index >= steps.length || target < 0 || target >= steps.length) {
    return moved;
  }
  [moved[index], moved[target]] = [moved[target], moved[index]];
  return moved;
}

export function sameSteps(one: readonly Step[], other: readonly Step[]): boolean {
  return JSON.stringify(one) === JSON.stringify(other);
}

/** Whether every step has what it needs to run: a pattern for a replacement. */
export function stepsReady(steps: readonly Step[]): boolean {
  return steps.length > 0 && steps.every((step) => !("pattern" in step) || step.pattern !== "");
}
