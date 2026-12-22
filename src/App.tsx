import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { APP_NAME } from "./appInfo";

export default function App() {
  const [coreVersion, setCoreVersion] = useState<string | null>(null);

  useEffect(() => {
    invoke<string>("core_version")
      .then(setCoreVersion)
      .catch(() => setCoreVersion(null));
  }, []);

  return (
    <main className="flex h-full flex-col items-center justify-center gap-2 bg-slate-50 text-slate-800">
      <h1 className="text-2xl font-semibold">{APP_NAME}</h1>
      <p className="text-sm text-slate-500">
        {coreVersion ? `Core library ${coreVersion}` : "Starting…"}
      </p>
    </main>
  );
}
