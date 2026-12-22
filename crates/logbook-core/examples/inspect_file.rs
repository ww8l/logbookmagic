//! Developer aid: field-name counts and same-ID pairs in an ADIF file.
//! cargo run --release -p logbook-core --example inspect_file -- file.adi [pairs]
use logbook_core::adif::parse;
use logbook_core::import::convert::convert;
use std::collections::{BTreeMap, HashMap};

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let show: usize = std::env::args()
        .nth(2)
        .and_then(|a| a.parse().ok())
        .unwrap_or(0);
    let bytes = std::fs::read(&path).unwrap();
    let f = parse(&bytes);
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    for r in &f.records {
        for x in &r.fields {
            *names.entry(x.name.clone()).or_default() += 1;
        }
    }
    println!("{} records; field names:", f.records.len());
    for (n, c) in &names {
        println!("  {c:>7} {n}");
    }
    let mut first: HashMap<String, usize> = HashMap::new();
    let mut shown = 0;
    for (i, r) in f.records.iter().enumerate() {
        let mut c = convert(r);
        c.supply_station_call("WW8L");
        let id = c.id();
        if let Some(&j) = first.get(&id) {
            if shown < show {
                shown += 1;
                println!("\n== record {} vs {}", j + 1, i + 1);
                let a = &f.records[j];
                for x in &r.fields {
                    let other = a.get(&x.name);
                    if other != Some(x.value.as_str()) {
                        println!("  {:<22} {:?} | {:?}", x.name, other, x.value);
                    }
                }
                for x in &a.fields {
                    if r.get(&x.name).is_none() {
                        println!("  {:<22} {:?} | (none)", x.name, x.value);
                    }
                }
            }
        } else {
            first.insert(id, i);
        }
    }
}
