//! Importing ADIF files: IDs, duplicate matching, the review list and upload
//! choices (DESIGN.md section 6).
//!
//! [`plan`] reads the file and the log and works out what would happen,
//! without saving anything; the import screen shows it. [`import`] does it.

pub mod convert;

use crate::adif::{self, AdifFile, Encoding};
use crate::store::{Log, NewQso, Result, Service, Source, StoreError, UploadStatus, SERVICES};
use convert::{convert, mode_key, Converted, Normalization};
use std::collections::HashMap;

/// Start times this close (seconds) merge automatically. *(starting value)*
pub const AUTO_MERGE_SECS: i64 = 120;
/// Start times this close (seconds) are held for review. *(starting value)*
pub const REVIEW_SECS: i64 = 30 * 60;

/// The station call suggested when a file has none.
pub const SUGGESTED_STATION_CALL: &str = "WW8L";

/// Choices made on the import screen.
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// The "Upload to external services" checkbox. Starts unchecked.
    pub upload: bool,
    /// Station call for records that have none.
    pub station_call: Option<String>,
    /// The file's path, recorded with the import.
    pub source_file: Option<String>,
    /// For a watched file: the byte offset already read. Records ending at
    /// or before it were imported earlier. They are not imported again, but
    /// still count as earlier records in the same file.
    pub resume_from: usize,
}

/// What will happen to one record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Not in the log: add it.
    New,
    /// Already in the log (same ID), or the same as an earlier record in
    /// this file. Only blank fields are filled.
    Duplicate { of: String },
    /// Close to a QSO already in the log: merge automatically.
    Merge { with: String, seconds: i64 },
    /// Close to another QSO: add it, put it on the review list and hold its
    /// uploads until reviewed.
    Review {
        with: String,
        seconds: i64,
        reason: String,
    },
}

/// One record's plan.
#[derive(Debug, Clone)]
pub struct Planned {
    /// Position of the record in the file, from 0.
    pub index: usize,
    pub id: String,
    pub action: Action,
    pub converted: Converted,
}

/// Everything the import screen shows before anything is saved.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub items: Vec<Planned>,
    pub records: usize,
    pub new: usize,
    pub duplicates: usize,
    pub merges: usize,
    pub reviews: usize,
    /// Records with no station call (and none chosen for the file yet).
    pub missing_station_call: usize,
    /// Per service: QSOs that would become pending if the box is checked.
    pub uploads_if_checked: Vec<(Service, usize)>,
    /// Per service: QSOs the file marks as already sent.
    pub already_sent: Vec<(Service, usize)>,
    /// Problems worked around, with the record number (from 1) if any.
    pub problems: Vec<(Option<usize>, String)>,
    /// The file ends partway through a record, which is not imported.
    pub unfinished_record: bool,
    pub program: Option<String>,
    pub encoding: Option<Encoding>,
}

/// What an import did.
#[derive(Debug, Clone, Default)]
pub struct ImportResult {
    pub batch_id: String,
    pub added: usize,
    pub duplicates: usize,
    pub merged: usize,
    pub reviews: usize,
    /// Fields filled in QSOs that were already in the log.
    pub fields_filled: usize,
}

type MatchKey = (String, String, String, String);

fn match_key(
    station: Option<&str>,
    call: Option<&str>,
    band: Option<&str>,
    mode: &str,
) -> Option<MatchKey> {
    Some((
        station?.trim().to_uppercase(),
        call?.trim().to_uppercase(),
        band?.trim().to_lowercase(),
        mode.to_string(),
    ))
}

struct Near {
    start: i64,
    id: String,
    park: Option<String>,
}

fn nearest(list: Option<&Vec<Near>>, start: i64) -> Option<(&Near, i64)> {
    list?
        .iter()
        .map(|n| (n, (n.start - start).abs()))
        .min_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.id.cmp(&b.0.id)))
}

fn parks_differ(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => !a.trim().eq_ignore_ascii_case(b.trim()),
        _ => false,
    }
}

