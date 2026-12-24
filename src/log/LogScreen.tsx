import { useCallback, useEffect, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, type Earlier, type EntryArgs, type Filter } from "../api";
import { MOD } from "../appInfo";
import { Notice } from "../ui";
import EarlierPanel from "./EarlierPanel";
import Editor from "./Editor";
import EntryBar from "./EntryBar";
import FilterBar, { EMPTY_FILTER, type FilterState } from "./FilterBar";
import { dayStart, type RowTuple } from "./format";
import LogTable from "./LogTable";

interface UndoItem {
  label: string;
  run: () => Promise<void>;
}

function toFilter(f: FilterState): Filter {
  const to = f.to ? dayStart(f.to) : null;
  return {
    text: f.text.trim() || null,
    band: f.band || null,
    mode: f.mode || null,
    from_utc: f.from ? dayStart(f.from) : null,
    to_utc: to == null ? null : to + 86_400,
  };
}

/** True if ⌘Z here should undo typing rather than the last log change. */
const hasTextToUndo = (el: Element | null) =>
  (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) && el.value !== "";

export default function LogScreen({
  onChanged,
  outside,
}: {
  onChanged: () => void;
  /** Goes up when QSOs arrive from elsewhere, such as a watched folder. */
  outside: number;
}) {
  const [rows, setRows] = useState<RowTuple[] | null>(null);
  const [filter, setFilter] = useState<FilterState>(EMPTY_FILTER);
  const [bands, setBands] = useState<string[]>([]);
  const [modes, setModes] = useState<string[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const [stationCall, setStationCall] = useState("WW8L");
  const [typedCall, setTypedCall] = useState("");
  const [earlier, setEarlier] = useState<Earlier | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const undo = useRef<UndoItem[]>([]);
  const [undoLabel, setUndoLabel] = useState<string | null>(null);
  const callRef = useRef<HTMLInputElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  // Load the station call once.
  useEffect(() => {
    api.getSetting("station_call").then((v) => v && setStationCall(v));
  }, []);

  const changeStation = (c: string) => {
    setStationCall(c);
    if (c.trim()) api.setSetting("station_call", c.trim());
  };

  // Reload the table when the filter or the log changes.
  useEffect(() => {
    let live = true;
    const t = setTimeout(
      () => {
        api.queryLog(toFilter(filter)).then(
          (r) => live && setRows(r),
          (e) => live && setError(String(e)),
        );
      },
      filter.text ? 200 : 0,
    );
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [filter, version, outside]);

  useEffect(() => {
    api.bandsAndModes().then(([b, m]) => {
      setBands(b);
      setModes(m);
    });
  }, [version, outside]);

  // Earlier contacts, as the call is typed.
  useEffect(() => {
    if (typedCall.length < 3) {
      setEarlier(null);
      return;
    }
    let live = true;
    const t = setTimeout(() => {
      api.earlierContacts(typedCall).then((e) => live && setEarlier(e));
    }, 120);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [typedCall, version]);

  const changed = useCallback(() => {
    setVersion((v) => v + 1);
    onChanged();
  }, [onChanged]);

  const pushUndo = (item: UndoItem) => {
    undo.current.push(item);
    if (undo.current.length > 100) undo.current.shift();
    setUndoLabel(item.label);
  };

  const doUndo = useCallback(async () => {
    const item = undo.current.pop();
    if (!item) return;
    setError(null);
    try {
      await item.run();
      setStatus(`Undone: ${item.label}`);
      changed();
    } catch (e) {
      setError(String(e));
    }
    setUndoLabel(undo.current.length ? undo.current[undo.current.length - 1].label : null);
  }, [changed]);

  // Keyboard: ⌘Z undo (outside text boxes), ⌘F search, ⌘L call.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === "z" && !e.shiftKey && !hasTextToUndo(document.activeElement)) {
        e.preventDefault();
        doUndo();
      } else if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
      } else if (mod && e.key.toLowerCase() === "l") {
        e.preventDefault();
        callRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [doUndo]);

  async function logQso(entry: EntryArgs): Promise<boolean> {
    setError(null);
    try {
      const id = await api.logQso(entry);
      setStatus(`Logged ${entry.call}`);
      pushUndo({ label: `log ${entry.call}`, run: () => api.deleteQso(id) });
      changed();
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  }

  async function deleteQso(id: string) {
    setError(null);
    try {
      await api.deleteQso(id);
      const at = rows ? rows.findIndex((r) => r[0] === id) : -1;
      const call = at >= 0 && rows ? (rows[at][2] ?? "QSO") : "QSO";
      // Keep going from the keyboard: select the row that takes its place.
      if (selected === id && rows) {
        const next = rows[at + 1] ?? rows[at - 1];
        setSelected(next ? next[0] : null);
      }
      setStatus(`Deleted ${call}`);
      pushUndo({ label: `delete ${call}`, run: () => api.restoreQso(id) });
      changed();
    } catch (e) {
      setError(String(e));
    }
  }

  async function lookUp(ids: string[]) {
    setError(null);
    try {
      if (ids.length > 1) {
        const yes = await ask(
          `Look up ${ids.length.toLocaleString("en-US")} contacts on QRZ? Only blanks are filled, with what QRZ says today. It works through about one station a second.`,
          { title: "Look up contacts", okLabel: "Look up" },
        );
        if (!yes) return;
      }
      await api.queueLookups(ids);
      setStatus(ids.length > 1 ? `Looking up ${ids.length.toLocaleString("en-US")} contacts` : "Looking up");
    } catch (e) {
      setError(String(e));
    }
  }

  async function restoreQso(id: string) {
    await api.restoreQso(id);
    pushUndo({ label: "restore", run: () => api.deleteQso(id) });
    changed();
  }

  async function edit(id: string, key: string, value: string | null, old: string | null) {
    await api.editField(id, key, value);
    pushUndo({ label: `edit ${key}`, run: () => api.editField(id, key, old) });
    setStatus(`Saved ${key}`);
    changed();
  }

  return (
    <div className="flex h-full flex-col gap-2">
      <EntryBar
        stationCall={stationCall}
        onStationCall={changeStation}
        onCallChange={setTypedCall}
        onLog={logQso}
        callRef={callRef}
      />
      <EarlierPanel call={typedCall} earlier={earlier} />
      {error && <Notice kind="error">{error}</Notice>}
      <FilterBar
        value={filter}
        onChange={setFilter}
        bands={bands}
        modes={modes}
        count={rows?.length ?? null}
        searchRef={searchRef}
        onLookUp={() => rows && lookUp(rows.map((r) => r[0]))}
      />
      <div className="flex min-h-0 flex-1 gap-2">
        {rows ? (
          <LogTable rows={rows} selected={selected} onSelect={setSelected} onDelete={deleteQso} />
        ) : (
          <p className="text-sm text-slate-500">Loading the log…</p>
        )}
        {selected && (
          <Editor
            id={selected}
            version={version + outside}
            onLookUp={() => lookUp([selected])}
            onEdit={edit}
            onDelete={deleteQso}
            onRestore={restoreQso}
            onClose={() => setSelected(null)}
          />
        )}
      </div>
      <div className="flex items-center gap-3 text-xs text-slate-500">
        <span>{status}</span>
        {undoLabel && (
          <button type="button" className="text-blue-700 underline" onClick={doUndo}>
            Undo {undoLabel} ({MOD}Z)
          </button>
        )}
        <span className="ml-auto">
          {MOD}L call · {MOD}F search · ↑↓ and Delete in the table
        </span>
      </div>
    </div>
  );
}
