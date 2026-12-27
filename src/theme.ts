import { getCurrentWindow } from "@tauri-apps/api/window";

export type Theme = "light" | "dark" | "system";

export const THEMES: [Theme, string][] = [
  ["light", "Light"],
  ["dark", "Dark"],
  ["system", "System"],
];

// Kept on this computer, not in the log: each screen can want its own.
const KEY = "theme";

/** A saved choice, or System when there is none or it isn't one we know. */
export function parseTheme(saved: string | null): Theme {
  return THEMES.find(([t]) => t === saved)?.[0] ?? "system";
}

/** Whether to draw dark, given the choice and what the system asks for. */
export function isDark(theme: Theme, systemDark: boolean): boolean {
  return theme === "system" ? systemDark : theme === "dark";
}

export const savedTheme = (): Theme => parseTheme(localStorage.getItem(KEY));

const system = () => window.matchMedia("(prefers-color-scheme: dark)");

function draw() {
  document.documentElement.dataset.theme = isDark(savedTheme(), system().matches)
    ? "dark"
    : "light";
}

function apply() {
  draw();
  // The title bar and the system's own menus and dialogs.
  const theme = savedTheme();
  getCurrentWindow()
    .setTheme(theme === "system" ? null : theme)
    .catch((e) => console.error("Can't set the window theme:", e));
}

export function chooseTheme(theme: Theme) {
  localStorage.setItem(KEY, theme);
  apply();
}

/** Call once, before the first draw. Follows the system as it changes. */
export function startTheme() {
  system().addEventListener("change", draw);
  draw();
  try {
    apply();
  } catch (e) {
    console.error("Can't set the window theme:", e);
  }
}
