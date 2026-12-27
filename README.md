# WW8L Logbook Magic

A ham radio logger for the Mac and Windows. It keeps every imported record
exactly as it was received, never changes a source file, and works offline.

Step 1A, the log itself, is done, and step 1B has begun. You can type contacts in, import and export
ADIF, watch folders (such as WSJT-X's log), sort out duplicates, and fill
blanks from QRZ. Uploads, sync and radio control come in later steps. [`DESIGN.md`](DESIGN.md)
is the full specification, and section 14 lists the steps.

## What it does now

- **Log by hand.** Type a call, Tab through the fields, Enter logs, Esc clears.
  Earlier contacts with that station show as you type. ⌘Z undoes.
- **Import ADIF.** The import screen shows how many records are new, duplicates
  or need review before anything is saved. Uploads start held unless you tick
  *Upload to external services*.
- **Watch folders.** ADIF files in a watched folder are imported as they appear
  and grow. Only complete records are read, and files are only ever read.
- **Review list.** Close contacts that might be the same one wait for you to
  decide: *Same contact* or *Two contacts*.
- **QRZ lookups.** Sign in on the Services tab, and QRZ's details show as you
  type a call. New contacts get their
  name, grid, state, county, country and zones where those are blank. A logged
  value is never replaced. Needs a QRZ XML subscription.
- **Export and lossless check.** Export the whole log or a range of dates as
  ADIF, or check that a file comes back from the log with nothing lost.
- **Light or dark.** Pick *Light*, *Dark* or *System* at the top right.

Nothing is uploaded anywhere yet.

## Install

Download the newest version from the
[Releases page](https://github.com/ww8l/logbookmagic/releases/latest).

- **Mac** (Apple Silicon or Intel): open the `.dmg` and drag the app to
  Applications. The app isn't notarized, so macOS blocks it the first time.
  Dismiss the warning, open *System Settings > Privacy & Security*, and click
  *Open Anyway*.
- **Windows:** run the `-setup.exe`. The app isn't signed, so Windows may say
  it "protected your PC": click *More info*, then *Run anyway*.

The log is a single file, `logbook.sqlite`, in the app's data folder:
`~/Library/Application Support/com.ww8l.logbookmagic` on the Mac and
`%APPDATA%\com.ww8l.logbookmagic` on Windows.

## Build and run from source

You need [Node.js](https://nodejs.org) 22 and [Rust](https://rustup.rs). On
Windows you also need the Microsoft C++ Build Tools; see the
[Tauri prerequisites](https://tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev
```

To try things on another log file, leaving yours alone:

```bash
LOGBOOKMAGIC_DB=/path/to/other.sqlite npm run tauri dev
```

A development build has an amber header that says DEV and names the open log file.

To build the app and its installer:

```bash
npm run tauri build
```

## Tests

```bash
npm run typecheck && npm test
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

The ADIF files in `fixtures/` are made up. To check one of your own files
comes back from the log unchanged:

```bash
cargo run --release -p logbook-core --bin lossless-check -- file.adi
```

## How it's built

- `crates/logbook-core`: every log, ADIF, matching and merge rule, in Rust,
  with no app or screen code.
- `src-tauri`: the desktop app ([Tauri](https://tauri.app)), which only
  passes calls through to the core.
- `src`: the screens, in React and TypeScript.

## License

GPL-3.0-or-later. See [`LICENSE`](LICENSE).
