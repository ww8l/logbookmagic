import type { RefObject } from "react";

export interface FilterState {
  text: string;
  band: string;
  mode: string;
  from: string;
  to: string;
}

export const EMPTY_FILTER: FilterState = { text: "", band: "", mode: "", from: "", to: "" };

export default function FilterBar({
  value,
  onChange,
  bands,
  modes,
  count,
  searchRef,
  onLookUp,
}: {
  value: FilterState;
  onChange: (f: FilterState) => void;
  bands: string[];
  modes: string[];
  count: number | null;
  searchRef: RefObject<HTMLInputElement | null>;
  /** Looks up every contact shown. */
  onLookUp: () => void;
}) {
  const set = (k: keyof FilterState) => (v: string) => onChange({ ...value, [k]: v });
  const active = Object.values(value).some((v) => v !== "");
  const input = "rounded border border-slate-300 bg-white px-2 py-1 text-sm";
  return (
    <div className="flex flex-wrap items-center gap-2">
      <input
        ref={searchRef}
        className={`${input} w-56`}
        placeholder="Search call, name, comment, park"
        value={value.text}
        onChange={(e) => set("text")(e.target.value)}
        aria-label="Search"
      />
      <select
        className={input}
        value={value.band}
        onChange={(e) => set("band")(e.target.value)}
        aria-label="Band"
      >
        <option value="">All bands</option>
        {bands.map((b) => (
          <option key={b}>{b}</option>
        ))}
      </select>
      <select
        className={input}
        value={value.mode}
        onChange={(e) => set("mode")(e.target.value)}
        aria-label="Mode"
      >
        <option value="">All modes</option>
        {modes.map((m) => (
          <option key={m}>{m}</option>
        ))}
      </select>
      <label className="text-sm text-slate-600">
        From{" "}
        <input
          type="date"
          className={input}
          value={value.from}
          onChange={(e) => set("from")(e.target.value)}
        />
      </label>
      <label className="text-sm text-slate-600">
        to{" "}
        <input
          type="date"
          className={input}
          value={value.to}
          onChange={(e) => set("to")(e.target.value)}
        />
      </label>
      {active && (
        <button
          type="button"
          className="text-sm text-blue-700 underline"
          onClick={() => onChange(EMPTY_FILTER)}
        >
          Clear
        </button>
      )}
      {active && !!count && (
        <button type="button" className="text-sm text-blue-700 underline" onClick={onLookUp}>
          Look up shown
        </button>
      )}
      <span className="ml-auto text-sm text-slate-500 tabular-nums">
        {count == null ? "…" : `${count.toLocaleString("en-US")} QSOs`}
        {active && " shown"}
      </span>
    </div>
  );
}
