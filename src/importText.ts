import type { Preview, ServiceCount } from "./api";

/** "1 QSO" / "2 QSOs". */
export function qsos(n: number): string {
  return `${n.toLocaleString("en-US")} ${n === 1 ? "QSO" : "QSOs"}`;
}

/** The last part of a path, for display. */
export function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/** What the upload checkbox will do to one service, in words. */
export function serviceLine(s: ServiceCount, upload: boolean): string {
  const sent = s.already_sent > 0 ? `; ${qsos(s.already_sent)} already sent` : "";
  if (!upload) return `none (held)${sent}`;
  return `${qsos(s.would_upload)} pending${sent}`;
}

/** True when the import can go ahead. */
export function canImport(p: Preview, stationCall: string): boolean {
  return p.missing_station_call === 0 || stationCall.trim().length > 0;
}

/** Default name for a date-range export; a blank date leaves that end open. */
export function rangeExportName(from: string, to: string): string {
  const day = (d: string) => d.replaceAll("-", "");
  if (from && from === to) return `logbookmagic-on-${day(from)}.adi`;
  const parts = [from && `from-${day(from)}`, to && `to-${day(to)}`].filter(Boolean);
  return `logbookmagic-${parts.join("-")}.adi`;
}

/** Default export file name, such as logbookmagic-20261221.adi. */
export function exportName(now: Date): string {
  const y = now.getUTCFullYear();
  const m = String(now.getUTCMonth() + 1).padStart(2, "0");
  const d = String(now.getUTCDate()).padStart(2, "0");
  return `logbookmagic-${y}${m}${d}.adi`;
}
