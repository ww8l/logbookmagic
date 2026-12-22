//! A generated file of 100,000 QSOs parses without errors.

use logbook_core::adif::{parse, synthetic::synthetic_log};
use std::time::Instant;

#[test]
fn hundred_thousand_qsos_parse_without_errors() {
    const N: usize = 100_000;
    let text = synthetic_log(N);
    let start = Instant::now();
    let f = parse(text.as_bytes());
    let took = start.elapsed();
    eprintln!(
        "parsed {N} QSOs ({:.1} MB) in {:.2?} (debug build)",
        text.len() as f64 / 1e6,
        took
    );
    assert_eq!(f.records.len(), N);
    assert!(f.unfinished.is_none());
    let issues: Vec<_> = f.all_issues().collect();
    // Non-ASCII names are written with character lengths, which is noted once.
    assert!(issues.len() <= 1, "{:?}", &issues[..issues.len().min(5)]);
    for (i, r) in f.records.iter().enumerate() {
        assert_eq!(r.get("APP_SYNTH_SEQ"), Some(i.to_string().as_str()));
    }
}
