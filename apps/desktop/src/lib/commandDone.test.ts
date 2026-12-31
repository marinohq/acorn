import { describe, expect, it } from "vitest";
import { doneText, worthTelling } from "./commandDone";

describe("a command that ended", () => {
  it("is worth telling only when it ran long and nobody watched", () => {
    expect(worthTelling(10_000, false)).toBe(true);
    expect(worthTelling(9_999, false)).toBe(false);
    expect(worthTelling(60_000, true)).toBe(false);
  });

  it("says where, how it went and how long it took", () => {
    expect(doneText("web", { ms: 12_400, exitCode: 0 })).toBe("web: command finished after 12 s");
    expect(doneText("web", { ms: 125_000, exitCode: 2 })).toBe(
      "web: command failed after 2 min 5 s (exit code 2)",
    );
    // A shell that doesn't say how it went.
    expect(doneText("web", { ms: 3_720_000 })).toBe("web: command ended after 1 h 2 min");
  });

  it("does not call a command you stopped yourself a failure", () => {
    expect(doneText("web", { ms: 20_000, exitCode: 130 })).toBe("web: command stopped after 20 s");
  });
});
