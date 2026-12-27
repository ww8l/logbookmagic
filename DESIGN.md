# WW8L Logbook Magic: design

One ham radio logger for everything except team contesting: daily contacts, POTA activations, CW, voice and FT8. It runs on Mac, Windows, Linux, iPad and Android, and every device feeds one master log.

Owner: Tim Annable, WW8L. License: GPL-3.0-or-later. Date: 2026-12-21.

Values marked *(starting value)* are proposals to tune during testing. Everything else is a decision.

## 1. Scope

It replaces RUMlogNG for daily logging and PoLo in the park. PartyHams Logger stays the tool for team contesting.

It must:

- Log with no internet, then merge every device into one master log.
- Import ADIF files by hand and from watched folders.
- Fill missing details from QRZ, without ever overwriting logged data.
- Upload to LoTW, QRZ, Club Log, eQSL, HRDLog.net and HamQTH.
- Run POTA activations in the main log and write the park files.
- Keep cloud backups that survive a corrupted log.
- Show statistics and maps across the whole log.
- Control radios, send CW and voice messages, and drive one or more WSJT-X instances on one or more computers.

It will not decode FT8 itself, and it will not handle multi-operator contests.

## 2. Rules that never bend

1. **Never lose data.** Every imported record is kept exactly as received, and unknown ADIF fields survive a round trip.
2. **Never change a source file.** Imported and watched files are opened read-only.
3. **Only fill blanks.** Lookups and merges never replace a logged or hand-typed value.
4. **Never upload by surprise.** A QSO goes out only if its source allows uploads.
5. **Works offline.** Logging never waits for a network.
6. **Merging is order-independent.** The same changes in any order, applied any number of times, give the same log.
7. **Transmit always stops.** Esc and a time limit release transmit in every mode.
8. **Secrets stay out** of the repo, the log, exports and backups.

## 3. Architecture

| Part | Technology |
| --- | --- |
| App shell | Tauri 2 |
| Screens | React, TypeScript, Tailwind CSS, `@tanstack/virtual` for long lists |
| Core | A Rust library with no Tauri or UI dependency |
| Storage | SQLite through sqlx, one file per device |
| Sync | An S3-type bucket with versioning; no server |

All log, ADIF, matching, merge and scoring rules live in the core library, so every platform runs the same tested code. The Tauri layer only passes calls through.

Screens can be light, dark or follow the system, which is the default. The choice is kept on each computer, not in the log. Colors come from the palette in `src/index.css`, which dark mode swaps, so screens use the same classes in both.

```
logbookmagic/
  crates/logbook-core/    ADIF, model, storage, matching, merge
  src-tauri/              commands, file watching, OS integration
  src/                    React screens
  fixtures/               synthetic ADIF test files only
  docs/
```

One desktop, the **hub**, does all uploads and nightly snapshots. Every other device syncs to it through the bucket. The Mac is the hub.

Development is on the Mac. GitHub's build machines produce the Windows and Linux versions.

## 4. Data model

| Table | Holds |
| --- | --- |
| `qso` | ID, station call, operator, worked call, UTC start and end, frequency in Hz, band, mode, submode, reports, name, grid, state, county, country, zones, park, power, comment, session, deleted flag |
| `qso_extra` | Any ADIF field without its own column: QSO ID, field name, value |
| `qso_origin` | The ADIF record as received, its source file and import time. Written once, never edited |
| `field_source` | Where each value came from: `operator`, `import` or `lookup` |
| `change` | Every edit: QSO, field, new value, device ID, counter, time |
| `qso_alias` | Old ID to surviving ID, for merged duplicates |
| `session` | Device, radio, software, start time |
| `activation`, `qso_activation` | Park, state, UTC date, station call. A QSO can belong to several |
| `upload` | One row per QSO and service: pending, sent, accepted, failed, held |
| `import_batch` | File, time, counts, and the upload choice |
| `call_cache` | Lookup results and fetch date |
| `lookup_queue` | QSOs waiting for a lookup, on this computer only |