/// Works out what importing `file` would do, without saving anything.
pub async fn plan(log: &Log, file: &AdifFile, opts: &ImportOptions) -> Result<Plan> {
    let (known, aliases) = log.known_ids().await?;
    let mut existing: HashMap<MatchKey, Vec<Near>> = HashMap::new();
    let mut parks: HashMap<String, String> = HashMap::new();
    for r in log.match_rows().await? {
        if let Some(pk) = &r.park {
            parks.insert(r.id.clone(), pk.clone());
        }
        let mk = mode_key(r.mode.as_deref(), r.submode.as_deref());
        if let (Some(k), Some(start)) = (
            match_key(
                r.station_call.as_deref(),
                r.call.as_deref(),
                r.band.as_deref(),
                &mk,
            ),
            r.start_utc,
        ) {
            existing.entry(k).or_default().push(Near {
                start,
                id: r.id,
                park: r.park,
            });
        }
    }
    let mut in_file: HashMap<MatchKey, Vec<Near>> = HashMap::new();
    // Earlier records in this file, by the ID they would have on their own:
    // positions in `p.items` of those that weren't duplicates.
    let mut seen: HashMap<String, Vec<usize>> = HashMap::new();

    // Positions in `p.items` of records read before `opts.resume_from`.
    let mut read_before: Vec<bool> = Vec::new();

    let mut p = Plan {
        unfinished_record: file.unfinished.is_some(),
        program: file
            .header
            .fields
            .iter()
            .find(|f| f.name == "PROGRAMID")
            .map(|f| f.value.clone()),
        encoding: Some(file.encoding),
        ..Default::default()
    };
    for i in &file.issues {
        p.problems.push((None, i.message.clone()));
    }

    for (index, rec) in file.records.iter().enumerate() {
        let earlier = rec.span.end <= opts.resume_from;
        if !earlier {
            p.records += 1;
            for i in &rec.issues {
                p.problems.push((Some(index + 1), i.message.clone()));
            }
        }
        let mut c = convert(rec);
        if !earlier {
            for pr in &c.problems {
                p.problems.push((Some(index + 1), pr.clone()));
            }
        }
        if c.station_call.is_none() {
            match &opts.station_call {
                Some(s) if !s.trim().is_empty() => c.supply_station_call(s.trim()),
                _ if earlier => {}
                _ => p.missing_station_call += 1,
            }
        }
        let base_id = c.id();

        // The same ID earlier in this file. If this record agrees with one of
        // those (it may add fields), it is that QSO. If it disagrees with all
        // of them, one program logged it twice on purpose, or the details
        // differ: keep it as its own QSO, for review.
        let mut same_in_file: Option<String> = None;
        let mut repeat_of: Option<String> = None;
        if let Some(earlier) = seen.get(&base_id) {
            match earlier
                .iter()
                .find(|&&i| !c.conflicts_with(&p.items[i].converted))
            {
                Some(&i) => same_in_file = Some(p.items[i].id.clone()),
                None => {
                    c.repeat = earlier.len();
                    repeat_of = Some(p.items[earlier[0]].id.clone());
                }
            }
        }
        let id = c.id();
        let survivor = aliases.get(&id).cloned().unwrap_or_else(|| id.clone());
        let mk = mode_key(c.mode.as_deref(), c.submode.as_deref());
        let key = match_key(
            c.station_call.as_deref(),
            c.call.as_deref(),
            c.band.as_deref(),
            &mk,
        );

        let agrees_with_earlier = same_in_file.is_some();
        let action = if let Some(first) = same_in_file {
            Action::Duplicate { of: first }
        } else if known.contains(&id) {
            Action::Duplicate { of: survivor }
        } else if let Some(first) = repeat_of {
            Action::Review {
                with: first,
                seconds: 0,
                reason: "Same time as another record in the same file, with different details"
                    .into(),
            }
        } else if let (Some(k), Some(start)) = (&key, c.start_utc) {
            let here = nearest(in_file.get(k), start).filter(|(_, d)| *d <= REVIEW_SECS);
            let there = nearest(existing.get(k), start).filter(|(_, d)| *d <= REVIEW_SECS);
            if let Some((n, d)) = here {
                Action::Review {
                    with: n.id.clone(),
                    seconds: d,
                    reason: "Close to another record in the same file".into(),
                }
            } else if let Some((n, d)) = there {
                if d <= AUTO_MERGE_SECS && !parks_differ(n.park.as_deref(), c.park.as_deref()) {
                    Action::Merge {
                        with: n.id.clone(),
                        seconds: d,
                    }
                } else {
                    let reason = if d <= AUTO_MERGE_SECS {
                        "Close to a QSO in the log, but a different park"
                    } else {
                        "Close to a QSO in the log"
                    };
                    Action::Review {
                        with: n.id.clone(),
                        seconds: d,
                        reason: reason.into(),
                    }
                }
            } else {
                Action::New
            }
        } else {
            Action::New
        };

        // The same QSO with a different park: the log keeps its park and the
        // file's stays in the original record. Say so.
        if let (false, Action::Duplicate { of }) = (earlier, &action) {
            let theirs = parks.get(of).map(String::as_str);
            if parks_differ(theirs, c.park.as_deref()) {
                p.problems.push((
                    Some(index + 1),
                    format!(
                        "Same QSO as one in the log, but park {} instead of {}; \
                         the log keeps {}",
                        c.park.as_deref().unwrap_or(""),
                        theirs.unwrap_or(""),
                        theirs.unwrap_or("")
                    ),
                ));
            }
        }

        // Remember this record for the rest of the file.
        // Later repeats compare against every distinct version of this QSO.
        if !agrees_with_earlier {
            seen.entry(base_id.clone()).or_default().push(p.items.len());
        }
        if !matches!(action, Action::Duplicate { .. }) {
            if let Some(pk) = &c.park {
                parks.insert(id.clone(), pk.clone());
            }
            if let (Some(k), Some(start)) = (key, c.start_utc) {
                in_file.entry(k).or_default().push(Near {
                    start,
                    id: id.clone(),
                    park: c.park.clone(),
                });
            }
        } else if earlier && !agrees_with_earlier {
            // Read on an earlier pass, so already in the log; it is still an
            // earlier record in this file.
            if let (Some(k), Some(start), Action::Duplicate { of }) = (key, c.start_utc, &action) {
                in_file.entry(k).or_default().push(Near {
                    start,
                    id: of.clone(),
                    park: c.park.clone(),
                });
            }
        }

        read_before.push(earlier);
        if earlier {
            p.items.push(Planned {
                index,
                id,
                action,
                converted: c,
            });
            continue;
        }
        match &action {
            Action::New => p.new += 1,
            Action::Duplicate { .. } => p.duplicates += 1,
            Action::Merge { .. } => p.merges += 1,
            Action::Review { .. } => p.reviews += 1,
        }
        p.items.push(Planned {
            index,
            id,
            action,
            converted: c,
        });
    }

    let mut flags = read_before.into_iter();
    p.items.retain(|_| !flags.next().unwrap_or(false));

    for s in SERVICES {
        let adds = p.items.iter().filter(|i| {
            matches!(
                i.action,
                Action::New | Action::Merge { .. } | Action::Review { .. }
            )
        });
        let sent = adds
            .clone()
            .filter(|i| i.converted.already_sent.contains(&s))
            .count();
        let would = p
            .items
            .iter()
            .filter(|i| matches!(i.action, Action::New))
            .filter(|i| !i.converted.already_sent.contains(&s))
            .count();
        p.uploads_if_checked.push((s, would));
        p.already_sent.push((s, sent));
    }
    Ok(p)
}

