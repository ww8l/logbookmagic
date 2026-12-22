//! One test for every reading case in DESIGN.md section 5, run against the
//! synthetic files in `fixtures/adif/` (made by `scripts/make_adif_fixtures.py`).

use logbook_core::adif::{
    band_for_freq, canonical_band, normalize_mode, parse, parse_freq_mhz, parse_time, write_header,
    write_record, AdifFile, Encoding, IssueKind,
};
use std::path::PathBuf;

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/adif")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn read(name: &str) -> AdifFile {
    parse(&fixture(name))
}

fn calls(f: &AdifFile) -> Vec<&str> {
    f.records.iter().map(|r| r.get("CALL").unwrap()).collect()
}

fn header_names(f: &AdifFile) -> Vec<&str> {
    f.header.fields.iter().map(|f| f.name.as_str()).collect()
}

// --- No header, or a header with no <EOH> ---------------------------------

#[test]
fn no_header() {
    let f = read("no_header.adi");
    assert!(!f.header.had_eoh);
    assert!(f.header.fields.is_empty());
    assert_eq!(calls(&f), ["K9ZZZ", "N0CALL"]);
    assert_eq!(f.all_issues().count(), 0);
}

#[test]
fn header_without_eoh() {
    let f = read("header_no_eoh.adi");
    assert!(!f.header.had_eoh);
    assert!(f.header.preamble.contains("forgets EOH"));
    assert_eq!(header_names(&f), ["ADIF_VER", "PROGRAMID"]);
    assert_eq!(calls(&f), ["K9ZZZ", "N0CALL"]);
    assert!(
        f.records[0].get("ADIF_VER").is_none(),
        "header fields moved out of the first record"
    );
}

#[test]
fn header_starting_with_a_tag() {
    let f = read("header_starts_with_tag.adi");
    assert!(f.header.had_eoh);
    assert_eq!(header_names(&f), ["ADIF_VER", "PROGRAMID"]);
    assert_eq!(calls(&f), ["K9ZZZ"]);
}

// --- Tags in any letter case, with or without a data-type letter -----------

#[test]
fn tags_in_any_case_with_or_without_type() {
    let f = read("tag_case.adi");
    assert!(f.header.had_eoh);
    assert_eq!(calls(&f), ["K9ZZZ", "N0CALL"]);
    let r = &f.records[0];
    assert_eq!(r.get("qso_date"), Some("20260105"));
    let freq = r.fields.iter().find(|x| x.name == "FREQ").unwrap();
    assert_eq!(freq.value, "14.074");
    assert_eq!(freq.type_code, Some('N'));
    assert!(r.fields.iter().all(|x| x.name == x.name.to_uppercase()));
    assert_eq!(f.all_issues().count(), 0);
}

// --- Lengths in bytes or characters ----------------------------------------

#[test]
fn lengths_counted_in_bytes() {
    let f = read("lengths_in_bytes.adi");
    check_nonascii(&f);
    assert_eq!(f.all_issues().count(), 0);
}

#[test]
fn lengths_counted_in_characters() {
    let f = read("lengths_in_chars.adi");
    check_nonascii(&f);
    let kinds: Vec<_> = f.all_issues().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        [IssueKind::LengthInCharacters],
        "noted once per file"
    );
}

fn check_nonascii(f: &AdifFile) {
    assert_eq!(f.encoding, Encoding::Utf8);
    let names: Vec<_> = f.records.iter().map(|r| r.get("NAME").unwrap()).collect();
    assert_eq!(names, ["José Müller", "Jyväskylä Ørsted", "山田 太郎"]);
    let qths: Vec<_> = f.records.iter().map(|r| r.get("QTH").unwrap()).collect();
    assert_eq!(qths, ["Ávila", "Åland", "東京"]);
}

#[test]
fn windows_1252_file() {
    let f = read("windows1252.adi");
    assert_eq!(f.encoding, Encoding::Windows1252);
    assert_eq!(f.records[0].get("NAME"), Some("François"));
}

// --- A wrong length: recover and report, never drop ------------------------

#[test]
fn wrong_length_recovers_and_reports() {
    let f = read("wrong_length.adi");
    assert_eq!(calls(&f), ["K9ZZZ", "N0CALL", "W9ZZZ", "K0ZZZ"]);

    let names: Vec<_> = f.records.iter().map(|r| r.get("NAME")).collect();
    assert_eq!(
        names,
        [Some("Bob"), Some("Johnson"), Some("Mary Ann"), None]
    );

    for r in &f.records[..3] {
        assert_eq!(r.issues.len(), 1, "{:?}", r.issues);
        assert_eq!(r.issues[0].kind, IssueKind::LengthMismatch);
        // Every field after the bad one is still read.
        assert_eq!(r.get("QSO_DATE"), Some("20260107"));
        assert_eq!(r.get("MODE"), Some("CW"));
    }
    assert!(f.records[3].issues.is_empty());
}

// --- TIME_ON with four or six digits ----------------------------------------

#[test]
fn time_on_four_or_six_digits() {
    let f = read("time_on_4_and_6.adi");
    let times: Vec<_> = f
        .records
        .iter()
        .map(|r| parse_time(r.get("TIME_ON").unwrap()).unwrap())
        .collect();
    assert_eq!(times[0].to_adif(), "093000");
    assert!(!times[0].had_seconds);
    assert_eq!(times[1].to_adif(), "093045");
    assert!(times[1].had_seconds);
}

// --- Band without frequency, frequency without band ------------------------