- Every QSO has a session from day one, even before radio control exists. Each import (a file, or a batch from a watched folder) gets its own session: the software is the file's `PROGRAMID` and the start time is the import time.
- Times are stored in UTC. Local time is display only.
- Frequency is an integer in Hz. Convert from ADIF MHz with decimal arithmetic, never floating point. Digits finer than 1 Hz are rounded to the nearest Hz, half away from zero.
- Mode and submode follow ADIF. FT4 is `MFSK` with submode `FT4`; FT8 is mode `FT8`.
- Schema changes go through numbered migrations, and the app copies the database before running one.
- The schema version is SQLite's `user_version`. The copy sits beside the log as `<file>.before-v<N>.sqlite`.
- Each device's log has a random device ID, made when the log is created. Its counter is a logical clock: each local change takes the next number, and a change seen from elsewhere moves the counter past its own.
- A `change` row also records its source (`operator`, `import` or `lookup`). Clearing a field is a change with no value. A field the operator cleared counts as logged, so a lookup never fills it again; the operator can still type a value.
- An imported duplicate fills a field only if it is blank or its value came from a lookup.
- `qso_origin` is write-once: the database itself refuses updates and deletes.
- Inside the database, QSOs and devices are referred to by small numbers to keep the change history compact; only their real IDs ever leave it.

## 5. ADIF

Read and write `.adi`. Write a clean-room parser from the public ADIF specification.

Cases the parser must handle, each with a test:

- No header, or a header with no `<EOH>`.
- Tags in any letter case, with or without a data-type letter: `<CALL:4>`, `<freq:6:N>`.
- Lengths counted in bytes by some programs and characters by others, when the text isn't plain ASCII.
- A wrong length. Recover at the next valid tag and report the record; never drop it silently.
- `TIME_ON` with four or six digits.
- Band without frequency, or frequency without band.
- Mode written as a submode, such as `FT4` or `USB` in `MODE`.
- Application-defined and user-defined fields.
- Windows, Mac and mixed line endings, a byte-order mark, and an unfinished last record.
- Files with 100,000 or more QSOs.

**Export** writes every known field and every extra field. It adds the app's own ID as `APP_LOGBOOKMAGIC_ID`, so a file that comes back is recognized. It covers the full log or a range of UTC dates, both days included; either end can be left open.

**Lossless test:** import, export, import into an empty log, and compare. No QSO or field may be missing. Differences allowed: field order, letter case of tags, and formatting of equal numbers.

These normalizations are also allowed, and the report lists each one so they can be seen:

- A submode written in `MODE` moves to `SUBMODE` under its ADIF mode: `FT4` becomes `MFSK` / `FT4`, `USB` becomes `SSB` / `USB`.
- Band and mode enumerations are written in ADIF's own letter case, such as `20m` for `20M`.
- A four-digit time gains `00` seconds.
- A missing band is filled from the frequency.
- A frequency finer than 1 Hz is rounded to the nearest Hz.

The original record is always kept untouched in `qso_origin`.

The check compares the original file with the file that comes out after the second import. A field repeated within one record can only keep its first value in the log; the check reports the second as lost, since it is then only in the original record. Run it from the app (Export & check) or from the command line: `cargo run --release -p logbook-core --bin lossless-check -- file.adi`.

**Reading details:**

- A field length that doesn't fit is tried as bytes and then as characters, and the one that ends cleanly before the next tag wins. If neither fits, the value runs to the next valid tag, trailing spaces and line breaks are trimmed, and the record is reported.
- A file that isn't valid UTF-8 is read as Windows-1252, and the report says so.
- The writer writes UTF-8 and counts lengths in characters.

## 6. Import

### Upload choice

Every ADIF import screen has an **Upload to external services** checkbox. It starts unchecked.

- **Checked:** new QSOs become `pending` for each service that is switched on, except where the file marks them as already sent.
- **Unchecked:** new QSOs become `held` for every service. They are never uploaded automatically, even after an edit. The operator can select some and upload them later.
- The screen shows how many QSOs are new, duplicates or need review, and how many would go to each service, before anything is saved.
- Watched folders have no import screen, so each folder has its own setting.
- QRZ lookups run either way. The checkbox controls uploads only.

- In step 1A, before services can be switched on and off, all six services count as switched on.
- A QSO the file marks as already sent to a service (such as `LOTW_QSL_SENT=Y` or `QRZCOM_QSO_UPLOAD_STATUS=Y`) is recorded as `sent` for that service, whether the box is checked or not.

The station call comes from `STATION_CALLSIGN`, or `OPERATOR` if that is missing. If records have neither, ask once for the file and suggest WW8L.

### IDs

A record carrying `APP_LOGBOOKMAGIC_ID` keeps it. Otherwise the ID is a version 5 UUID made from the station call, worked call, start time, band, mode and submode after normalizing them. The start time includes seconds; a four-digit time counts as `:00`. The UUID namespace is fixed in the core library and never changes. The same record imported on two devices gets the same ID.

