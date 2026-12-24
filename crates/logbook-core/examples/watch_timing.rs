//! Times a watched WSJT-X log growing by one QSO at a time, on a log that
//! already holds many QSOs.
//!
//! cargo run --release -p logbook-core --example watch_timing [log size] [file size]

use logbook_core::adif::synthetic::synthetic_log;
use logbook_core::import::{import, ImportOptions};
use logbook_core::store::Log;
use logbook_core::watch;
use std::io::Write;
use std::time::Instant;

fn wsjtx(i: usize) -> String {
    let call = format!("K{}X{:03}", i % 10, i % 1000);
    let (h, m) = ((i / 60) % 24, i % 60);
    let day = 1 + (i / 1440) % 28;
    format!(
        "<call:{}>{call} <gridsquare:4>FN42 <mode:3>FT8 <rst_sent:3>-10 <rst_rcvd:3>-12 \
         <qso_date:8>202611{day:02} <time_on:6>{h:02}{m:02}15 <band:3>20m <freq:9>14.075123 \
         <station_callsign:4>WW8L <eor>\n",
        call.len()
    )
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let n: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(78_000);
    let f: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(20_000);
    let dir = std::env::temp_dir().join(format!("lbm-watch-{}", std::process::id()));
    let folder_dir = dir.join("folder");
    std::fs::create_dir_all(&folder_dir).unwrap();
    let log = Log::open(&dir.join("timing.sqlite")).await.unwrap();
    let opts = ImportOptions {
        station_call: Some("WW8L".into()),
        ..Default::default()
    };
    import(&log, synthetic_log(n).as_bytes(), &opts)
        .await
        .unwrap();

    let path = folder_dir.join("wsjtx_log.adi");
    let mut text = String::from("WSJT-X ADIF Export<eoh>\n");
    for i in 0..f {
        text.push_str(&wsjtx(i));
    }
    std::fs::write(&path, &text).unwrap();
    let folder = log
        .add_watch_folder(folder_dir.to_str().unwrap(), false, "WW8L")
        .await
        .unwrap();
    let t = Instant::now();
    let r = watch::check_folder(&log, &folder).await.unwrap();
    println!(
        "first read of a {f}-QSO file into a {n}-QSO log: {:.2} s, added {}",
        t.elapsed().as_secs_f64(),
        r[0].added
    );

    let t = Instant::now();
    let r = watch::check_folder(&log, &folder).await.unwrap();
    println!(
        "check with nothing new: {:.4} s ({} files read)",
        t.elapsed().as_secs_f64(),
        r.len()
    );

    let mut times = Vec::new();
    for i in f..f + 10 {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(wsjtx(i).as_bytes()).unwrap();
        drop(file);
        let t = Instant::now();
        let r = watch::check_folder(&log, &folder).await.unwrap();
        times.push(t.elapsed().as_secs_f64());
        assert_eq!(r[0].added, 1);
    }
    let avg = times.iter().sum::<f64>() / times.len() as f64;
    let max = times.iter().cloned().fold(0.0, f64::max);
    println!("one new QSO appended: avg {avg:.2} s, max {max:.2} s");
    log.close().await;
    std::fs::remove_dir_all(&dir).ok();
}
