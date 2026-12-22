export const APP_NAME = "WW8L Logbook Magic";

/** The window title, including the core library version once it is known. */
export function windowTitle(coreVersion?: string): string {
  return coreVersion ? `${APP_NAME} ${coreVersion}` : APP_NAME;
}
