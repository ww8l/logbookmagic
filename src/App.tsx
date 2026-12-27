import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type LogSummary, type WatchNews } from "./api";
import { APP_NAME, devLabel } from "./appInfo";
import LogScreen from "./log/LogScreen";
import ExportScreen from "./screens/ExportScreen";
import FoldersScreen from "./screens/FoldersScreen";
import ImportScreen from "./screens/ImportScreen";
import ReviewScreen from "./screens/ReviewScreen";
import ServicesScreen from "./screens/ServicesScreen";
import { chooseTheme, parseTheme, savedTheme, THEMES } from "./theme";

type Tab = "log" | "import" | "folders" | "review" | "export" | "services";

function newsText(n: WatchNews): string | null {
  if (n.errors.length) return `Watched folder: ${n.errors[0]}`;
  if (!n.added) return null;
  const q = n.added === 1 ? "1 new QSO" : `${n.added.toLocaleString()} new QSOs`;
  const r = n.reviews ? `, ${n.reviews} to review` : "";
  return `${q} from ${n.files.join(", ")}${r}`;
}

export default function App() {
  const [tab, setTab] = useState<Tab>("log");
  const [summary, setSummary] = useState<LogSummary | null>(null);
  const [theme, setTheme] = useState(savedTheme);
  const [version, setVersion] = useState<string | null>(null);
  // Goes up whenever a watched folder brings something in.
  const [outside, setOutside] = useState(0);
  const [news, setNews] = useState<{ text: string; error: boolean } | null>(null);

  const refresh = useCallback(() => {
    api.logSummary().then(setSummary).catch(() => setSummary(null));
  }, []);

  useEffect(() => {
    refresh();
    api.coreVersion().then(setVersion).catch(() => setVersion(null));
  }, [refresh]);

  useEffect(() => {
    let clear: ReturnType<typeof setTimeout> | undefined;
    const stop = listen<WatchNews>("watch-news", (e) => {
      setOutside((n) => n + 1);
      refresh();
      const text = newsText(e.payload);
      setNews(text ? { text, error: e.payload.errors.length > 0 } : null);
      clearTimeout(clear);
      if (text && !e.payload.errors.length) clear = setTimeout(() => setNews(null), 15000);
    });
    return () => {
      clearTimeout(clear);
      stop.then((f) => f());
    };
  }, [refresh]);

  // Looked-up details were filled in.
  useEffect(() => {
    const stop = listen("log-changed", () => setOutside((n) => n + 1));
    return () => {
      stop.then((f) => f());
    };
  }, []);

  const tabs: [Tab, string][] = [
    ["log", "Log"],
    ["import", "Import"],
    ["folders", "Folders"],
    ["review", `Review${summary?.open_reviews ? ` (${summary.open_reviews})` : ""}`],
    ["export", "Export & check"],
    ["services", "Services"],
  ];

  return (
    <div className="flex h-full flex-col bg-slate-50 text-slate-800">
      <header
        className={`flex items-center gap-6 border-b px-4 ${
          import.meta.env.DEV ? "border-amber-400 bg-amber-100" : "border-slate-200 bg-panel"
        }`}
      >
        <h1 className="py-2 font-semibold">{APP_NAME}</h1>
        {import.meta.env.DEV && (
          <span
            className="shrink-0 rounded bg-amber-500 px-2 py-0.5 text-xs font-semibold text-black"
            title={summary?.path}
          >
            {devLabel(summary?.path)}
          </span>
        )}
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
        {news && (
          <span
            className={`ml-auto truncate text-xs ${news.error ? "text-red-700" : "text-green-800"}`}
            title={news.text}
          >
            {news.text}
          </span>
        )}
        <select
          className={`${news ? "" : "ml-auto"} shrink-0 rounded border border-slate-300 bg-panel px-1 py-0.5 text-xs text-slate-600`}
          value={theme}
          onChange={(e) => {
            const t = parseTheme(e.target.value);
            chooseTheme(t);
            setTheme(t);
          }}
          aria-label="Theme"
          title="Light or dark screens. System follows this computer's setting."
        >
          {THEMES.map(([t, label]) => (
            <option key={t} value={t}>
              {label}
            </option>
          ))}
        </select>
        <span className="shrink-0 text-xs text-slate-400">
          {version && `v${version}`}
        </span>
      </header>
      <main className={`min-h-0 flex-1 p-3 ${tab === "log" ? "overflow-hidden" : "overflow-auto"}`}>
        {tab === "log" && <LogScreen onChanged={refresh} outside={outside} />}
        {tab === "import" && <ImportScreen onImported={refresh} />}
        {tab === "folders" && <FoldersScreen outside={outside} />}
        {tab === "review" && <ReviewScreen onChanged={refresh} />}
        {tab === "export" && <ExportScreen />}
        {tab === "services" && <ServicesScreen />}
      </main>
    </div>
  );
}
