import { useEffect, useState } from "react";
import { api, type QsoDetail } from "../api";
import { Button, Notice } from "../ui";
import { mhz, parseUtc, utcDate, utcTime } from "./format";

/** Fields with their own column, in the order shown, with labels. */
const FIELDS: [key: string, label: string][] = [
  ["call", "Call"],
  ["band", "Band"],
  ["freq_mhz", "MHz"],
  ["mode", "Mode"],
  ["submode", "Submode"],
  ["rst_sent", "Sent"],
  ["rst_rcvd", "Rcvd"],
  ["name", "Name"],
  ["grid", "Grid"],
  ["state", "State"],
  ["county", "County"],
  ["country", "Country"],
  ["cq_zone", "CQ zone"],
  ["itu_zone", "ITU zone"],
  ["park", "Park"],
  ["power", "Power"],
  ["comment", "Comment"],
  ["station_call", "Station call"],
  ["operator", "Operator"],
];

const COLUMN_KEYS = new Set([
  ...FIELDS.map((f) => f[0]),
  "freq_hz",
  "start_utc",
  "end_utc",
  "session_id",
]);

const LABELS: Record<string, string> = Object.fromEntries([
  ...FIELDS,
  ["freq_hz", "Frequency (Hz)"],
  ["start_utc", "Start"],
  ["end_utc", "End"],
  ["session_id", "Session"],
  ["deleted", "Deleted"],
]);

function shownValue(field: string, v: string | null): string {
  if (v == null) return "(cleared)";
  if (field === "start_utc" || field === "end_utc") {
    const n = Number(v);
    return `${utcDate(n)} ${utcTime(n)}`;
  }
  if (field === "deleted") return v === "1" ? "yes" : "no";
  return v;
}

/** A text box that saves when you leave it or press Enter, and reverts on Esc. */
function EditBox({
  value,
  onSave,
  mono = true,
}: {
  value: string;
  onSave: (v: string) => void;
  mono?: boolean;
}) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const save = () => {
    if (v !== value) onSave(v);
  };
  return (
    <input
      className={`w-full rounded border border-slate-200 px-1.5 py-0.5 text-sm ${mono ? "font-mono" : ""} focus:border-blue-400`}
      value={v}
      onChange={(e) => setV(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          save();
        } else if (e.key === "Escape") {
          e.stopPropagation();
          setV(value);
        }
      }}
    />
  );
}

