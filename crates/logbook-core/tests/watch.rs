//! M5: watched folders. Files dropped in are imported, a growing WSJT-X log
//! adds only its new QSOs, half-written records wait, and the files are
//! never changed.

use logbook_core::store::{Log, Service, UploadStatus};
use logbook_core::watch::{self, Folder};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

const HEADER: &str = "WSJT-X ADIF Export<eoh>\n";

/// One made-up record, written the way WSJT-X writes them.
fn wsjtx(call: &str, time: &str, extra: &str) -> String {
    format!(
        "<call:{}>{call} <gridsquare:4>FN42 <mode:3>FT8 <rst_sent:3>-10 <rst_rcvd:3>-12 \
         <qso_date:8>20261220 <time_on:6>{time} <qso_date_off:8>20261220 <time_off:6>{time} \
         <band:3>20m <freq:9>14.075123 <station_callsign:4>WW8L <my_gridsquare:6>EN81ab \
         {extra}<eor>\n",
        call.len()
    )
}

fn append(path: &Path, text: &[u8]) {
    let mut f = OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .unwrap();
    f.write_all(text).unwrap();
}

async fn setup(upload: bool) -> (Log, tempfile::TempDir, Folder) {
    let log = Log::open_in_memory().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = log
        .add_watch_folder(dir.path().to_str().unwrap(), upload, "WW8L")
        .await
        .unwrap();
    (log, dir, folder)
}

#[tokio::test]
async fn a_file_dropped_in_the_folder_is_imported() {
    let (log, dir, folder) = setup(false).await;
    assert!(watch::check_folder(&log, &folder).await.unwrap().is_empty());

    let body = format!(
        "{HEADER}{}{}",
        wsjtx("K1ABC", "140000", ""),
        wsjtx("K2DEF", "141500", "")
    );
    std::fs::write(dir.path().join("dropped.adi"), &body).unwrap();
    let reads = watch::check_folder(&log, &folder).await.unwrap();
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].added, 2);
    assert_eq!(log.qso_count().await.unwrap(), 2);

    // Each QSO keeps its record exactly as it was in the file.
    let ids = log.qso_ids(false).await.unwrap();
    let raw = log.origins(&ids[0]).await.unwrap();
    assert_eq!(raw[0], wsjtx("K1ABC", "140000", "").trim_end().as_bytes());

    // Nothing changed, so nothing is read again.
    assert!(watch::check_folder(&log, &folder).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_growing_log_adds_only_its_new_qsos() {
    let (log, dir, folder) = setup(false).await;
    let path = dir.path().join("wsjtx_log.adi");
    append(&path, HEADER.as_bytes());
    append(&path, wsjtx("K1ABC", "140000", "").as_bytes());
    let r = watch::check_folder(&log, &folder).await.unwrap();
    assert_eq!(r[0].added, 1);

    for (i, call) in ["K2DEF", "K3GHI", "K4JKL"].iter().enumerate() {
        append(
            &path,
            wsjtx(call, &format!("14{}000", i + 1), "").as_bytes(),
        );
        let r = watch::check_folder(&log, &folder).await.unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].added, 1, "{call}");
        // Earlier records are not imported again.
        assert_eq!(r[0].duplicates, 0, "{call}");
        assert!(!r[0].restarted);
    }
    assert_eq!(log.qso_count().await.unwrap(), 4);

    let files = log.watch_files(&folder.id).await.unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].added, 4);
    // Read up to the last <eor>, which is followed by a line break.
    assert_eq!(
        files[0].position as u64 + 1,
        std::fs::metadata(&path).unwrap().len()
    );
}

