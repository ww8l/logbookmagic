import type { TypedLookup } from "../api";

/** One log table row, as the app sends it (an array, to keep it small). */
export type RowTuple = [
  id: string,
  start: number | null,
  call: string | null,
  band: string | null,
  freqHz: number | null,
  mode: string | null,
  submode: string | null,
  rstSent: string | null,
  rstRcvd: string | null,
  name: string | null,
  grid: string | null,
  state: string | null,
  country: string | null,
  park: string | null,
  comment: string | null,
];

export const R = {
  id: 0,
  start: 1,
  call: 2,
  band: 3,
  freq: 4,
  mode: 5,
  submode: 6,
  sent: 7,
  rcvd: 8,
  name: 9,
  grid: 10,
  state: 11,
  country: 12,
  park: 13,
  comment: 14,
} as const;

const pad = (n: number, w = 2) => String(n).padStart(w, "0");

/** "2026-12-25" for a Unix time, in UTC. */
export function utcDate(secs: number | null): string {
  if (secs == null) return "";
  const d = new Date(secs * 1000);
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
}

/** "01:00:00" for a Unix time, in UTC. */
export function utcTime(secs: number | null): string {
  if (secs == null) return "";
  const d = new Date(secs * 1000);
  return `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())}`;
}

/**
 * Frequency in hertz as MHz text, without trailing zeros: 14074000 → "14.074".
 * Whole-number arithmetic only.
 */
export function mhz(hz: number | null): string {
  if (hz == null) return "";
  const whole = Math.floor(hz / 1_000_000);
  const rest = hz % 1_000_000;
  if (rest === 0) return String(whole);
  return `${whole}.${pad(rest, 6).replace(/0+$/, "")}`;
}

/**
 * Reads a typed date ("2026-12-25" or "20261225") and time ("0100", "01:00",
 * "010030" or "01:00:30") as a Unix time in UTC. Returns null if either
 * can't be read.
 */
export function parseUtc(date: string, time: string): number | null {
  const d = date.replace(/-/g, "").trim();
  const t = time.replace(/:/g, "").trim();
  if (!/^\d{8}$/.test(d) || !/^(\d{4}|\d{6})$/.test(t)) return null;
  const y = Number(d.slice(0, 4));
  const mo = Number(d.slice(4, 6));
  const day = Number(d.slice(6, 8));
  const h = Number(t.slice(0, 2));
  const mi = Number(t.slice(2, 4));
  const s = t.length === 6 ? Number(t.slice(4, 6)) : 0;
  if (mo < 1 || mo > 12 || day < 1 || h > 23 || mi > 59 || s > 59) return null;
  const ms = Date.UTC(y, mo - 1, day, h, mi, s);
  const back = new Date(ms);
  if (back.getUTCDate() !== day || back.getUTCMonth() !== mo - 1) return null;
  return ms / 1000;
}

/** Start of a UTC day typed as "2026-12-25", as a Unix time. */
export function dayStart(date: string): number | null {
  return parseUtc(date, "0000");
}

/** Two UTC dates, both included, as a start and an exclusive end. Blank is open. */
export function dateRange(from: string, to: string): [number | null, number | null] {
  const end = to ? dayStart(to) : null;
  return [from ? dayStart(from) : null, end == null ? null : end + 86_400];
}

/** What QRZ said about the call being typed, in one line. */
export function lookupLine(r: TypedLookup): string {
  if (r.error) return r.error;
  if (!r.found) return "Not on QRZ";
  const v = r.values;
  const place = v.county?.includes(",") ? `${v.county.split(",")[1]} County` : v.county;
  return `QRZ: ${[v.name, v.grid, place, v.state, v.country].filter(Boolean).join(" · ")}`;
}

/** What will be logged when no radio is there to supply it. */
export function noRadioLine(band: string, freq: string, mode: string): string {
  const f = freq.trim();
  const where = [band, f && `${f} MHz`].filter(Boolean).join(" ");
  if (!where) return "No radio connected. Choose a band or type a frequency.";
  return `No radio connected. Logging as ${where} ${mode}${f ? "" : ", no frequency"}`;
}

/** The usual report for a mode, offered as a default. */
export function defaultRst(mode: string): string {
  const m = mode.toUpperCase();
  if (["CW", "RTTY", "PSK", "PSK31", "OLIVIA", "HELL", "CONTESTI"].includes(m)) return "599";
  if (["SSB", "USB", "LSB", "FM", "AM", "DIGITALVOICE"].includes(m)) return "59";
  return "";
}

/** The mode as shown in the table: the submode if there is one. */
export function modeLabel(mode: string | null, submode: string | null): string {
  return submode || mode || "";
}
