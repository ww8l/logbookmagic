//! Times importing a made-up log into a database file, importing it again,
//! exporting, and the lossless check.
//!
//! cargo run --release -p logbook-core --example import_timing [count]

use logbook_core::adif::synthetic::synthetic_log;
use logbook_core::import::{import, ImportOptions};
use logbook_core::{export::export_log, lossless, store::Log};
use std::time::Instant;

#[tokio::main]
async fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(100_000);
    let text = synthetic_log(n);
    let dir = std::env::temp_dir().join(format!("lbm-timing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("timing.sqlite");
    let log = Log::open(&path).await.unwrap();
    let opts = ImportOptions {
        upload: false,
        station_call: Some("WW8L".into()),
        source_file: None,
        ..Default::default()
    };

    let t = Instant::now();
    let r = import(&log, text.as_bytes(), &opts).await.unwrap();
    println!(
        "first import:  {:>6.1?}  added {}, merged {}, review {}",
        t.elapsed(),
        r.added,
        r.merged,
        r.reviews
    );

    let t = Instant::now();
    let r = import(&log, text.as_bytes(), &opts).await.unwrap();
    println!(
        "second import: {:>6.1?}  added {}, duplicates {}",
        t.elapsed(),
        r.added,
        r.duplicates
    );

    let t = Instant::now();
    let out = export_log(&log).await.unwrap();
    println!(
        "export:        {:>6.1?}  {:.1} MB",
        t.elapsed(),
        out.len() as f64 / 1e6
    );
    log.close().await;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    println!("database file: {:.0} MB", size as f64 / 1e6);
    std::fs::remove_dir_all(&dir).ok();

    let r = lossless::check(text.as_bytes()).await.unwrap();
    println!(
        "lossless:      {:>6.1?}  {}",
        r.took,
        if r.passed() { "passed" } else { "FAILED" }
    );
}
