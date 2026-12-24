//! The lossless check (DESIGN.md section 5): import a file into an empty log,
//! export, import that into another empty log, export again, and compare
//! every record with the original. It never touches the real log: both logs
//! live in memory and the file is only read.

use crate::adif::{self, Encoding};
use crate::export::export_log;
use crate::import::convert::{convert, Normalization, ID_FIELD};
use crate::import::{self, count_normalizations, ImportOptions, SUGGESTED_STATION_CALL};
use crate::store::fields::{column, Column};
use crate::store::{Log, Result};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Something in the original file that didn't come back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss {
    /// Record number in the file, from 1.
    pub record: usize,
    pub call: Option<String>,
    /// ADIF field name (or names, for times).
    pub field: String,
    pub original: String,
    /// What came back instead, if anything.
    pub got: Option<String>,
}

/// The check's findings.
#[derive(Debug, Clone, Default)]
pub struct LosslessReport {
    pub records: usize,
    /// QSOs in the round-tripped log.
    pub qsos_after: usize,
    /// Whole records that didn't come back.
    pub missing_records: Vec<(usize, Option<String>)>,
    /// Fields that didn't come back, or came back different.
    pub lost: Vec<Loss>,
    /// Allowed tidy-ups, with how many records each touched.
    pub normalized: Vec<(Normalization, usize)>,
    /// Problems the reader worked around (data kept).
    pub problems: Vec<(Option<usize>, String)>,
    /// Records the import put on the review list.
    pub reviews: usize,
    /// Records with the same ID as an earlier one in the file.
    pub same_id_records: usize,
    pub unfinished_record: bool,
    pub encoding: Option<Encoding>,
    pub took: Duration,
}

impl LosslessReport {
    pub fn passed(&self) -> bool {
        self.missing_records.is_empty() && self.lost.is_empty()
    }

    /// A plain-text report.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let verdict = if self.passed() {
            "PASSED: nothing lost"
        } else {
            "FAILED: something was lost"
        };
        s.push_str(&format!("Lossless check {verdict}\n\n"));
        s.push_str(&format!("Records in file:        {}\n", self.records));
        s.push_str(&format!("QSOs after round trip:  {}\n", self.qsos_after));
        if self.same_id_records > 0 {
            s.push_str(&format!(
                "Repeated records:       {} (same QSO twice in the file; merged)\n",
                self.same_id_records
            ));
        }
        if self.reviews > 0 {
            s.push_str(&format!(
                "Close pairs for review: {} (both kept)\n",
                self.reviews
            ));
        }
        if self.encoding == Some(Encoding::Windows1252) {
            s.push_str("Text encoding:          Windows-1252 (not UTF-8)\n");
        }
        if self.unfinished_record {
            s.push_str("The file ends partway through a record, which was not read.\n");
        }
        s.push_str(&format!("Time:                   {:.1?}\n", self.took));

        if !self.missing_records.is_empty() {
            s.push_str(&format!(
                "\nMissing records ({}):\n",
                self.missing_records.len()
            ));
            for (n, call) in &self.missing_records {
                s.push_str(&format!("  record {n} {}\n", call.as_deref().unwrap_or("")));
            }
        }
        if !self.lost.is_empty() {
            s.push_str(&format!(
                "\nLost or changed fields ({}):\n",
                self.lost.len()
            ));
            for l in &self.lost {
                s.push_str(&format!(
                    "  record {} {}: {} was {:?}, now {}\n",
                    l.record,
                    l.call.as_deref().unwrap_or(""),
                    l.field,
                    l.original,
                    l.got
                        .as_ref()
                        .map(|g| format!("{g:?}"))
                        .unwrap_or_else(|| "missing".into())
                ));
            }
        }
        if !self.normalized.is_empty() {
            s.push_str("\nAllowed tidy-ups (records affected):\n");
            for (n, c) in &self.normalized {
                s.push_str(&format!("  {:>7}  {}\n", c, n.describe()));
            }
        }
        if !self.problems.is_empty() {
            s.push_str(&format!(
                "\nProblems worked around, data kept ({}):\n",
                self.problems.len()
            ));
            for (n, p) in self.problems.iter().take(200) {
                match n {
                    Some(n) => s.push_str(&format!("  record {n}: {p}\n")),
                    None => s.push_str(&format!("  file: {p}\n")),
                }
            }
            if self.problems.len() > 200 {
                s.push_str(&format!("  ...and {} more\n", self.problems.len() - 200));
            }
        }
        s
    }
}

