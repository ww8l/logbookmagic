import { useCallback, useEffect, useState } from "react";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { api, type FolderView } from "../api";
import { Button, Notice } from "../ui";

function when(s: number | null): string {
  if (!s) return "not yet";
  const d = new Date(s * 1000).toISOString();
  return `${d.slice(0, 10)} ${d.slice(11, 19)} UTC`;
}

function FolderCard({
  f,
  onChanged,
  onError,
}: {
  f: FolderView;
  onChanged: () => void;
  onError: (e: string) => void;
}) {
  const [call, setCall] = useState(f.station_call);
  useEffect(() => setCall(f.station_call), [f.station_call]);

  const save = (upload: boolean, stationCall: string) =>
    api.setWatchFolder(f.id, upload, stationCall).then(onChanged, (e) => {
      onError(String(e));
      setCall(f.station_call);
    });

  const remove = async () => {
    const yes = await ask(
      `Stop watching ${f.path}? QSOs already imported from it stay in the log.`,
      { title: "Stop watching", kind: "warning", okLabel: "Stop watching" },
    );
    if (yes) api.removeWatchFolder(f.id).then(onChanged, (e) => onError(String(e)));
  };

  return (
    <section className="rounded border border-slate-200 bg-white p-3">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <div className="truncate font-medium" title={f.path}>
            {f.path}
          </div>
          <div className="text-xs text-slate-500">Last checked {when(f.checked_at)}</div>
        </div>
        <Button onClick={remove}>Stop watching</Button>
      </div>
      {f.error && (
        <div className="mt-2">
          <Notice kind="error">{f.error}. It will be tried again every few seconds.</Notice>
        </div>
      )}
      <div className="mt-3 flex flex-wrap items-center gap-6 text-sm">
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={f.upload}
            onChange={(e) => save(e.target.checked, f.station_call)}
          />
          Upload to external services
        </label>
        <label className="flex items-center gap-2">
          Station call for records without one
          <input
            className="w-28 rounded border border-slate-300 px-2 py-1 font-mono uppercase"
            value={call}
            onChange={(e) => setCall(e.target.value.toUpperCase())}
            onBlur={() => call.trim() !== f.station_call && save(f.upload, call)}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
        </label>
      </div>
      <p className="mt-1 text-xs text-slate-500">
        {f.upload
          ? "New QSOs from this folder will be uploaded once uploads exist (step 1B)."
          : "New QSOs from this folder are held: they are never uploaded automatically."}{" "}
        Changes apply to QSOs read from now on.
      </p>
      <table className="mt-3 w-full text-sm">
        <thead>
          <tr className="border-b border-slate-200 text-left text-xs text-slate-500">
            <th className="py-1 font-normal">File</th>
            <th className="py-1 text-right font-normal">QSOs added</th>
            <th className="py-1 text-right font-normal">To review</th>
            <th className="py-1 pl-6 font-normal">State</th>
          </tr>
        </thead>
        <tbody>
          {f.files.length === 0 && (
            <tr>
              <td colSpan={4} className="py-2 text-slate-500">
                No ADIF files read yet. Files ending in .adi or .adif show up here.
              </td>
            </tr>
          )}
          {f.files.map((w) => (
            <tr key={w.path} className="border-b border-slate-100 last:border-0">
              <td className="py-1" title={w.path}>
                {w.name}
              </td>
              <td className="py-1 text-right tabular-nums">{w.added.toLocaleString()}</td>
              <td className="py-1 text-right tabular-nums">{w.reviews.toLocaleString()}</td>
              <td className="py-1 pl-6">
                {w.error ? (
                  <span className="text-red-700">{w.error}</span>
                ) : w.waiting ? (
                  <span className="text-amber-700">Waiting for the rest of a record</span>
                ) : (
                  <span className="text-slate-500">Read {when(w.read_at)}</span>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

export default function FoldersScreen({ outside }: { outside: number }) {
  const [folders, setFolders] = useState<FolderView[] | null>(null);
  const [call, setCall] = useState("WW8L");
  const [upload, setUpload] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    api.listWatchFolders().then(setFolders, (e) => setError(String(e)));
  }, []);

  useEffect(() => {
    api.getSetting("station_call").then((v) => v && setCall(v));
  }, []);

  // Reload on news from the app, and every few seconds for "last checked".
  useEffect(() => {
    load();
    const t = setInterval(load, 3000);
    return () => clearInterval(t);
  }, [load, outside]);

  const add = async () => {
    setError(null);
    const picked = await open({ directory: true, title: "Choose a folder to watch" });
    if (typeof picked !== "string") return;
    api.addWatchFolder(picked, upload, call).then(load, (e) => setError(String(e)));
  };

  return (
    <div className="mx-auto max-w-4xl space-y-4">
      <section className="rounded border border-slate-200 bg-white p-3">
        <h2 className="font-semibold">Watched folders</h2>
        <p className="mt-1 text-sm text-slate-600">
          ADIF files in a watched folder are imported when they appear, and again whenever they
          grow, such as WSJT-X’s <span className="font-mono">wsjtx_log.adi</span>. Only new records
          are added, and a record is read only once it is complete. The files are only ever read:
          never changed, moved or deleted. Folders inside the folder are not watched.
        </p>
        <div className="mt-3 flex flex-wrap items-center gap-6 text-sm">
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={upload}
              onChange={(e) => setUpload(e.target.checked)}
            />
            Upload to external services
          </label>
          <label className="flex items-center gap-2">
            Station call for records without one
            <input
              className="w-28 rounded border border-slate-300 px-2 py-1 font-mono uppercase"
              value={call}
              onChange={(e) => setCall(e.target.value.toUpperCase())}
            />
          </label>
          <Button kind="primary" onClick={add} disabled={!call.trim()}>
            Add folder…
          </Button>
        </div>
        <p className="mt-1 text-xs text-slate-500">
          Files already in the folder are imported too. Contacts already in the log are not added
          twice.
        </p>
      </section>
      {error && <Notice kind="error">{error}</Notice>}
      {folders?.length === 0 && <Notice kind="info">No folders are being watched.</Notice>}
      {folders?.map((f) => (
        <FolderCard key={f.id} f={f} onChanged={load} onError={setError} />
      ))}
    </div>
  );
}
