import type { Earlier } from "../api";
import { R, modeLabel, utcDate } from "./format";

/** Earlier contacts with the station whose call is being typed. */
export default function EarlierPanel({ call, earlier }: { call: string; earlier: Earlier | null }) {
  if (!call || call.length < 3 || !earlier) return null;
  if (earlier.total === 0) {
    return (
      <div className="rounded border border-green-200 bg-green-50 px-3 py-1.5 text-sm text-green-900">
        <span className="font-mono font-semibold">{call}</span>: not worked before
      </div>
    );
  }
  const latest = earlier.recent[0];
  return (
    <div className="rounded border border-amber-200 bg-amber-50 px-3 py-1.5 text-sm">
      <div className="mb-1">
        <span className="font-mono font-semibold">{call}</span>: worked{" "}
        {earlier.total === 1 ? "once" : `${earlier.total.toLocaleString("en-US")} times`}
        {latest[R.name] && <> · {latest[R.name]}</>}
        {latest[R.grid] && <> · {latest[R.grid]}</>}
        {latest[R.state] && <> · {latest[R.state]}</>}
        {latest[R.country] && <> · {latest[R.country]}</>}
      </div>
      <div className="flex flex-wrap gap-x-4 gap-y-0.5 font-mono text-xs text-slate-700">
        {earlier.recent.map((r) => (
          <span key={r[R.id]}>
            {utcDate(r[R.start])} {r[R.band]} {modeLabel(r[R.mode], r[R.submode])}
            {r[R.call] !== call && ` (${r[R.call]})`}
          </span>
        ))}
        {earlier.total > earlier.recent.length && <span>…</span>}
      </div>
    </div>
  );
}