### Duplicate matching

Station call, worked call, band and mode must agree. USB, LSB and SSB count as the same mode. Then:

| Start times differ by *(starting values)* | Action |
| --- | --- |
| 2 minutes or less | Merge automatically |
| Over 2 and up to 30 minutes | Hold for review |
| More than 30 minutes | Separate contacts |

- Merging fills blanks only. Conflicting values stay in the origin record and are shown in the history.
- The smaller ID survives and the other goes in `qso_alias`, so every device picks the same one.
- Different park references are never merged automatically.
- Two close records **inside one file** go to review, not automatic merge, because one program logged both on purpose.
- A record held for review still goes into the log as its own QSO, so nothing is lost and importing the file again doesn't add it twice. It goes on the review list with uploads held. **Same contact** merges the two; **Two contacts** keeps both. Either way its uploads then become `pending` if the import allowed uploads, or stay `held` if not.
- The review list has a **Keep both for all** button, because one import can bring hundreds of close pairs (FT8 contacts often repeat within minutes).
- A later record **in the same file** with the same ID as an earlier one is the same QSO if it agrees with it (it may add fields). If it gives any field a different value, it is kept as its own QSO, with an ID made the same way plus its repeat number, and goes to review. Importing the file again matches each version to its own QSO.
- A record with the same ID as a QSO already in the log is that QSO. It only fills blanks. If its park differs, the log keeps its own and the import screen says so.
- When two QSOs merge, the survivor keeps its own values and the other fills its blanks. For each service the survivor keeps the furthest-along upload status, and `held` beats `pending`, so a merge never starts an upload.
- A merged QSO keeps both original records.

### Watched folders

- Detect new and growing files. WSJT-X keeps adding to `wsjtx_log.adi`.
- Import a record only when its `<EOR>` is present.
- Remember the position in each file, and start again from the top if the file shrinks or is replaced. IDs make a re-read harmless.
- Never edit, move or delete the file.
- Each folder has its own **Upload to external services** setting, which starts unchecked, and a station call for records with no `STATION_CALLSIGN` or `OPERATOR`, filled in with WW8L. Changes apply to records read from then on.
- Only `.adi` and `.adif` files directly in the folder are read. Hidden files (such as macOS `._` copies) and folders inside it are skipped.
- Files already in a folder when it is added are imported too.
- While the app is open, the folders are checked every 2 seconds. A file whose size and modified time haven't changed is not read.
- A file whose start no longer matches what was read (checked by a checksum of the bytes already read) counts as replaced.
- Records read on different passes are still records in the same file, so two close ones go to review, not automatic merge.
- Each pass that finds new records is one import, with its own session.
- Folder settings and read positions belong to this computer and are never synced.

### Starting from RUMlogNG

RUMlogNG is made complete and fully uploaded by December 31, 2026. Its export has no station call in any record; every contact in it was made as WW8L, so the import uses WW8L for the whole file. Its export on January 1, 2027 is the baseline, imported with uploads **unchecked**. A second export later brings across contacts made in between.

### Logging by hand

- The entry line takes a call, Tab moves through the fields, Enter logs and Esc clears. Band, frequency and mode carry over to the next contact.
- A contact needs a band and a mode. Without a radio connected, the entry line says so and shows the band, frequency and mode that will be logged, since they are carried over and may be out of date. Until step 2A that is always the case. Logging with no frequency asks first, once each time the app is open.
- The start time is when the call is first typed, and the end time is when Enter is pressed. Typing a date or time logs the contact at that time instead.
- Typed QSOs are `pending` for every service that is switched on.
- As the call is typed, earlier contacts with that station show, including portable and prefixed forms of the call (`W1AW/P`, `VE3/W1AW`).
- Edits, deletes and new QSOs can be undone with ⌘Z (in an empty field or outside the entry line) or the Undo link. Undo makes a new change; history keeps both.

## 7. Sync and merge

1. Each device writes its own change files to the bucket and never touches another device's.
2. Every change has a device ID and a logical counter. Clock time is recorded but never decides a conflict.
3. Merging is per field. The higher counter wins, and device ID breaks a tie.
4. `operator` and `import` values always beat `lookup` values, whatever the counter.
5. Deleting sets a flag that syncs like any other change, and can be undone.
6. Losing values stay in the change history.