/// The ADIF name to show for a field key.
fn adif_name(key: &str) -> String {
    match key {
        "start_utc" => "QSO_DATE/TIME_ON".into(),
        "end_utc" => "QSO_DATE_OFF/TIME_OFF".into(),
        _ => match column(key) {
            Some(Column { adif: Some(a), .. }) => a.to_string(),
            _ => key.to_string(),
        },
    }
}

/// Runs the lossless check on a file's bytes.
pub async fn check(bytes: &[u8]) -> Result<LosslessReport> {
    let started = Instant::now();
    let original = adif::parse(bytes);
    let opts = ImportOptions {
        upload: false,
        station_call: Some(SUGGESTED_STATION_CALL.into()),
        source_file: None,
        ..Default::default()
    };

    // Round trip: file → log 1 → ADIF → log 2 → ADIF.
    let log1 = Log::open_in_memory().await?;
    let plan = import::plan(&log1, &original, &opts).await?;
    import::import_parsed(&log1, bytes, &original, &opts).await?;
    let text1 = export_log(&log1).await?;
    let log2 = Log::open_in_memory().await?;
    import::import(&log2, text1.as_bytes(), &opts).await?;
    let text2 = export_log(&log2).await?;
    let back = adif::parse(text2.as_bytes());

    let mut by_id: HashMap<String, usize> = HashMap::new();
    for (i, r) in back.records.iter().enumerate() {
        if let Some(id) = r.get(ID_FIELD) {
            by_id.insert(id.to_string(), i);
        }
    }

    let mut report = LosslessReport {
        records: original.records.len(),
        qsos_after: back.records.len(),
        normalized: count_normalizations(&plan.items),
        problems: plan.problems.clone(),
        reviews: plan.reviews,
        same_id_records: plan.duplicates,
        unfinished_record: plan.unfinished_record,
        encoding: Some(original.encoding),
        ..Default::default()
    };

    for item in &plan.items {
        let n = item.index + 1;
        let orig = &original.records[item.index];
        let call = orig.get("CALL").map(str::to_string);
        // A duplicate belongs to the QSO it duplicates, which may be a later
        // version of the same contact rather than the first.
        let target = match &item.action {
            import::Action::Duplicate { of } => of,
            _ => &item.id,
        };
        let survivor = log1.resolve_id(target).await?;
        let Some(&bi) = by_id.get(&survivor) else {
            report.missing_records.push((n, call));
            continue;
        };
        let mut want = item.converted.clone();
        if want.station_call.is_none() {
            want.supply_station_call(SUGGESTED_STATION_CALL);
        }
        let got = convert(&back.records[bi]);
        let got_map: HashMap<&str, &str> = got
            .values
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        for (k, v) in &want.values {
            match got_map.get(k.as_str()) {
                Some(g) if *g == v => {}
                g => report.lost.push(Loss {
                    record: n,
                    call: call.clone(),
                    field: adif_name(k),
                    original: v.clone(),
                    got: g.map(|s| s.to_string()),
                }),
            }
        }
        // A repeated field: only the first value has a place in the log.
        let mut seen: Vec<&str> = Vec::new();
        for f in &orig.fields {
            if f.value.is_empty() {
                continue;
            }
            if seen.contains(&f.name.as_str()) {
                report.lost.push(Loss {
                    record: n,
                    call: call.clone(),
                    field: f.name.clone(),
                    original: f.value.clone(),
                    got: None,
                });
            }
            seen.push(&f.name);
        }
        // The app's own ID must come back.
        if let Some(id) = &item.converted.app_id {
            if back.records[bi].get(ID_FIELD) != Some(id.as_str()) && survivor == *id {
                report.lost.push(Loss {
                    record: n,
                    call: call.clone(),
                    field: ID_FIELD.into(),
                    original: id.clone(),
                    got: back.records[bi].get(ID_FIELD).map(str::to_string),
                });
            }
        }
    }
    report.took = started.elapsed();
    Ok(report)
}
