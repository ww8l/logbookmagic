//! Imports a file into a scratch database (kept, for trying the app) and
//! times the log table's queries.
//!
//! cargo run --release -p logbook-core --example query_timing -- file.adi scratch.sqlite

use logbook_core::import::{import, ImportOptions};
use logbook_core::logging::Filter;
use logbook_core::store::{Log, ReviewAction};
use std::time::Instant;

#[tokio::main]
async fn main() {
    let file = std::env::args().nth(1).expect("file.adi");
    let db = std::env::args().nth(2).expect("scratch.sqlite");
    let log = Log::open(std::path::Path::new(&db)).await.unwrap();
    if log.qso_count().await.unwrap() == 0 {
        let bytes = std::fs::read(&file).unwrap();
        let opts = ImportOptions {
            station_call: Some("WW8L".into()),
            ..Default::default()
        };
        import(&log, &bytes, &opts).await.unwrap();
        log.resolve_all_reviews(ReviewAction::KeepBoth)
            .await
            .unwrap();
    }
    for (label, f) in [
        ("whole log", Filter::default()),
        (
            "search 'smith'",
            Filter {
                text: Some("smith".into()),
                ..Default::default()
            },
        ),
        (
            "20m FT8",
            Filter {
                band: Some("20m".into()),
                mode: Some("FT8".into()),
                ..Default::default()
            },
        ),
    ] {
        let t = Instant::now();
        let rows = log.query(&f).await.unwrap();
        println!("{label:>16}: {:>6} rows in {:.0?}", rows.len(), t.elapsed());
    }
    let t = Instant::now();
    let e = log.earlier_contacts("K1ABC", 12).await.unwrap();
    println!("earlier contacts: {} in {:.0?}", e.total, t.elapsed());
}
