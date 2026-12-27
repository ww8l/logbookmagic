import { useEffect, useRef, useState, type RefObject } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, type EntryArgs, type TypedLookup } from "../api";
import { defaultRst, lookupLine, noRadioLine, parseUtc, utcDate, utcTime } from "./format";

const BANDS = ["160m", "80m", "60m", "40m", "30m", "20m", "17m", "15m", "12m", "10m", "6m", "2m", "70cm"];
const MODES = ["CW", "SSB", "FM", "AM", "FT8", "FT4", "RTTY", "PSK31"];

interface Sticky {
  band: string;
  freq: string;
  mode: string;
}

// Set once a contact is logged with no frequency, so the question comes only
// once each time the app is open. Kept here to outlast a change of tab.
let noFreqAccepted = false;

const nowSecs = () => Math.floor(Date.now() / 1000);

/**
 * The entry line. Type a call, Tab through the fields, Enter to log.
 * Band, frequency and mode stay for the next contact. The start time is
 * taken when the call is first typed and the end time when Enter is pressed,
 * unless a date or time is typed in.
 */
export default function EntryBar({
  stationCall,
  onStationCall,
  onCallChange,
  onLog,
  callRef,
}: {
  stationCall: string;
  onStationCall: (c: string) => void;
  onCallChange: (call: string) => void;
  onLog: (e: EntryArgs) => Promise<boolean>;
  callRef: RefObject<HTMLInputElement | null>;
}) {
  const [sticky, setSticky] = useState<Sticky>(() => {
    try {
      return JSON.parse(localStorage.getItem("entry.sticky") ?? "") as Sticky;
    } catch {
      return { band: "20m", freq: "", mode: "CW" };
    }
  });
  const [call, setCall] = useState("");
  const [sent, setSent] = useState(defaultRst(sticky.mode));
  const [rcvd, setRcvd] = useState(defaultRst(sticky.mode));
  const [name, setName] = useState("");
  const [grid, setGrid] = useState("");
  const [comment, setComment] = useState("");
  const [date, setDate] = useState("");
  const [time, setTime] = useState("");
  const [manualTime, setManualTime] = useState(false);
  const [started, setStarted] = useState<number | null>(null);
  const [now, setNow] = useState(nowSecs());
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState<{ call: string; result: TypedLookup } | null>(null);
  const editingStation = useRef(false);
  const freqRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    localStorage.setItem("entry.sticky", JSON.stringify(sticky));
  }, [sticky]);

  useEffect(() => {
    const t = setInterval(() => setNow(nowSecs()), 1000);
    return () => clearInterval(t);
  }, []);

  // Look the call up once typing pauses. The answer is only shown here; the
  // contact's blanks are filled after it is logged, so logging never waits.
  const wholeGrid = grid.trim().length >= 4 ? grid.trim() : "";
  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      api.lookupTyped(call, wholeGrid).then(
        (result) => live && setFound(result && { call, result }),
        () => live && setFound(null),
      );
    }, 500);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [call, wholeGrid]);
  // Never show one station's details beside another's call.
  const looked = found?.call === call ? found.result : null;

  function clear() {
    setCall("");
    setSent(defaultRst(sticky.mode));
    setRcvd(defaultRst(sticky.mode));
    setName("");
    setGrid("");
    setComment("");
    setDate("");
    setTime("");
    setManualTime(false);
    setStarted(null);
    setError(null);
    onCallChange("");
    callRef.current?.focus();
  }

  function changeCall(v: string) {
    const up = v.toUpperCase().replace(/\s/g, "");
    if (up && !call) setStarted(nowSecs());
    if (!up) setStarted(null);
    setCall(up);
    onCallChange(up);
  }

  function changeMode(m: string) {
    // Reports that are still the old default follow the new mode.
    const oldDefault = defaultRst(sticky.mode);
    if (sent === oldDefault) setSent(defaultRst(m));
    if (rcvd === oldDefault) setRcvd(defaultRst(m));
    setSticky({ ...sticky, mode: m });
  }

  async function submit() {
    if (busy) return;
    setError(null);
    if (!call) {
      setError("Type a call");
      callRef.current?.focus();
      return;
    }
    const end = nowSecs();
    let start = started ?? end;
    let endUtc: number | null = end;
    if (manualTime) {
      const typed = parseUtc(date || utcDate(end), time || utcTime(end));
      if (typed == null) {
        setError("The date or time can't be read. Use YYYY-MM-DD and HHMM.");
        return;
      }
      start = typed;
      endUtc = null;
    }
    const blank = (s: string) => (s.trim() === "" ? null : s.trim());
    setBusy(true);
    // With no band either, logging is refused anyway.
    const noFreq = sticky.band !== "" && !sticky.freq.trim();
    if (noFreq && !noFreqAccepted) {
      const yes = await ask(`Log ${call} on ${sticky.band} ${sticky.mode} with no frequency?`, {
        title: "No frequency",
        kind: "warning",
        okLabel: "Log it",
        cancelLabel: "Go back",
      }).catch((e) => {
        setError(String(e));
        return false;
      });
      if (!yes) {
        setBusy(false);
        freqRef.current?.focus();
        return;
      }
    }
    const ok = await onLog({
      station_call: stationCall,
      call,
      start_utc: start,
      end_utc: endUtc,
      band: blank(sticky.band),
      freq_mhz: blank(sticky.freq),
      mode: sticky.mode,
      rst_sent: blank(sent),
      rst_rcvd: blank(rcvd),
      name: blank(name),
      grid: blank(grid),
      comment: blank(comment),
    });
    setBusy(false);
    if (ok) {
      if (noFreq) noFreqAccepted = true;
      clear();
    }
  }

  function onKeyDown(e: React.KeyboardEvent) {
    if (editingStation.current) return;
    if (e.key === "Enter") {
      e.preventDefault();
      submit();
    } else if (e.key === "Escape") {
      e.preventDefault();
      clear();
    }
  }

  const box = "rounded border border-slate-300 px-2 py-1 font-mono text-sm";
  const field = (label: string, el: React.ReactNode, w: string) => (
    <label className={`flex flex-col text-xs text-slate-500 ${w}`}>
      {label}
      {el}
    </label>
  );
  const select = (e: React.FocusEvent<HTMLInputElement>) => e.target.select();
  const shownDate = manualTime ? date : utcDate(started ?? now);
  const shownTime = manualTime ? time : utcTime(started ?? now);

  return (
    <div onKeyDown={onKeyDown} className="flex flex-col gap-1 rounded border border-slate-200 bg-panel p-2">
      <div className="flex flex-wrap items-end gap-2">
        {field(
          "Call",
          <input
            ref={callRef}
            className={`${box} text-base font-semibold uppercase`}
            value={call}
            onChange={(e) => changeCall(e.target.value)}
            autoFocus
            spellCheck={false}
            autoComplete="off"
          />,
          "w-36",
        )}
        {field("Sent", <input className={box} value={sent} onFocus={select} onChange={(e) => setSent(e.target.value)} />, "w-16")}
        {field("Rcvd", <input className={box} value={rcvd} onFocus={select} onChange={(e) => setRcvd(e.target.value)} />, "w-16")}
        {field("Name", <input className={box} value={name} placeholder={looked?.values.name} onChange={(e) => setName(e.target.value)} />, "w-36")}
        {field("Grid", <input className={box} value={grid} placeholder={looked?.values.grid} onChange={(e) => setGrid(e.target.value.toUpperCase())} />, "w-20")}
        {field("Comment", <input className={box} value={comment} onChange={(e) => setComment(e.target.value)} />, "min-w-40 flex-1")}
        {field(
          "Band",
          <select className={box} value={sticky.band} onChange={(e) => setSticky({ ...sticky, band: e.target.value })}>
            <option value="">(from MHz)</option>
            {BANDS.map((b) => (
              <option key={b} value={b} className="normal-case">
                {b}
              </option>
            ))}
          </select>,
          "w-28",
        )}
        {field(
          "MHz",
          <input ref={freqRef} className={box} value={sticky.freq} placeholder="none" onFocus={select} onChange={(e) => setSticky({ ...sticky, freq: e.target.value })} />,
          "w-24",
        )}
        {field(
          "Mode",
          <select className={box} value={sticky.mode} onChange={(e) => changeMode(e.target.value)}>
            {MODES.map((m) => (
              <option key={m}>{m}</option>
            ))}
          </select>,
          "w-24",
        )}
        {field(
          `Date${manualTime ? "" : " (now)"}`,
          <input
            className={`${box} ${manualTime ? "" : "text-slate-400"}`}
            value={shownDate}
            onFocus={select}
            onChange={(e) => {
              setManualTime(true);
              setDate(e.target.value);
              if (!manualTime) setTime(shownTime);
            }}
          />,
          "w-28",
        )}
        {field(
          `UTC${manualTime ? "" : " (now)"}`,
          <input
            className={`${box} ${manualTime ? "" : "text-slate-400"}`}
            value={shownTime}
            onFocus={select}
            onChange={(e) => {
              setManualTime(true);
              setTime(e.target.value);
              if (!manualTime) setDate(shownDate);
            }}
          />,
          "w-24",
        )}
      </div>
      <div
        role="status"
        className="rounded border border-amber-300 bg-amber-50 px-2 py-0.5 text-sm font-medium text-slate-800"
      >
        ⚠ {noRadioLine(sticky.band, sticky.freq, sticky.mode)}
      </div>
      <div className="flex items-center gap-3 text-xs text-slate-500">
        <span className="shrink-0">Enter logs · Esc clears · Tab moves on</span>
        {looked && (
          <span className="truncate text-sm text-slate-800" aria-live="polite">
            {lookupLine(looked)}
          </span>
        )}
        <label className="ml-auto flex items-center gap-1">
          Station
          <input
            className="w-20 rounded border border-slate-300 px-1 font-mono uppercase"
            value={stationCall}
            onFocus={() => (editingStation.current = true)}
            onBlur={() => (editingStation.current = false)}
            onChange={(e) => onStationCall(e.target.value.toUpperCase())}
          />
        </label>
        {error && <span className="font-medium text-red-700">{error}</span>}
      </div>
    </div>
  );
}
