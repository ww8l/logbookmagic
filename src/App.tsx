import { useCallback, useEffect, useState } from "react";
import { api, type LogSummary } from "./api";
import { APP_NAME } from "./appInfo";
import LogScreen from "./log/LogScreen";
import ExportScreen from "./screens/ExportScreen";
import ImportScreen from "./screens/ImportScreen";
import ReviewScreen from "./screens/ReviewScreen";

type Tab = "log" | "import" | "review" | "export";

export default function App() {
  const [tab, setTab] = useState<Tab>("log");
  const [summary, setSummary] = useState<LogSummary | null>(null);
  const [version, setVersion] = useState<string | null>(null);

  const refresh = useCallback(() => {
    api.logSummary().then(setSummary).catch(() => setSummary(null));
  }, []);

  useEffect(() => {
    refresh();
    api.coreVersion().then(setVersion).catch(() => setVersion(null));
  }, [refresh]);

  const tabs: [Tab, string][] = [
    ["log", "Log"],
    ["import", "Import"],
    ["review", `Review${summary?.open_reviews ? ` (${summary.open_reviews})` : ""}`],
    ["export", "Export & check"],
  ];

  return (
    <div className="flex h-full flex-col bg-slate-50 text-slate-800">
      <header className="flex items-center gap-6 border-b border-slate-200 bg-white px-4">
        <h1 className="py-2 font-semibold">{APP_NAME}</h1>
        <nav className="flex gap-1">
          {tabs.map(([id, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={`border-b-2 px-3 py-2 text-sm ${
                tab === id
                  ? "border-blue-700 font-medium text-blue-800"
                  : "border-transparent text-slate-600 hover:text-slate-900"
              }`}
            >
              {label}
            </button>
          ))}
        </nav>
        <span className="ml-auto text-xs text-slate-400">{version && `v${version}`}</span>
      </header>
      <main className={`min-h-0 flex-1 p-3 ${tab === "log" ? "overflow-hidden" : "overflow-auto"}`}>
        {tab === "log" && <LogScreen onChanged={refresh} />}
        {tab === "import" && <ImportScreen onImported={refresh} />}
        {tab === "review" && <ReviewScreen onChanged={refresh} />}
        {tab === "export" && <ExportScreen />}
      </main>
    </div>
  );
}