#[test]
fn band_and_frequency_either_way() {
    let f = read("band_freq.adi");
    let r = &f.records;

    // Band only: kept, in ADIF case.
    assert_eq!(r[0].get("FREQ"), None);
    assert_eq!(canonical_band(r[0].get("BAND").unwrap()), Some("20m"));

    // Frequency only: band comes from it.
    assert_eq!(r[1].get("BAND"), None);
    let hz = parse_freq_mhz(r[1].get("FREQ").unwrap()).unwrap().hz;
    assert_eq!(hz, 7_030_500);
    assert_eq!(band_for_freq(hz), Some("40m"));

    // Both, with sub-hertz digits rounded.
    let fq = parse_freq_mhz(r[2].get("FREQ").unwrap()).unwrap();
    assert_eq!(fq.hz, 28_075_000);
    assert!(fq.rounded);
    assert_eq!(
        band_for_freq(fq.hz),
        canonical_band(r[2].get("BAND").unwrap())
    );
}

// --- Mode written as a submode ----------------------------------------------

#[test]
fn mode_written_as_submode() {
    let f = read("mode_as_submode.adi");
    let got: Vec<_> = f
        .records
        .iter()
        .map(|r| {
            let p = normalize_mode(r.get("MODE").unwrap(), r.get("SUBMODE"));
            (p.mode, p.submode, p.moved)
        })
        .collect();
    let want = [
        ("MFSK", Some("FT4"), true),
        ("SSB", Some("USB"), true),
        ("FT8", None, false),
        ("MFSK", Some("FT4"), false),
    ];
    for (g, w) in got.iter().zip(want) {
        assert_eq!((g.0.as_str(), g.1.as_deref(), g.2), w);
    }
}

// --- Application-defined and user-defined fields ---------------------------

#[test]
fn app_and_user_defined_fields_survive_a_round_trip() {
    let f = read("app_and_userdef.adi");
    assert_eq!(header_names(&f), ["ADIF_VER", "USERDEF1", "USERDEF2"]);
    let ud1 = &f.header.fields[1];
    assert_eq!(ud1.value, "SWEATER_SIZE,{S,M,L}");
    assert_eq!(ud1.type_code, Some('E'));

    let r = &f.records[0];
    assert_eq!(r.get("SWEATER_SIZE"), Some("M"));
    assert_eq!(r.get("EPC"), Some("123"));
    assert_eq!(r.get("APP_RUMLOG_FLAGS"), Some("x;y"));
    assert_eq!(r.get("APP_N1MM_POINTS"), Some("1"));
    assert!(r.get("APP_LOGBOOKMAGIC_ID").is_some());

    // Write it out and read it back: every field, value and type survives.
    let mut out = String::new();
    write_header(&mut out, &f.header.fields, "test");
    write_record(&mut out, &r.fields);
    let back = parse(out.as_bytes());
    assert_eq!(back.records[0].fields, r.fields);
    for h in &f.header.fields {
        assert!(back.header.fields.contains(h), "{h:?}");
    }
}

// --- Line endings, byte-order mark, unfinished last record -----------------

#[test]
fn windows_mac_and_mixed_line_endings() {
    for name in ["crlf.adi", "cr_only.adi", "mixed_endings.adi"] {
        let f = read(name);
        assert!(f.header.had_eoh, "{name}");
        assert_eq!(calls(&f), ["K9ZZZ", "N0CALL", "W9ZZZ"], "{name}");
        for r in &f.records {
            for fl in &r.fields {
                assert!(!fl.value.contains(['\r', '\n']), "{name}: {fl:?}");
            }
        }
        assert_eq!(f.all_issues().count(), 0, "{name}");
    }
}

#[test]
fn byte_order_mark() {
    let f = read("bom.adi");
    assert!(f.had_bom);
    assert!(f.header.had_eoh);
    assert!(!f.header.preamble.starts_with('\u{feff}'));
    assert_eq!(calls(&f), ["K9ZZZ"]);
}

#[test]
fn unfinished_last_record() {
    let bytes = fixture("unfinished.adi");
    let f = parse(&bytes);
    assert_eq!(calls(&f), ["K9ZZZ", "N0CALL"]);
    let tail = f.unfinished.as_ref().expect("unfinished record reported");
    assert_eq!(tail.get("CALL"), Some("W9ZZZ"));
    assert_eq!(
        tail.issues.last().unwrap().kind,
        IssueKind::UnfinishedRecord
    );

    // A watched folder resumes after the last complete record.
    assert!(bytes[..f.complete_until].ends_with(b"<EOR>"));
    assert!(bytes[f.complete_until..]
        .trim_ascii_start()
        .starts_with(b"<STATION_CALLSIGN"));

    // When the rest arrives, only the new record is read from there.
    let mut grown = bytes.clone();
    grown.extend_from_slice(b"0114 <TIME_ON:4>2002 <BAND:3>20m <MODE:2>CW <EOR>\n");
    let more = parse(&grown[f.complete_until..]);
    assert_eq!(calls(&more), ["W9ZZZ"]);
    assert!(more.unfinished.is_none());
}

#[test]
fn record_spans_cover_the_original_text() {
    let bytes = fixture("crlf.adi");
    let f = parse(&bytes);
    for r in &f.records {
        let raw = &bytes[r.span.clone()];
        assert!(raw.starts_with(b"<STATION_CALLSIGN"));
        assert!(raw.ends_with(b"<EOR>"));
        // Reading the span alone gives the same record.
        let again = parse(raw);
        assert_eq!(again.records[0].fields, r.fields);
    }
}
