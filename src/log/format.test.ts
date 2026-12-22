import { describe, expect, it } from "vitest";
import { dayStart, defaultRst, mhz, modeLabel, parseUtc, utcDate, utcTime } from "./format";

const T = 1_798_160_400; // 2026-12-25 01:00:00 UTC

describe("log formatting", () => {
  it("shows UTC dates and times", () => {
    expect(utcDate(T)).toBe("2026-12-25");
    expect(utcTime(T + 30)).toBe("01:00:30");
    expect(utcDate(null)).toBe("");
  });

  it("shows frequencies without floating point", () => {
    expect(mhz(14_074_000)).toBe("14.074");
    expect(mhz(7_000_000)).toBe("7");
    expect(mhz(14_074_568)).toBe("14.074568");
    expect(mhz(137_500)).toBe("0.1375");
    expect(mhz(null)).toBe("");
  });

  it("reads typed dates and times", () => {
    expect(parseUtc("2026-12-25", "0100")).toBe(T);
    expect(parseUtc("20261225", "01:00:30")).toBe(T + 30);
    expect(parseUtc("2026-02-30", "0100")).toBeNull();
    expect(parseUtc("2026-12-25", "2460")).toBeNull();
    expect(parseUtc("2026-12-25", "1")).toBeNull();
    expect(dayStart("2026-12-25")).toBe(T - 3600);
  });

  it("offers the usual report for the mode", () => {
    expect(defaultRst("cw")).toBe("599");
    expect(defaultRst("SSB")).toBe("59");
    expect(defaultRst("FT8")).toBe("");
  });

  it("shows the submode when there is one", () => {
    expect(modeLabel("MFSK", "FT4")).toBe("FT4");
    expect(modeLabel("FT8", null)).toBe("FT8");
  });
});
