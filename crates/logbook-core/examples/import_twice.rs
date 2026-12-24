//! Imports an ADIF file twice into a fresh scratch database and reports what
//! each import did. The file is only read; the scratch database is deleted.
//!
//! cargo run --release -p logbook-core --example import_twice -- file.adi [WW8L]

use logbook_core::import::{import, ImportOptions};
use logbook_core::store::Log;
use std::time::Instant;

#[tokio::main]
async fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: import_twice file.adi [station call]");
    let call = std::env::args().nth(2).unwrap_or_else(|| "WW8L".into());
    let bytes = std::fs::read(&path).expect("read file");
    let dir = std::env::temp_dir().join(format!("lbm-twice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = Log::open(&dir.join("scratch.sqlite")).await.unwrap();
    let opts = ImportOptions {
        upload: false,
        station_call: Some(call),
        source_file: Some(path.clone()),
        ..Default::default()
    };
    for round in 1..=2 {
        let t = Instant::now();
        let r = import(&log, &bytes, &opts).await.unwrap();
        println!(
            "import {round}: {:>5.1?}  added {}, merged {}, already in log {}, review {}, fields filled {}  -> {} QSOs in log",
            t.elapsed(),
            r.added,
            r.merged,
            r.duplicates,
            r.reviews,
            r.fields_filled,
            log.qso_count().await.unwrap()
        );
    }
    println!("open reviews: {}", log.open_reviews().await.unwrap().len());
    let t = Instant::now();
    let n = log
        .resolve_all_reviews(logbook_core::store::ReviewAction::KeepBoth)
        .await
        .unwrap();
    println!(
        "kept both for all {n} reviews in {:.1?}; {} QSOs in log",
        t.elapsed(),
        log.qso_count().await.unwrap()
    );
    log.close().await;
    std::fs::remove_dir_all(&dir).ok();
}
