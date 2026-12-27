export const APP_NAME = "WW8L Logbook Magic";

/** The window title, including the core library version once it is known. */
export function windowTitle(coreVersion?: string): string {
  return coreVersion ? `${APP_NAME} ${coreVersion}` : APP_NAME;
}

/** What a development build calls itself: "DEV" and the log file it has open. */
export function devLabel(logPath?: string): string {
  const file = logPath?.split(/[\\/]/).pop();
  return file ? `DEV · ${file}` : "DEV";
}

/** How shortcuts are written: "⌘" on the Mac, "Ctrl+" elsewhere. */
export function shortcutKey(platform: string): string {
  return /Mac|iPhone|iPad/i.test(platform) ? "⌘" : "Ctrl+";
}

export const MOD = shortcutKey(typeof navigator === "undefined" ? "" : navigator.platform);