#[tokio::test]
async fn a_half_written_record_waits_for_its_end() {
    let (log, dir, folder) = setup(false).await;
    let path = dir.path().join("wsjtx_log.adi");
    let rec = wsjtx("K1ABC", "140000", "<name:4>José ");
    append(&path, HEADER.as_bytes());

    // Cut the record in several places, including inside the "é".
    let cut_at = [
        10,
        rec.find("José").unwrap() + 4,
        rec.find("<eor>").unwrap() + 2,
    ];
    let mut written = 0;
    for &cut in &cut_at {
        append(&path, &rec.as_bytes()[written..cut]);
        written = cut;
        let r = watch::check_folder(&log, &folder).await.unwrap();
        assert_eq!(r[0].added, 0, "cut at {cut}");
        assert!(r[0].waiting, "cut at {cut}");
        assert_eq!(log.qso_count().await.unwrap(), 0);
    }
    append(&path, &rec.as_bytes()[written..]);
    let r = watch::check_folder(&log, &folder).await.unwrap();
    assert_eq!(r[0].added, 1);
    assert!(!r[0].waiting);

    let id = &log.qso_ids(false).await.unwrap()[0];
    let q = log.get_qso(id).await.unwrap().unwrap();
    assert_eq!(q.get("name"), Some("José"));
    assert_eq!(q.get("call"), Some("K1ABC"));
}

#[tokio::test]
async fn a_replaced_or_shrunk_file_is_read_again_without_doubling() {
    let (log, dir, folder) = setup(false).await;
    let path = dir.path().join("wsjtx_log.adi");
    let three = format!(
        "{HEADER}{}{}{}",
        wsjtx("K1ABC", "140000", ""),
        wsjtx("K2DEF", "141000", ""),
        wsjtx("K3GHI", "142000", "")
    );
    std::fs::write(&path, &three).unwrap();
    watch::check_folder(&log, &folder).await.unwrap();
    assert_eq!(log.qso_count().await.unwrap(), 3);

    // WSJT-X log cleared and started again: smaller, with one new QSO.
    std::fs::write(&path, format!("{HEADER}{}", wsjtx("K9XYZ", "150000", ""))).unwrap();
    let r = watch::check_folder(&log, &folder).await.unwrap();
    assert!(r[0].restarted);
    assert_eq!(r[0].added, 1);
    assert_eq!(log.qso_count().await.unwrap(), 4);

    // Replaced by a longer file whose start differs.
    let other = format!(
        "{HEADER}{}{}{}",
        wsjtx("K2DEF", "141000", ""),
        wsjtx("K1ABC", "140000", ""),
        wsjtx("K8UVW", "160000", "")
    );
    std::fs::write(&path, &other).unwrap();
    let r = watch::check_folder(&log, &folder).await.unwrap();
    assert!(r[0].restarted);
    assert_eq!(r[0].added, 1);
    assert_eq!(r[0].duplicates, 2);
    assert_eq!(log.qso_count().await.unwrap(), 5);
}

#[tokio::test]
async fn source_files_are_unchanged_byte_for_byte() {
    let (log, dir, folder) = setup(true).await;
    let path = dir.path().join("wsjtx_log.adi");
    append(&path, HEADER.as_bytes());
    for i in 0..5 {
        append(
            &path,
            wsjtx(&format!("K{i}ABC"), &format!("14{i}000"), "").as_bytes(),
        );
        append(&path, b"<call:5>K9");
        let before = std::fs::read(&path).unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        watch::check_folder(&log, &folder).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            modified
        );
        // Take the half record back off, as if it had never been written.
        let f = OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len((before.len() - 10) as u64).unwrap();
    }
    // Nothing else appeared in the folder.
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec!["wsjtx_log.adi"]);
    assert_eq!(log.qso_count().await.unwrap(), 5);
}

#[tokio::test]
async fn each_folder_has_its_own_upload_setting() {
    for upload in [false, true] {
        let (log, dir, folder) = setup(upload).await;
        std::fs::write(
            dir.path().join("a.adi"),
            format!(
                "{HEADER}{}",
                wsjtx("K1ABC", "140000", "<lotw_qsl_sent:1>Y ")
            ),
        )
        .unwrap();
        watch::check_folder(&log, &folder).await.unwrap();
        let id = &log.qso_ids(false).await.unwrap()[0];
        let ups = log.uploads(id).await.unwrap();
        for (s, st) in ups {
            let want = if s == Service::Lotw {
                UploadStatus::Sent
            } else if upload {
                UploadStatus::Pending
            } else {
                UploadStatus::Held
            };
            assert_eq!(st, want, "{s:?} upload={upload}");
        }
    }
}

