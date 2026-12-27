import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, type CheckResult } from "../api";
import { exportName, qsos, rangeExportName } from "../importText";
import { dateRange } from "../log/format";
import { Button, Notice } from "../ui";

const dateInput = "rounded border border-slate-300 bg-panel px-2 py-1";

export default function ExportScreen() {
  const [busy, setBusy] = useState(false);
  const [byDate, setByDate] = useState(false);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [count, setCount] = useState<number | null>(null);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [check, setCheck] = useState<CheckResult | null>(null);

  const backwards = byDate && from !== "" && to !== "" && from > to;
  const ready = !byDate || ((from !== "" || to !== "") && !backwards);

  // How many QSOs the dates cover, so a wrong date shows before saving.
  useEffect(() => {
    setCount(null);
    if (!byDate || !ready) return;
    let current = true;
    api
      .exportCount(...dateRange(from, to))
      .then((n) => current && setCount(n))
      .catch((e) => current && setMessage({ kind: "error", text: String(e) }));
    return () => {
      current = false;
    };
  }, [byDate, ready, from, to]);

  async function doExport() {
    const [fromUtc, toUtc] = byDate ? dateRange(from, to) : [null, null];
    const path = await save({
      defaultPath: byDate ? rangeExportName(from, to) : exportName(new Date()),
      filters: [{ name: "ADIF", extensions: ["adi"] }],
    });
    if (!path) return;
    setBusy(true);
    setMessage(null);
    try {
      const n = await api.exportLog(path, fromUtc, toUtc);
      setMessage({ kind: "ok", text: `Exported ${qsos(n)} to ${path}` });
    } catch (e) {
      setMessage({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  async function doCheck() {
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "ADIF", extensions: ["adi", "adif", "ADI", "ADIF"] }],
    });
    if (typeof path !== "string") return;
    setBusy(true);
    setCheck(null);
    setMessage(null);
    try {
      setCheck(await api.losslessCheck(path));
    } catch (e) {
      setMessage({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex max-w-4xl flex-col gap-6">
      <section className="flex flex-col gap-2">
        <h2 className="font-semibold">Export</h2>
        <p className="text-sm text-slate-500">
          Writes QSOs (not deleted ones) to an ADIF file, with every field.
        </p>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
          <label className="flex items-center gap-1.5">
            <input type="radio" name="range" checked={!byDate} onChange={() => setByDate(false)} />
            Full log
          </label>
          <label className="flex items-center gap-1.5">
            <input type="radio" name="range" checked={byDate} onChange={() => setByDate(true)} />
            Date range
          </label>
          {byDate && (
            <>
              <label className="text-slate-600">
                From{" "}
                <input
                  type="date"
                  className={dateInput}
                  value={from}
                  onChange={(e) => setFrom(e.target.value)}
                />
              </label>
              <label className="text-slate-600">
                to{" "}
                <input
                  type="date"
                  className={dateInput}
                  value={to}
                  onChange={(e) => setTo(e.target.value)}
                />
              </label>
              <span className={backwards ? "text-red-700" : "text-slate-500 tabular-nums"}>
                {backwards ? "The first date is after the last." : count != null && qsos(count)}
              </span>
            </>
          )}
        </div>
        {byDate && (
          <p className="text-sm text-slate-500">
            Dates are UTC, and both days are included. Leave one blank for no limit on that end.
          </p>
        )}
        <div>
          <Button
            kind="primary"
            onClick={doExport}
            disabled={busy || !ready || (byDate && !count)}
          >
            {byDate ? "Export these dates…" : "Export full log…"}
          </Button>
        </div>
      </section>

      <section className="flex flex-col gap-2">
        <h2 className="font-semibold">Lossless check</h2>
        <p className="text-sm text-slate-500">
          Imports a file into a scratch log in memory, exports it, imports that again and compares
          every field with the original. Your log and the file are not changed.
        </p>
        <div>
          <Button onClick={doCheck} disabled={busy}>
            Check a file…
          </Button>
          {busy && <span className="ml-3 text-sm text-slate-500">Working…</span>}
        </div>
      </section>

      {message && <Notice kind={message.kind}>{message.text}</Notice>}
      {check && (
        <section className="flex flex-col gap-2">
          <Notice kind={check.passed ? "ok" : "error"}>
            {check.passed ? "Passed: nothing lost." : "Something was lost. Details below."}
          </Notice>
          <pre className="max-h-[60vh] overflow-auto rounded border border-slate-200 bg-panel p-3 text-xs">
            {check.report}
          </pre>
        </section>
      )}
    </div>
  );
}
