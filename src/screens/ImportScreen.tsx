import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type ImportDone, type Preview } from "../api";
import { canImport, fileName, qsos, serviceLine } from "../importText";
import { Button, Notice, Row } from "../ui";

const SUGGESTED_CALL = "WW8L";

export default function ImportScreen({ onImported }: { onImported: () => void }) {
  const [path, setPath] = useState<string | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [stationCall, setStationCall] = useState(SUGGESTED_CALL);
  const [upload, setUpload] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<ImportDone | null>(null);
  const [showProblems, setShowProblems] = useState(false);

  async function load(p: string, call: string | null) {
    setBusy(true);
    setError(null);
    try {
      setPreview(await api.previewImport(p, call));
    } catch (e) {
      setError(String(e));
      setPreview(null);
    } finally {
      setBusy(false);
    }
  }

  async function choose() {
    const picked = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "ADIF", extensions: ["adi", "adif", "ADI", "ADIF"] }],
    });
    if (typeof picked !== "string") return;
    setPath(picked);
    setDone(null);
    setUpload(false);
    setShowProblems(false);
    setStationCall(SUGGESTED_CALL);
    await load(picked, null);
  }

  async function doImport() {
    if (!path || !preview) return;
    setBusy(true);
    setError(null);
    try {
      const call = preview.missing_station_call > 0 ? stationCall.trim() : null;
      setDone(await api.runImport(path, upload, call, preview.fingerprint));
      setPreview(null);
      onImported();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex max-w-3xl flex-col gap-4">
      <div className="flex items-center gap-3">
        <Button kind="primary" onClick={choose} disabled={busy}>
          Choose ADIF file…
        </Button>
        {path && <span className="text-sm text-slate-600">{fileName(path)}</span>}
        {busy && <span className="text-sm text-slate-500">Working…</span>}
      </div>
      <p className="text-sm text-slate-500">
        The file is only read, never changed. Nothing is saved until you press Import.
      </p>

      {error && <Notice kind="error">{error}</Notice>}

      {done && (
        <Notice kind="ok">
          Imported: {qsos(done.added)} added, {qsos(done.merged)} merged with close QSOs,{" "}
          {qsos(done.duplicates)} already in the log
          {done.fields_filled > 0 && ` (${done.fields_filled} blank fields filled)`}.
          {done.reviews > 0 && ` ${qsos(done.reviews)} are on the review list.`}
        </Notice>
      )}

      {preview && (
        <>
          <section>
            <h2 className="mb-1 font-semibold">What this file holds</h2>
            <table className="text-sm">
              <tbody>
                {preview.program && <Row label="Written by" value={preview.program} />}
                <Row label="Records in the file" value={preview.records.toLocaleString("en-US")} />
                <Row label="New QSOs" value={preview.new.toLocaleString("en-US")} />
                <Row label="Already in the log" value={preview.duplicates.toLocaleString("en-US")} />
                <Row
                  label="Close to a QSO in the log: merge"
                  value={preview.merges.toLocaleString("en-US")}
                />
                <Row
                  label="Need review (added, uploads held)"
                  value={preview.reviews.toLocaleString("en-US")}
                />
              </tbody>
            </table>
            {preview.unfinished_record && (
              <p className="mt-1 text-sm text-amber-700">
                The file ends partway through a record. That record is not imported.
              </p>
            )}
            {preview.windows_1252 && (
              <p className="mt-1 text-sm text-slate-600">
                The file isn't UTF-8; it was read as Windows-1252.
              </p>
            )}
          </section>

          {preview.missing_station_call > 0 && (
            <section className="rounded border border-amber-300 bg-amber-50 p-3 text-sm">
              <p className="mb-2">
                {qsos(preview.missing_station_call)} have no station call. Which call were they
                made with?
              </p>
              <div className="flex items-center gap-2">
                <input
                  className="w-32 rounded border border-slate-300 px-2 py-1 uppercase"
                  value={stationCall}
                  onChange={(e) => setStationCall(e.target.value.toUpperCase())}
                />
                <Button onClick={() => path && load(path, stationCall.trim() || null)}>
                  Use this call
                </Button>
              </div>
            </section>
          )}

          <section>
            <label className="flex items-center gap-2 font-semibold">
              <input
                type="checkbox"
                checked={upload}
                onChange={(e) => setUpload(e.target.checked)}
              />
              Upload to external services
            </label>
            <p className="mb-2 text-sm text-slate-500">
              {upload
                ? "New QSOs will wait to be uploaded. Nothing is sent yet: uploading arrives in a later version."
                : "New QSOs will be held and never uploaded automatically."}
            </p>
            <table className="text-sm">
              <tbody>
                {preview.services.map((s) => (
                  <Row key={s.service} label={s.service} value={serviceLine(s, upload)} />
                ))}
              </tbody>
            </table>
          </section>

          {preview.problem_count > 0 && (
            <section>
              <button
                type="button"
                className="text-sm text-blue-700 underline"
                onClick={() => setShowProblems(!showProblems)}
              >
                {showProblems ? "Hide" : "Show"} {preview.problem_count}{" "}
                {preview.problem_count === 1 ? "note" : "notes"} about the file
              </button>
              {showProblems && (
                <ul className="mt-1 max-h-64 overflow-auto rounded border border-slate-200 p-2 text-sm">
                  {preview.problems.map((p, i) => (
                    <li key={i}>
                      {p.record ? `Record ${p.record}: ` : ""}
                      {p.message}
                    </li>
                  ))}
                  {preview.problem_count > preview.problems.length && (
                    <li>…and {preview.problem_count - preview.problems.length} more</li>
                  )}
                </ul>
              )}
            </section>
          )}

          <div>
            <Button
              kind="primary"
              onClick={doImport}
              disabled={busy || !canImport(preview, stationCall)}
            >
              Import
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
