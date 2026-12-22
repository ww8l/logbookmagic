//! Developer aid: how far apart the pairs an import would send to review are.
//! cargo run --release -p logbook-core --example review_gaps -- file.adi
use logbook_core::adif::parse;
use logbook_core::import::{plan, Action, ImportOptions};
use logbook_core::store::Log;

#[tokio::main]
async fn main() {
    let path = std::env::args().nth(1).expect("file");
    let bytes = std::fs::read(&path).unwrap();
    let log = Log::open_in_memory().await.unwrap();
    let opts = ImportOptions {
        station_call: Some("WW8L".into()),
        ..Default::default()
    };
    let p = plan(&log, &parse(&bytes), &opts).await.unwrap();
    let mut buckets = [0usize; 6];
    let labels = [
        "same second",
        "under 1 min",
        "1-2 min",
        "2-5 min",
        "5-15 min",
        "15-30 min",
    ];
    let mut modes = std::collections::BTreeMap::new();
    for it in &p.items {
        if let Action::Review { seconds, .. } = it.action {
            let b = match seconds {
                0 => 0,
                1..=59 => 1,
                60..=120 => 2,
                121..=300 => 3,
                301..=900 => 4,
                _ => 5,
            };
            buckets[b] += 1;
            *modes
                .entry(it.converted.mode.clone().unwrap_or_default())
                .or_insert(0) += 1;
        }
    }
    for (l, n) in labels.iter().zip(buckets) {
        println!("{l:>12}: {n}");
    }
    println!("by mode: {modes:?}");
}
