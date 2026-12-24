import { describe, expect, it } from "vitest";
import { APP_NAME, shortcutKey, windowTitle } from "./appInfo";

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
