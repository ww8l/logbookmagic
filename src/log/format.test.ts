import { describe, expect, it } from "vitest";
import { dateRange, dayStart, defaultRst, lookupLine, mhz, modeLabel, noRadioLine, parseUtc, utcDate, utcTime } from "./format";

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
    expect(dateRange("2026-12-25", "2026-12-25")).toEqual([T - 3600, T - 3600 + 86_400]);
    expect(dateRange("", "")).toEqual([null, null]);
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

describe("lookupLine", () => {
  it("shows what was found, and says so when nothing was", () => {
    const values = { name: "Pat Example", grid: "EN80ab", state: "OH", county: "OH,Franklin", country: "United States" };
    expect(lookupLine({ found: true, values, error: null })).toBe(
      "QRZ: Pat Example · EN80ab · Franklin County · OH · United States",
    );
    expect(lookupLine({ found: true, values: { name: "Pat" }, error: null })).toBe("QRZ: Pat");
    expect(lookupLine({ found: false, values: {}, error: null })).toBe("Not on QRZ");
    expect(lookupLine({ found: false, values: {}, error: "Can't reach QRZ" })).toBe("Can't reach QRZ");
  });
});

describe("noRadioLine", () => {
  it("says what will be logged and what is missing", () => {
    expect(noRadioLine("20m", "", "CW")).toBe(
      "No radio connected. Logging as 20m CW, no frequency",
    );
    expect(noRadioLine("20m", " 14.025 ", "CW")).toBe(
      "No radio connected. Logging as 20m 14.025 MHz CW",
    );
    expect(noRadioLine("", " ", "SSB")).toContain("Choose a band");
  });
});
