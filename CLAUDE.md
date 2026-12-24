# WW8L Logbook Magic

A ham radio logger. `DESIGN.md` is the specification; read it before changing behaviour.
If the design is unclear or wrong, ask. If it changes, update `DESIGN.md` in the same commit.

## Rules that never bend (DESIGN.md section 2)

1. **Never lose data.** Every imported record is kept exactly as received, and unknown ADIF fields survive a round trip.
2. **Never change a source file.** Imported and watched files are opened read-only.
3. **Only fill blanks.** Lookups and merges never replace a logged or hand-typed value.
4. **Never upload by surprise.** A QSO goes out only if its source allows uploads.
5. **Works offline.** Logging never waits for a network.
6. **Merging is order-independent.** The same changes in any order, applied any number of times, give the same log.
7. **Transmit always stops.** Esc and a time limit release transmit in every mode.
8. **Secrets stay out** of the repo, the log, exports and backups.

## Project rules

- All log, ADIF, matching, merge and scoring rules live in `crates/logbook-core`. It must not depend on Tauri or UI code. `src-tauri` only passes calls through.
- The repo is public. Never commit real logs, keys or passwords. Files in `fixtures/` must be made up.
- Frequencies are integer Hz, converted from ADIF MHz with decimal arithmetic, never floating point. Times are UTC.
- Don't build ahead of the current step in `DESIGN.md` section 14.

## Commands

```bash
npm install                                  # once, after cloning
npm run tauri dev                            # run the app
LOGBOOKMAGIC_DB=/path/to/other.sqlite npm run tauri dev   # run on another log file
npm run typecheck && npm test                # screens: types and tests
cargo test --workspace                       # Rust tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
python3 scripts/make_adif_fixtures.py          # rewrite fixtures/adif (made-up data)
cargo run --release -p logbook-core --example adif_timing   # time reading 100,000 QSOs
cargo run --release -p logbook-core --example import_timing  # time importing 100,000 QSOs
cargo run --release -p logbook-core --example watch_timing   # time a growing WSJT-X log on a 78,000-QSO log
cargo run --release -p logbook-core --bin lossless-check -- file.adi
```

CI (`.github/workflows/ci.yml`) runs all of these on macOS, Windows and Linux.