/// Upload rows for a QSO entering the log.
fn upload_rows(c: &Converted, upload: bool, review: bool) -> Vec<(Service, UploadStatus)> {
    SERVICES
        .into_iter()
        .map(|s| {
            let st = if c.already_sent.contains(&s) {
                UploadStatus::Sent
            } else if upload && !review {
                UploadStatus::Pending
            } else {
                UploadStatus::Held
            };
            (s, st)
        })
        .collect()
}

/// Reads and imports an ADIF file's bytes.
pub async fn import(log: &Log, bytes: &[u8], opts: &ImportOptions) -> Result<ImportResult> {
    let file = adif::parse(bytes);
    import_parsed(log, bytes, &file, opts).await
}

/// Imports an already-parsed file. `bytes` must be what `file` was read from.
pub async fn import_parsed(
    log: &Log,
    bytes: &[u8],
    file: &AdifFile,
    opts: &ImportOptions,
) -> Result<ImportResult> {
    let _one_at_a_time = log.lock_imports().await;
    let p = plan(log, file, opts).await?;
    if p.missing_station_call > 0 {
        return Err(StoreError::Invalid(format!(
            "{} records have no station call; choose one for the file",
            p.missing_station_call
        )));
    }
    let encoding = match file.encoding {
        Encoding::Utf8 => "utf-8",
        Encoding::Windows1252 => "windows-1252",
    };
    let batch_id = uuid::Uuid::new_v4().to_string();
    let session = log.new_session(None, p.program.as_deref()).await?;
    let src = opts.source_file.as_deref();

    let mut new_qsos = Vec::new();
    for it in &p.items {
        let review = matches!(it.action, Action::Review { .. });
        if matches!(it.action, Action::Duplicate { .. }) {
            continue;
        }
        let mut values = it.converted.values.clone();
        values.push(("session_id".into(), session.clone()));
        new_qsos.push(NewQso {
            id: it.id.clone(),
            values,
            origin: Some((
                bytes[file.records[it.index].span.clone()].to_vec(),
                encoding,
            )),
            uploads: upload_rows(&it.converted, opts.upload, review),
            held_for_review: review && opts.upload,
        });
    }
    log.insert_new_qsos(&new_qsos, Source::Import, Some(&batch_id), src)
        .await?;
    let recent: Vec<&str> = new_qsos
        .iter()
        .filter(|q| {
            q.values
                .iter()
                .find(|(k, _)| k == "start_utc")
                .is_some_and(|(_, v)| crate::lookup::is_recent(v))
        })
        .map(|q| q.id.as_str())
        .collect();
    log.queue_lookups(&recent, false).await?;

    let mut r = ImportResult {
        batch_id: batch_id.clone(),
        ..Default::default()
    };
    for it in &p.items {
        match &it.action {
            Action::New => r.added += 1,
            Action::Merge { with, .. } => {
                log.merge(with, &it.id).await?;
                r.merged += 1;
            }
            Action::Review {
                with,
                seconds,
                reason,
            } => {
                log.add_review(
                    &it.id,
                    with,
                    reason,
                    Some(*seconds),
                    Some(&batch_id),
                    opts.upload,
                )
                .await?;
                r.added += 1;
                r.reviews += 1;
            }
            Action::Duplicate { of } => {
                let of = log.resolve_id(of).await?;
                let vals: Vec<(&str, &str)> = it
                    .converted
                    .values
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                r.fields_filled += log.fill_from_import(&of, &vals).await?.len();
                let raw = &bytes[file.records[it.index].span.clone()];
                log.add_origin_once(&of, Some(&batch_id), src, raw, encoding)
                    .await?;
                r.duplicates += 1;
            }
        }
    }
    log.record_batch(
        &batch_id,
        src,
        &session,
        opts.upload,
        r.added as i64,
        (r.duplicates + r.merged) as i64,
        r.reviews as i64,
        p.problems.iter().filter(|x| x.0.is_some()).count() as i64,
    )
    .await?;
    Ok(r)
}

/// Normalizations across a file, counted.
pub fn count_normalizations(items: &[Planned]) -> Vec<(Normalization, usize)> {
    let mut m: HashMap<Normalization, usize> = HashMap::new();
    for i in items {
        for n in &i.converted.normalizations {
            *m.entry(*n).or_default() += 1;
        }
    }
    let mut v: Vec<_> = m.into_iter().collect();
    v.sort();
    v
}