export default function Editor({
  id,
  version,
  onLookUp,
  onEdit,
  onDelete,
  onRestore,
  onClose,
}: {
  id: string;
  /** Changes whenever the log changes, so the panel reloads. */
  version: number;
  onLookUp: () => void;
  onEdit: (id: string, key: string, value: string | null, old: string | null) => Promise<void>;
  onDelete: (id: string) => void;
  onRestore: (id: string) => void;
  onClose: () => void;
}) {
  const [d, setD] = useState<QsoDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<"fields" | "history" | "original">("fields");

  useEffect(() => {
    api.qsoDetail(id).then(setD, (e) => setError(String(e)));
  }, [id, version]);

  if (error) return <Notice kind="error">{error}</Notice>;
  if (!d) return <p className="p-3 text-sm text-slate-500">Loading…</p>;

  const f = d.fields;
  const value = (key: string) =>
    key === "freq_mhz" ? mhz(f.freq_hz ? Number(f.freq_hz) : null) : (f[key] ?? "");
  const save = (key: string, old: string | null) => async (v: string) => {
    setError(null);
    try {
      await onEdit(id, key, v.trim() === "" ? null : v, old);
    } catch (e) {
      setError(String(e));
    }
  };
  const start = f.start_utc ? Number(f.start_utc) : null;
  const end = f.end_utc ? Number(f.end_utc) : null;
  const timeEditor = (key: "start_utc" | "end_utc", cur: number | null) => {
    const commit = (date: string, time: string) => {
      if (!date && !time) return onEdit(id, key, null, cur == null ? null : String(cur));
      const t = parseUtc(date, time);
      if (t == null) {
        setError("The date or time can't be read. Use YYYY-MM-DD and HH:MM:SS.");
        return;
      }
      return onEdit(id, key, String(t), cur == null ? null : String(cur)).catch((e) =>
        setError(String(e)),
      );
    };
    return (
      <div className="flex gap-1">
        <EditBox value={utcDate(cur)} onSave={(v) => commit(v, utcTime(cur) || "0000")} />
        <EditBox value={utcTime(cur)} onSave={(v) => commit(utcDate(cur) || utcDate(start), v)} />
      </div>
    );
  };
  const extras = Object.keys(f)
    .filter((k) => !COLUMN_KEYS.has(k))
    .sort();

  return (
    <aside className="flex w-96 shrink-0 flex-col gap-2 overflow-auto rounded border border-slate-200 bg-white p-3 text-sm">
      <div className="flex items-center gap-2">
        <h2 className="font-mono text-base font-semibold">{f.call ?? "(no call)"}</h2>
        {d.deleted && <span className="rounded bg-red-100 px-1.5 text-xs text-red-800">deleted</span>}
        <button type="button" className="ml-auto text-slate-400 hover:text-slate-700" onClick={onClose} aria-label="Close">
          ✕
        </button>
      </div>
      <nav className="flex gap-3 border-b border-slate-200 text-sm">
        {(["fields", "history", "original"] as const).map((t) => (
          <button
            key={t}
            type="button"
            onClick={() => setTab(t)}
            className={`-mb-px border-b-2 pb-1 ${tab === t ? "border-blue-700 text-blue-800" : "border-transparent text-slate-500"}`}
          >
            {t === "fields" ? "Fields" : t === "history" ? `History (${d.history.length})` : `Original (${d.origins.length})`}
          </button>
        ))}
      </nav>
      {error && <Notice kind="error">{error}</Notice>}

      {tab === "fields" && (
        <>
          <table className="w-full">
            <tbody>
              <tr>
                <td className="w-24 pr-2 text-slate-500">Start UTC</td>
                <td>{timeEditor("start_utc", start)}</td>
              </tr>
              <tr>
                <td className="pr-2 text-slate-500">End UTC</td>
                <td>{timeEditor("end_utc", end)}</td>
              </tr>
              {FIELDS.map(([key, label]) => (
                <tr key={key}>
                  <td className="pr-2 text-slate-500">{label}</td>
                  <td>
                    <EditBox
                      value={value(key)}
                      mono={!["name", "comment", "county", "country"].includes(key)}
                      onSave={save(key, key === "freq_mhz" ? value(key) || null : (f[key] ?? null))}
                    />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {extras.length > 0 && (
            <>
              <h3 className="mt-2 text-xs font-semibold uppercase text-slate-500">Other ADIF fields</h3>
              <table className="w-full">
                <tbody>
                  {extras.map((k) => (
                    <tr key={k}>
                      <td className="max-w-32 truncate pr-2 font-mono text-xs text-slate-500" title={k}>
                        {k}
                      </td>
                      <td>
                        <EditBox value={f[k]} onSave={save(k, f[k])} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
          <div className="mt-2 flex gap-2">
            {d.deleted ? (
              <Button onClick={() => onRestore(id)}>Restore</Button>
            ) : (
              <>
                <Button onClick={onLookUp}>Look up on QRZ</Button>
                <Button onClick={() => onDelete(id)}>Delete QSO</Button>
              </>
            )}
          </div>
        </>
      )}

      {tab === "history" && (
        <ol className="flex flex-col gap-1">
          {[...d.history].reverse().map((h, i) => (
            <li key={i} className="border-b border-slate-100 pb-1">
              <div>
                <span className="text-slate-500">{LABELS[h.field] ?? h.field}:</span>{" "}
                <span className="font-mono">{shownValue(h.field, h.value)}</span>
              </div>
              <div className="text-xs text-slate-400">
                {h.source} · {new Date(h.time_ms).toISOString().replace("T", " ").slice(0, 19)} UTC
                {!h.this_device && " · another device"}
              </div>
            </li>
          ))}
        </ol>
      )}

      {tab === "original" &&
        (d.origins.length === 0 ? (
          <p className="text-slate-500">Typed in this app, so there is no original file record.</p>
        ) : (
          d.origins.map((o, i) => (
            <pre key={i} className="whitespace-pre-wrap break-all rounded bg-slate-50 p-2 font-mono text-xs">
              {o}
            </pre>
          ))
        ))}
    </aside>
  );
}