Main test: random edits on three simulated devices, synced in random order with repeats, always end in identical logs.

Record changes in this form from step 1A, although syncing arrives in 1C.

## 8. Lookups

- QRZ fills name, grid, state, county, country and zones where they are blank.
- The call on the entry line is looked up when typing pauses for half a second *(starting value)*, once it looks like a whole call. The answer is only shown; the blanks are filled after the contact is logged, so they are recorded as looked up, not typed, and logging never waits.
- Results are cached, and QSOs queue when offline. A result is reused for 30 days, and "no such call" for 1 day *(starting values)*.
- For park-to-park contacts and calls signed /P or /M, leave grid, state and county blank unless the other station sent them or their park supplies them. QRZ gives the home address.

**Which QSOs:** typed ones, and imported ones (by hand or from a watched folder) that started in the last 7 days *(starting value)*. Older ones are looked up only when the operator selects them and asks: QRZ gives today's address, not the one at the time. New contacts go ahead of a bulk request.

**What is filled:**

- Zones follow the same rule as grid, state and county.
- A logged park, SIG or summit reference, or a logged grid (first four characters), state or county that differs from QRZ's, also means the station was away.
- `/QRP` counts as home. `/P`, `/M` and `/A` get name and country. Any other addition, such as `DL/K9ZZZ`, `K9ZZZ/4` or `/MM`, gets the name only.
- Country is QRZ's `land` (the DXCC entity), not `country` (the mailing address). If the address is in another entity, the place is left blank.
- A grid QRZ worked out from a ZIP code is cut to four characters. One that is only the middle of a state or country is not used.
- State and county are filled only for the United States, Alaska and Hawaii. County is written as ADIF has it: `OH,Franklin`.
- If the call is corrected, everything the lookup filled is withdrawn and looked up again. If a park, grid, state or county is added or changed, the looked-up place is withdrawn and worked out again. Logged and typed values are never touched.

**How:**

- The lookup client is in the core library, for every platform. One request a second at most, by HTTPS POST so the password and session key are never in a web address.
- A wrong password is tried once, then waits for a new sign-in. No connection is retried after a minute. A refused account is left alone for a day.
- The queue belongs to this computer and is never synced; the values it fills are.
- The QRZ username is a setting in the log. The password is in the operating system's secure storage, and is read only when QRZ has to be asked, since the system may ask the operator first.

## 9. Uploads

Each service is a plug-in with four jobs: check the login, send, report the result, fetch confirmations. One failing never holds up another. Each can be switched on or off by station call.

| Service | Method | Must handle |
| --- | --- | --- |
| LoTW | Run TQSL on the hub | Station location comes from TQSL, so group QSOs by location. Resend only changed QSOs |
| QRZ | Web API, one QSO per insert | Subscription, API key, identifiable user agent. Never use replace automatically; it can overwrite confirmed QSOs |
| Club Log | `realtime.php` for live QSOs, `putlogs.php` for batches | App key. Stop at once on a 403. Never publish the key |
| eQSL | ADIF upload | Confirm details from eQSL's own documentation |
| HRDLog.net | Web request, one QSO at a time | Upload code. Bulk loading may need its website |
| HamQTH | Free web API | Login. Supports add, change and delete |
| POTA | Write the file; the operator uploads it at pota.app | No documented upload API |

- New QSOs wait 15 minutes before upload *(starting value)*, to allow corrections.
- Keys and passwords go in the operating system's secure storage.

## 10. POTA

An activation is a mode of the main log. Start one, enter one or more parks, and QSOs are tagged until it ends.

- The park list is stored on the device.
- Show the count toward 10 QSOs, resetting at 00:00 UTC.
- Write one file per park per UTC day: `WW8L@US-1234-20261221.adi`.
- A two-fer QSO is stored once and exported to both files.
- Exports use `MY_SIG`, `MY_SIG_INFO`, `SIG` and `SIG_INFO`. Ask for the state when a park crosses state lines.
- A QSO imported during an activation gets the park tag from its time and station call.

## 11. Radio control and keying

**Radio profiles** hold the radio, control connection, audio devices, CW method, voice method and WSJT-X name.

| | CW | Voice |
| --- | --- | --- |
| Message | Text with fill-ins: my call, their call, report, name, park | One recording per key |
| Sent by | The radio's own keyer, by control command | Playing into the radio while holding transmit |
| Fallback | An external keyer such as a WinKeyer | The radio's own voice memories |

