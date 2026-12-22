# Logbook Magic: kickoff

## For Tim

1. In your home folder on the Mac, make a new folder named `logbookmagic`.
2. Put `DESIGN.md` and `KICKOFF.md` in it.
3. Open that folder in Claude Code.
4. Paste everything under "Prompt" below.

Claude Code will stop after each milestone and tell you what to try.

---

## Prompt

Read `DESIGN.md` in full before doing anything. It is the specification for WW8L Logbook Magic, a ham radio logger. You are building **step 1A only**: the log core, manual entry, ADIF import and export, watched folders and duplicate matching.

### How to work

- Do one milestone at a time. At the end of each, run all tests, commit, tell me in plain words what I can try, and wait for my go-ahead.
- Give me instructions in order, a few steps at a time.
- Do setup and file placement yourself where you can. Ask before installing anything system-wide.
- Don't create a GitHub repository or push anything until I say so.
- If the design is unclear or looks wrong, stop and ask. If we change something, update `DESIGN.md` in the same commit.
- Don't build ahead. No uploads, QRZ lookups, sync, POTA screens, radio control or WSJT-X control. Do create the database fields they will need, as section 4 describes.
- The repo will be public. Never commit my real logs, keys or passwords. Test files in `fixtures/` must be made up.

### Milestones

**M0. Setup**
- Check for Xcode command line tools, Rust and Node, and report what is missing.
- Create the project laid out as in section 3, with GPL-3.0-or-later, a `.gitignore` that blocks `.adi`, `.adif` and database files outside `fixtures/`, and a short `CLAUDE.md` holding the rules from section 2 and the test commands.
- Add a GitHub Actions file that tests on Mac, Windows and Linux, ready for when the repo is pushed.
- *Done when:* an empty app window opens on my Mac and the tests run.

**M1. ADIF**
- Build the parser and writer in `logbook-core`, working from the public ADIF specification.
- Write a test for every case in section 5.
- *Done when:* every case passes and a generated file of 100,000 QSOs parses without errors. Report how long it took.

**M2. Database**
- Build the tables in section 4, migrations, change records and the field-source rules.
- *Done when:* tests show that a lookup value never replaces a logged one, a deleted QSO can be restored, and unknown fields are kept.

**M3. Import and export**
- Build IDs, duplicate matching, the review list and the import screen, including the upload checkbox. It starts unchecked and only records `pending` or `held`; nothing is sent.
- Build full-log export.
- Add a lossless check I can run on any ADIF file. It must not change my log, and it lists anything lost.
- *Done when:* I run the lossless check on my real RUMlogNG export with nothing lost, and importing that file twice adds zero QSOs the second time. I will run this on my Mac.

**M4. Logging**
- Build the log table and keyboard-first entry: type a call, Tab through the fields, Enter to log.
- Show earlier contacts with a station as the call is typed.
- Add search, filters by band, mode and date, editing with history, delete and undo.
- *Done when:* I can log ten contacts without the mouse, and the table scrolls smoothly with my full log loaded.

**M5. Watched folders**
- Build folder watching with an upload setting per folder.
- *Done when:* a file dropped in the folder is imported, a growing WSJT-X log adds only new QSOs, half-written records wait, and the source files are unchanged byte for byte.

**M6. Windows and wrap-up**
- Get the Windows build working through GitHub Actions, once I have approved the repo.
- Write a short README.
- Check step 1A's "done when" line in section 14 and list anything that falls short.

### Start now

Read `DESIGN.md`. Then give me a short list of anything unclear or contradictory, and your plan for M0. Wait for my answer before creating files.
