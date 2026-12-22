//! Times reading and writing a made-up log.
//!
//! cargo run --release -p logbook-core --example adif_timing [count]

use logbook_core::adif::{parse, synthetic::synthetic_log, write_header, write_record};
use std::time::Instant;

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(100_000);
    let text = synthetic_log(n);

    let t = Instant::now();
    let f = parse(text.as_bytes());
    let read = t.elapsed();

    let t = Instant::now();
    let mut out = String::with_capacity(text.len());
    write_header(&mut out, &f.header.fields, "timing");
    for r in &f.records {
        write_record(&mut out, &r.fields);
    }
    let write = t.elapsed();

    println!(
        "{} QSOs, {:.1} MB: read {:.0?}, write {:.0?}, {} issues",
        f.records.len(),
        text.len() as f64 / 1e6,
        read,
        write,
        f.all_issues().count()
    );
}
