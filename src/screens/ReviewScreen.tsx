import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, type ReviewView } from "../api";
import { Button, Notice } from "../ui";

/** Reviews shown at a time, so a long list stays quick. */
const PAGE = 50;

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
  const [shown, setShown] = useState(PAGE);
  const [busy, setBusy] = useState(false);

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

  async function keepAll() {
    if (!items) return;
    const yes = await ask(
      `Keep both QSOs of all ${items.length.toLocaleString("en-US")} pairs as separate contacts? ` +
        "Nothing is deleted, and their uploads follow each import's upload choice.",
      { title: "Keep both for all", kind: "warning", okLabel: "Keep both for all" },
    );
    if (!yes) return;
    setBusy(true);
    setError(null);
    try {
      await api.keepAllReviews();
      await reload();
      onChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  if (!items) return <p className="text-sm text-slate-500">Loading…</p>;

  return (
    <div className="flex flex-col gap-4">
      {error && <Notice kind="error">{error}</Notice>}
      {items.length === 0 && <Notice kind="info">Nothing to review.</Notice>}
      {items.length > 1 && (
        <div className="flex items-center gap-3">
          <span className="text-sm text-slate-600">
            {items.length.toLocaleString("en-US")} pairs to review
          </span>
          <Button onClick={keepAll} disabled={busy}>
            Two contacts: keep both for all
          </Button>
          {busy && <span className="text-sm text-slate-500">Working…</span>}
        </div>
      )}
      {items.slice(0, shown).map((r) => {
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
      {items.length > shown && (
        <div>
          <Button onClick={() => setShown(shown + PAGE)}>
            Show {Math.min(PAGE, items.length - shown)} more
          </Button>
        </div>
      )}
    </div>
  );
}
