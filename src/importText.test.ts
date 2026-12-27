import { describe, expect, it } from "vitest";
import { canImport, exportName, fileName, qsos, rangeExportName, serviceLine } from "./importText";
import type { Preview } from "./api";

const preview = (missing: number): Preview => ({
  fingerprint: "x",
  records: 1,
  new: 1,
  duplicates: 0,
  merges: 0,
  reviews: 0,
  missing_station_call: missing,
  services: [],
  problems: [],
  problem_count: 0,
  unfinished_record: false,
  program: null,
  windows_1252: false,
});

describe("import screen text", () => {
  it("counts QSOs", () => {
    expect(qsos(1)).toBe("1 QSO");
    expect(qsos(12345)).toBe("12,345 QSOs");
  });

  it("names files on any platform", () => {
    expect(fileName("/Users/x/wsjtx_log.adi")).toBe("wsjtx_log.adi");
    expect(fileName("C:\\Logs\\rumlog.adi")).toBe("rumlog.adi");
  });

  it("says nothing uploads when the box is unchecked", () => {
    const s = { service: "LoTW", would_upload: 10, already_sent: 2 };
    expect(serviceLine(s, false)).toBe("none (held); 2 QSOs already sent");
    expect(serviceLine(s, true)).toBe("10 QSOs pending; 2 QSOs already sent");
  });

  it("needs a station call only when records lack one", () => {
    expect(canImport(preview(0), "")).toBe(true);
    expect(canImport(preview(3), "  ")).toBe(false);
    expect(canImport(preview(3), "WW8L")).toBe(true);
  });

  it("names exports by UTC date", () => {
    expect(exportName(new Date(Date.UTC(2027, 0, 1, 3)))).toBe("logbookmagic-20270101.adi");
  });

  it("names date-range exports by their dates", () => {
    const name = rangeExportName;
    expect(name("2026-12-01", "2026-12-24")).toBe("logbookmagic-from-20261201-to-20261224.adi");
    expect(name("2026-12-01", "2026-12-01")).toBe("logbookmagic-on-20261201.adi");
    expect(name("2026-12-01", "")).toBe("logbookmagic-from-20261201.adi");
    expect(name("", "2026-12-24")).toBe("logbookmagic-to-20261224.adi");
  });
});
