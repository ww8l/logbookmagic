import { describe, expect, it } from "vitest";
import { APP_NAME, devLabel, shortcutKey, windowTitle } from "./appInfo";

describe("windowTitle", () => {
  it("shows the app name alone before the core version is known", () => {
    expect(windowTitle()).toBe(APP_NAME);
  });

  it("adds the core version when known", () => {
    expect(windowTitle("0.1.0")).toBe("WW8L Logbook Magic 0.1.0");
  });
});

describe("shortcutKey", () => {
  it("uses ⌘ on the Mac and Ctrl+ on Windows", () => {
    expect(shortcutKey("MacIntel")).toBe("⌘");
    expect(shortcutKey("Win32")).toBe("Ctrl+");
  });
});

describe("devLabel", () => {
  it("names the open log file, from Mac and Windows paths", () => {
    expect(devLabel()).toBe("DEV");
    expect(devLabel("/Users/me/logs/trial.sqlite")).toBe("DEV · trial.sqlite");
    expect(devLabel("C:\\logs\\trial.sqlite")).toBe("DEV · trial.sqlite");
  });
});
