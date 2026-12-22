import { useEffect, useState } from "react";
import { api, type ReviewView } from "../api";
import { Button, Notice } from "../ui";

const SHOWN_FIRST = ["CALL", "QSO_DATE", "TIME_ON", "BAND", "FREQ", "MODE", "SUBMODE"];

function orderedKeys(a: Record<string, string>, b: Record<string, string>): string[] {
  const all = new Set([...Object.keys(a), ...Object.keys(b)]);
  const first = SHOWN_FIRST.filter((k) => all.has(k));
  const rest = [...all].filter((k) => !SHOWN_FIRST.includes(k)).sort();
  return [...first, ...rest];
}

export default function ReviewScreen({ onChanged }: { onChanged: () => void }) {
  const [items, setItems] = useState<ReviewView[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function reload() {
    try {
      setItems(await api.listReviews());
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    reload();
  }, []);

  async function resolve(id: number, merge: boolean) {
    setError(null);
    try {
      await api.resolveReview(id, merge);
      await reload();
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  }

  if (!items) return <p className="text-sm text-slate-500">Loading…</p>;

  return (
    <div className="flex flex-col gap-4">
      {error && <Notice kind="error">{error}</Notice>}
      {items.length === 0 && <Notice kind="info">Nothing to review.</Notice>}
      {items.map((r) => {
        const a = r.imported?.fields ?? {};
        const b = r.other?.fields ?? {};
        return (
          <section key={r.id} className="rounded border border-slate-200 bg-white p-3">
            <p className="mb-2 text-sm">
              <span className="font-semibold">{r.reason}</span>
              {r.seconds_apart != null &&
                ` · ${Math.round(r.seconds_apart / 60)} min apart`}
            </p>
            <table className="mb-3 w-full text-sm">
              <thead>
                <tr className="text-left text-slate-500">
                  <th className="w-40 font-normal">Field</th>
                  <th className="font-normal">Imported</th>
                  <th className="font-normal">Close QSO</th>
                </tr>
              </thead>
              <tbody>
                {orderedKeys(a, b).map((k) => (
                  <tr key={k} className={a[k] !== b[k] ? "bg-amber-50" : ""}>
                    <td className="text-slate-600">{k}</td>
                    <td className="font-mono">{a[k] ?? ""}</td>
                    <td className="font-mono">{b[k] ?? ""}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div className="flex gap-2">
              <Button onClick={() => resolve(r.id, true)}>Same contact: merge</Button>
              <Button onClick={() => resolve(r.id, false)}>Two contacts: keep both</Button>
            </div>
          </section>
        );
      })}
    </div>
  );
}
