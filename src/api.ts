import { invoke } from "@tauri-apps/api/core";

export interface LogSummary {
  qsos: number;
  open_reviews: number;
  path: string;
}

export interface ServiceCount {
  service: string;
  would_upload: number;
  already_sent: number;
}

export interface Problem {
  record: number | null;
  message: string;
}

export interface Preview {
  fingerprint: string;
  records: number;
  new: number;
  duplicates: number;
  merges: number;
  reviews: number;
  missing_station_call: number;
  services: ServiceCount[];
  problems: Problem[];
  problem_count: number;
  unfinished_record: boolean;
  program: string | null;
  windows_1252: boolean;
}

export interface ImportDone {
  added: number;
  duplicates: number;
  merged: number;
  reviews: number;
  fields_filled: number;
}

export interface QsoView {
  id: string;
  fields: Record<string, string>;
}

export interface ReviewView {
  id: number;
  reason: string;
  seconds_apart: number | null;
  imported: QsoView | null;
  other: QsoView | null;
}

export interface CheckResult {
  passed: boolean;
  report: string;
}

export const api = {
  coreVersion: () => invoke<string>("core_version"),
  logSummary: () => invoke<LogSummary>("log_summary"),
  previewImport: (path: string, stationCall: string | null) =>
    invoke<Preview>("preview_import", { path, stationCall }),
  runImport: (
    path: string,
    upload: boolean,
    stationCall: string | null,
    fingerprintSeen: string,
  ) => invoke<ImportDone>("run_import", { path, upload, stationCall, fingerprintSeen }),
  listReviews: () => invoke<ReviewView[]>("list_reviews"),
  resolveReview: (id: number, merge: boolean) => invoke<void>("resolve_review", { id, merge }),
  keepAllReviews: () => invoke<number>("keep_all_reviews"),
  exportLog: (path: string) => invoke<number>("export_log", { path }),
  losslessCheck: (path: string) => invoke<CheckResult>("lossless_check", { path }),
};
