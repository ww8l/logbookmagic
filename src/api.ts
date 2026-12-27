import { invoke } from "@tauri-apps/api/core";
import type { RowTuple } from "./log/format";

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

export interface Filter {
  text: string | null;
  band: string | null;
  mode: string | null;
  from_utc: number | null;
  to_utc: number | null;
}

export interface Earlier {
  total: number;
  recent: RowTuple[];
}

export interface EntryArgs {
  station_call: string;
  call: string;
  start_utc: number;
  end_utc: number | null;
  band: string | null;
  freq_mhz: string | null;
  mode: string;
  rst_sent: string | null;
  rst_rcvd: string | null;
  name: string | null;
  grid: string | null;
  comment: string | null;
}

export interface HistoryItem {
  field: string;
  value: string | null;
  source: "operator" | "import" | "lookup";
  time_ms: number;
  this_device: boolean;
}

export interface QsoDetail {
  id: string;
  deleted: boolean;
  fields: Record<string, string>;
  history: HistoryItem[];
  origins: string[];
}

export interface WatchedFileView {
  name: string;
  path: string;
  added: number;
  reviews: number;
  waiting: boolean;
  read_at: number;
  error: string | null;
}

export interface FolderView {
  id: string;
  path: string;
  upload: boolean;
  station_call: string;
  checked_at: number | null;
  error: string | null;
  files: WatchedFileView[];
}

/** Sent by the app when a watched folder brought something in. */
export interface WatchNews {
  added: number;
  reviews: number;
  files: string[];
  errors: string[];
}

export interface LookupStatus {
  signed_in_as: string | null;
  subscribed_until: string | null;
  lookups_today: string | null;
  /** A notice from QRZ. */
  message: string | null;
  error: string | null;
  waiting: number;
}

/** What a lookup would fill in for the contact being typed. */
export interface TypedLookup {
  found: boolean;
  values: Partial<
    Record<"name" | "grid" | "state" | "county" | "country" | "cq_zone" | "itu_zone", string>
  >;
  error: string | null;
}

export const api = {
  lookupTyped: (call: string, grid: string) =>
    invoke<TypedLookup | null>("lookup_typed", { call, grid }),
  lookupStatus: () => invoke<LookupStatus>("lookup_status"),
  lookupSignIn: (username: string, password: string) =>
    invoke<void>("lookup_sign_in", { username, password }),
  lookupSignOut: () => invoke<void>("lookup_sign_out"),
  queueLookups: (ids: string[]) => invoke<void>("queue_lookups", { ids }),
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
  exportCount: (fromUtc: number | null, toUtc: number | null) =>
    invoke<number>("export_count", { fromUtc, toUtc }),
  exportLog: (path: string, fromUtc: number | null, toUtc: number | null) =>
    invoke<number>("export_log", { path, fromUtc, toUtc }),
  losslessCheck: (path: string) => invoke<CheckResult>("lossless_check", { path }),
  queryLog: (filter: Filter) => invoke<RowTuple[]>("query_log", { filter }),
  bandsAndModes: () => invoke<[string[], string[]]>("bands_and_modes"),
  earlierContacts: (call: string) => invoke<Earlier>("earlier_contacts", { call }),
  getSetting: (key: string) => invoke<string | null>("get_setting", { key }),
  setSetting: (key: string, value: string) => invoke<void>("set_setting", { key, value }),
  logQso: (entry: EntryArgs) => invoke<string>("log_qso", { entry }),
  qsoDetail: (id: string) => invoke<QsoDetail>("qso_detail", { id }),
  editField: (id: string, key: string, value: string | null) =>
    invoke<void>("edit_field", { id, key, value }),
  deleteQso: (id: string) => invoke<void>("delete_qso", { id }),
  restoreQso: (id: string) => invoke<void>("restore_qso", { id }),
  listWatchFolders: () => invoke<FolderView[]>("list_watch_folders"),
  addWatchFolder: (path: string, upload: boolean, stationCall: string) =>
    invoke<void>("add_watch_folder", { path, upload, stationCall }),
  setWatchFolder: (id: string, upload: boolean, stationCall: string) =>
    invoke<void>("set_watch_folder", { id, upload, stationCall }),
  removeWatchFolder: (id: string) => invoke<void>("remove_watch_folder", { id }),
};