- A connected radio supplies the band, frequency and mode. If it is lost or stops answering, the entry line shows an alert at once and its last values are never logged as if they were current.
- F-keys follow the radio's mode. Daily, POTA and hunting have separate message sets.
- Repeat CQ has an adjustable gap and stops when a call is typed.
- Enter sends the next message, as in N1MM. It can be turned off.
- Esc stops everything. A time limit releases transmit if anything hangs.
- Only one user per radio: keying is locked while WSJT-X has it.
- Every radio needs testing. Not all accept typed CW over the control cable.

## 12. FT8

WSJT-X is the modem and Logbook Magic makes the decisions, over WSJT-X's UDP link. Protocol reference: `Network/NetworkMessage.hpp` in the WSJT-X source.

Checked in the September 2026 source, not yet on a running copy:

- **Available:** decodes, status, logged QSOs, reply to a decode, halt transmit, switch configuration, change mode, set free text.
- **Not available:** set frequency, turn on transmit, start CQ, choose the time slot.
- Reply turns on transmit only if "Double-click on call sets Tx enable" is checked.
- "Accept UDP requests" must be on.

So the app tunes the radio itself, and a **small WSJT-X patch** adds three commands: start CQ, set the CQ message, and choose the even or odd slot. Every computer that calls CQ needs the same patched build.

**Answering rules** apply to every radio: who to answer, who to skip, which first, when to give up. Two radios never call the same station at once. Each rule can answer or only alert, and a practice mode never transmits.

**Operating plans** come later: keep calling CQ, change the CQ after a contact, alternate calling and answering, and switch slots. All radios switch slots together.

**Several computers:**

- Each WSJT-X points its UDP server at the main computer and has a unique rig name across all machines.
- A helper runs on each other computer. It is this app in a background mode, and it launches WSJT-X, tunes the radio and holds logged QSOs until the main program confirms them.
- If the helper loses the main program for 30 seconds *(starting value)*, it halts transmit.
- Local network or VPN only. The messages have no password.

A control operator stays present. Review the FCC automatic control rules before building any automatic CQ.

## 13. Backup

- Nightly from the hub: a database snapshot and a full ADIF export.
- Run SQLite's integrity check and reopen the ADIF to compare counts before uploading.
- Keep 30 daily, 12 monthly and every yearly copy *(starting values)*.
- Use a key that can add but not delete, in a bucket with versioning.
- Warn and keep old copies if the QSO count falls by more than 1% overnight *(starting value)*.
- Restore builds a new log beside the current one.

## 14. Steps

| Step | Ships | Done when |
| --- | --- | --- |
| 1A | Log core: Mac and Windows app, manual entry, ADIF import and export, watched folder, duplicate matching | The full RUMlogNG log passes the lossless test, and a second import adds zero QSOs |
| 1B | Lookups, uploads, confirmations | A week of real contacts reaches all six services with no duplicates |
| 1C | Sync, snapshots, iPad and Android apps | Three devices edited offline end up identical, and a snapshot restores cleanly |
| 1D | POTA, statistics and maps | A real activation, logged offline on a tablet, is accepted by pota.app |
| 2A | Radio control, CW and voice keying | CW and voice contacts work from the F-keys on two different radios, and Esc always stops transmitting |
| 2B | WSJT-X control, answering rules, CQ patch, several radios, then several computers | Radios on two computers run together, every QSO lands once, and unplugging the network stops the remote one |
| Later | DX cluster, bandmap, spotting | Set when phase 2 closes |

RUMlogNG stays the official log until 1C passes.

Releases are numbered by date, `YY.M.D` with no leading zeros (26.12.23). Pushing a tag `vYY.M.D` builds the Mac and Windows installers into a draft GitHub Release.

## 15. Still open

- Club Log app key, requested from its helpdesk (1B).
- Storage provider (1C).
- Paid Apple developer account; without it an iPad build stops opening after 7 days (1C).
- Which WSJT-X version gets the patch (2B).

## 16. Related projects

- **PartyHams Logger** (Python, GPL-3.0-or-later): port ideas for statistics, POTA spots, IC-7610 control, keying and WSJT-X decoding. Its sync replaces whole records; this one merges by field.
- **ADIF Editor** (Swift): same fill-blanks rule, park stamping and file naming.
- **CodePlug Magic** (Tauri 2, React, Rust, SQLite): same tools, a good reference for project setup.
