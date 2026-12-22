import { useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, type CheckResult } from "../api";
import { exportName, qsos } from "../importText";
import { Button, Notice } from "../ui";

export default function ExportScreen() {
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [check, setCheck] = useState<CheckResult | null>(null);

  async function doExport() {
    const path = await save({
      defaultPath: exportName(new Date()),
      filters: [{ name: "ADIF", extensions: ["adi"] }],
    });
    if (!path) return;
    setBusy(true);
    setMessage(null);
    try {
      const n = await api.exportLog(path);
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
          Writes every QSO in the log (not deleted ones) to an ADIF file, with every field.
        </p>
        <div>
          <Button kind="primary" onClick={doExport} disabled={busy}>
            Export full log…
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
          <pre className="max-h-[60vh] overflow-auto rounded border border-slate-200 bg-white p-3 text-xs">
            {check.report}
          </pre>
        </section>
      )}
    </div>
  );
}