#[tokio::test]
async fn the_folder_station_call_fills_only_records_without_one() {
    let log = Log::open_in_memory().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = log
        .add_watch_folder(dir.path().to_str().unwrap(), false, "ww8l/p")
        .await
        .unwrap();
    assert_eq!(folder.station_call, "WW8L/P");
    std::fs::write(
        dir.path().join("mixed.adi"),
        "<call:5>K1ABC <qso_date:8>20261220 <time_on:4>1400 <band:3>40m <mode:2>CW <eor>\n\
         <call:5>K2DEF <qso_date:8>20261220 <time_on:4>1500 <band:3>40m <mode:2>CW \
         <station_callsign:5>N0CAL <eor>\n",
    )
    .unwrap();
    watch::check_folder(&log, &folder).await.unwrap();
    let mut calls: Vec<String> = Vec::new();
    for q in log.all_qsos().await.unwrap() {
        calls.push(q.get("station_call").unwrap().to_string());
    }
    calls.sort();
    assert_eq!(calls, vec!["N0CAL", "WW8L/P"]);

    assert!(log
        .add_watch_folder(dir.path().to_str().unwrap(), false, "WW8L")
        .await
        .is_err());
    assert!(log.set_watch_folder(&folder.id, true, "  ").await.is_err());
}

#[tokio::test]
async fn close_records_in_one_file_go_to_review_even_when_read_apart() {
    let (log, dir, folder) = setup(true).await;
    let path = dir.path().join("wsjtx_log.adi");
    append(
        &path,
        format!("{HEADER}{}", wsjtx("K1ABC", "140000", "")).as_bytes(),
    );
    watch::check_folder(&log, &folder).await.unwrap();

    // The same station again a minute later: one program logged both, so it
    // goes to review instead of merging.
    append(&path, wsjtx("K1ABC", "140100", "").as_bytes());
    let r = watch::check_folder(&log, &folder).await.unwrap();
    assert_eq!(r[0].added, 1);
    assert_eq!(r[0].merged, 0);
    assert_eq!(r[0].reviews, 1);
    assert_eq!(log.qso_count().await.unwrap(), 2);
    let reviews = log.open_reviews().await.unwrap();
    assert_eq!(reviews.len(), 1);
    assert!(
        reviews[0].reason.contains("same file"),
        "{}",
        reviews[0].reason
    );
}

#[tokio::test]
async fn only_adif_files_are_read() {
    let (log, dir, folder) = setup(false).await;
    let rec = format!("{HEADER}{}", wsjtx("K1ABC", "140000", ""));
    for name in ["a.ADI", "b.adif", "notes.txt", "._a.adi", ".hidden.adi"] {
        std::fs::write(dir.path().join(name), &rec).unwrap();
    }
    std::fs::create_dir(dir.path().join("sub.adi")).unwrap();
    let r = watch::check_folder(&log, &folder).await.unwrap();
    let mut names: Vec<_> = r
        .iter()
        .map(|x| {
            Path::new(&x.path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, vec!["a.ADI", "b.adif"]);
    // The same QSO in two files is still one QSO.
    assert_eq!(log.qso_count().await.unwrap(), 1);
}

#[tokio::test]
async fn a_missing_folder_is_reported_and_kept() {
    let (log, dir, folder) = setup(false).await;
    drop(dir);
    assert!(watch::check_folder(&log, &folder).await.unwrap().is_empty());
    let f = &log.watch_folders().await.unwrap()[0];
    assert!(f
        .error
        .as_deref()
        .unwrap()
        .contains("Can't open the folder"));

    log.remove_watch_folder(&folder.id).await.unwrap();
    assert!(log.watch_folders().await.unwrap().is_empty());
}
