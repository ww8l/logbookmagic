import { useEffect, useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { R, type RowTuple, mhz, modeLabel, utcDate, utcTime } from "./format";

const ROW_HEIGHT = 26;

const COLUMNS: { label: string; width: string; cell: (r: RowTuple) => string; mono?: boolean }[] = [
  { label: "Date", width: "6.5rem", cell: (r) => utcDate(r[R.start]), mono: true },
  { label: "UTC", width: "5rem", cell: (r) => utcTime(r[R.start]), mono: true },
  { label: "Call", width: "8rem", cell: (r) => r[R.call] ?? "", mono: true },
  { label: "Band", width: "4rem", cell: (r) => r[R.band] ?? "" },
  { label: "MHz", width: "6.5rem", cell: (r) => mhz(r[R.freq]), mono: true },
  { label: "Mode", width: "4.5rem", cell: (r) => modeLabel(r[R.mode], r[R.submode]) },
  { label: "Sent", width: "3.5rem", cell: (r) => r[R.sent] ?? "", mono: true },
  { label: "Rcvd", width: "3.5rem", cell: (r) => r[R.rcvd] ?? "", mono: true },
  { label: "Name", width: "9rem", cell: (r) => r[R.name] ?? "" },
  { label: "Grid", width: "4.5rem", cell: (r) => r[R.grid] ?? "", mono: true },
  { label: "State", width: "3.5rem", cell: (r) => r[R.state] ?? "" },
  { label: "Country", width: "9rem", cell: (r) => r[R.country] ?? "" },
  { label: "Park", width: "6rem", cell: (r) => r[R.park] ?? "", mono: true },
  { label: "Comment", width: "minmax(8rem, 1fr)", cell: (r) => r[R.comment] ?? "" },
];

const GRID = COLUMNS.map((c) => c.width).join(" ");
/** Below this the table scrolls sideways instead of squeezing columns. */
const MIN_WIDTH = "78rem";

export default function LogTable({
  rows,
  selected,
  onSelect,
  onDelete,
}: {
  rows: RowTuple[];
  selected: string | null;
  onSelect: (id: string | null) => void;
  onDelete: (id: string) => void;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    // Rows start below the sticky header.
    scrollPaddingStart: ROW_HEIGHT,
    overscan: 20,
  });
  const index = selected ? rows.findIndex((r) => r[R.id] === selected) : -1;

  useEffect(() => {
    if (index >= 0) v.scrollToIndex(index, { align: "auto" });
  }, [index, v]);

  function onKeyDown(e: React.KeyboardEvent) {
    if (rows.length === 0) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = Math.max(
        0,
        Math.min(rows.length - 1, (index < 0 ? -1 : index) + (e.key === "ArrowDown" ? 1 : -1)),
      );
      onSelect(rows[next][R.id]);
    } else if ((e.key === "Delete" || e.key === "Backspace") && selected) {
      e.preventDefault();
      onDelete(selected);
    } else if (e.key === "Escape") {
      onSelect(null);
    }
  }

  return (
    <div
      ref={scroller}
      tabIndex={0}
      onKeyDown={onKeyDown}
      aria-label="Log"
      className="min-h-0 min-w-0 flex-1 overflow-auto rounded border border-slate-200 bg-white text-sm outline-none focus:ring-2 focus:ring-blue-300"
    >
      <div style={{ minWidth: MIN_WIDTH }}>
        <div
          className="sticky top-0 z-10 grid border-b border-slate-200 bg-slate-100 font-medium text-slate-600"
          style={{ gridTemplateColumns: GRID }}
        >
          {COLUMNS.map((c) => (
            <div key={c.label} className="truncate px-2 py-1">
              {c.label}
            </div>
          ))}
        </div>
        <div style={{ height: v.getTotalSize(), position: "relative" }}>
          {v.getVirtualItems().map((item) => {
            const r = rows[item.index];
            const isSel = r[R.id] === selected;
            return (
              <div
                key={r[R.id]}
                onClick={() => onSelect(r[R.id])}
                className={`absolute left-0 grid w-full cursor-default border-b border-slate-50 ${
                  isSel ? "bg-blue-100" : item.index % 2 ? "bg-slate-50/60" : ""
                } hover:bg-blue-50`}
                style={{
                  gridTemplateColumns: GRID,
                  height: ROW_HEIGHT,
                  transform: `translateY(${item.start}px)`,
                }}
              >
                {COLUMNS.map((c) => (
                  <div
                    key={c.label}
                    className={`truncate px-2 leading-[26px] ${c.mono ? "font-mono text-[13px]" : ""}`}
                  >
                    {c.cell(r)}
                  </div>
                ))}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
