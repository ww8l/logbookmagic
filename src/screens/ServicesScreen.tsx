import { useCallback, useEffect, useState, type FormEvent } from "react";
import { api, type LookupStatus } from "../api";
import { Button, Notice, Row } from "../ui";

export default function ServicesScreen() {
  const [status, setStatus] = useState<LookupStatus | null>(null);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    api.lookupStatus().then(setStatus, (e) => setError(String(e)));
  }, []);

  useEffect(() => {
    load();
    const t = setInterval(load, 2000);
    return () => clearInterval(t);
  }, [load]);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    }
    setPassword("");
    setBusy(false);
    load();
  }

  const signIn = (e: FormEvent) => {
    e.preventDefault();
    if (!busy) run(() => api.lookupSignIn(username, password));
  };

  const input = "rounded border border-slate-300 px-2 py-1 text-sm";
  const waiting = status && (
    <Row label="Contacts waiting" value={status.waiting.toLocaleString("en-US")} />
  );

  return (
    <div className="mx-auto max-w-4xl space-y-4">
      <section className="rounded border border-slate-200 bg-panel p-3">
        <h2 className="font-semibold">QRZ lookups</h2>
        <p className="mt-1 text-sm text-slate-600">
          Fills in name, grid, state, county, country and zones where they are blank. Contacts you
          type, and imported ones from the last 7 days, are looked up on their own. For older ones,
          select a contact and choose Look up on QRZ, or filter the log and choose Look up shown.
        </p>
        <p className="mt-1 text-sm text-slate-600">
          QRZ gives a home address, so grid, state, county and zones stay blank for portable and
          mobile stations, stations in a park or on a summit, and contacts whose logged grid or
          state differs from it.
        </p>
        {error && (
          <div className="mt-3">
            <Notice kind="error">{error}</Notice>
          </div>
        )}
        {status?.error && status.error !== error && (
          <div className="mt-3">
            <Notice kind="error">{status.error}</Notice>
          </div>
        )}
        {status?.message && (
          <div className="mt-3">
            <Notice kind="info">QRZ says: {status.message}</Notice>
          </div>
        )}
        {status?.signed_in_as ? (
          <>
            <table className="my-3 text-sm">
              <tbody>
                <Row label="Signed in as" value={status.signed_in_as} />
                {status.subscribed_until && (
                  <Row label="Subscription until" value={status.subscribed_until} />
                )}
                {status.lookups_today && (
                  <Row label="Lookups in the last 24 hours" value={status.lookups_today} />
                )}
                {waiting}
              </tbody>
            </table>
            <Button onClick={() => run(api.lookupSignOut)} disabled={busy}>
              Sign out
            </Button>
          </>
        ) : null}
        {status && (!status.signed_in_as || status.error) && (
          <form onSubmit={signIn} className="mt-3 flex flex-wrap items-end gap-3">
            <label className="flex flex-col text-xs text-slate-500">
              QRZ username
              <input
                className={input}
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                autoComplete="off"
                spellCheck={false}
              />
            </label>
            <label className="flex flex-col text-xs text-slate-500">
              Password
              <input
                className={input}
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="off"
              />
            </label>
            <button
              type="submit"
              disabled={busy || !username.trim() || !password}
              className="rounded bg-button px-3 py-1.5 text-sm font-medium text-white hover:bg-button-hover disabled:cursor-not-allowed disabled:bg-slate-300"
            >
              {busy ? "Signing in…" : "Sign in"}
            </button>
            {!status.signed_in_as && status.waiting > 0 && (
              <span className="text-sm text-slate-500">
                {status.waiting === 1
                  ? "1 contact is"
                  : `${status.waiting.toLocaleString("en-US")} contacts are`}{" "}
                waiting to be looked up
              </span>
            )}
          </form>
        )}
        <p className="mt-3 text-xs text-slate-500">
          The password is kept in this computer’s secure storage, never in the log or a backup.
        </p>
      </section>
    </div>
  );
}
