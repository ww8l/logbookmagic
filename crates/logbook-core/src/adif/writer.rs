//! Writes ADIF `.adi` text.
//!
//! Output is UTF-8. Field lengths count characters, as the ADIF specification
//! describes; the reader accepts either.

use super::reader::Field;

/// The ADIF version written in headers.
pub const ADIF_VERSION: &str = "3.1.5";

/// The program ID written in headers.
pub const PROGRAM_ID: &str = "WW8L Logbook Magic";

/// Appends one field, `<NAME:LEN>value` or `<NAME:LEN:T>value`.
pub fn write_field(out: &mut String, field: &Field) {
    let len = field.value.chars().count();
    out.push('<');
    out.push_str(&field.name);
    out.push(':');
    out.push_str(&len.to_string());
    if let Some(t) = field.type_code {
        out.push(':');
        out.push(t);
    }
    out.push('>');
    out.push_str(&field.value);
}

/// Writes a header: a line of text, then the given fields, then `<EOH>`.
///
/// `ADIF_VER` and `PROGRAMID` are added first unless `fields` already has
/// them. `fields` may carry `USERDEFn` definitions and `CREATED_TIMESTAMP`.
pub fn write_header(out: &mut String, fields: &[Field], program_version: &str) {
    out.push_str("ADIF export from ");
    out.push_str(PROGRAM_ID);
    out.push('\n');
    let has = |n: &str| fields.iter().any(|f| f.name.eq_ignore_ascii_case(n));
    let mut standard = Vec::new();
    if !has("ADIF_VER") {
        standard.push(Field::new("ADIF_VER", ADIF_VERSION));
    }
    if !has("PROGRAMID") {
        standard.push(Field::new("PROGRAMID", PROGRAM_ID));
    }
    if !has("PROGRAMVERSION") && !program_version.is_empty() {
        standard.push(Field::new("PROGRAMVERSION", program_version));
    }
    for f in standard.iter().chain(fields) {
        write_field(out, f);
        out.push('\n');
    }
    out.push_str("<EOH>\n\n");
}

/// Writes one record: its fields separated by spaces, then `<EOR>`.
pub fn write_record<'a>(out: &mut String, fields: impl IntoIterator<Item = &'a Field>) {
    for f in fields {
        write_field(out, f);
        out.push(' ');
    }
    out.push_str("<EOR>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adif::reader::parse;

    #[test]
    fn lengths_count_characters() {
        let mut s = String::new();
        write_field(&mut s, &Field::new("NAME", "José"));
        assert_eq!(s, "<NAME:4>José");
    }

    #[test]
    fn type_code_written() {
        let mut s = String::new();
        let mut f = Field::new("freq", "14.074");
        f.type_code = Some('N');
        write_field(&mut s, &f);
        assert_eq!(s, "<FREQ:6:N>14.074");
    }

    #[test]
    fn header_and_record_read_back() {
        let mut s = String::new();
        write_header(&mut s, &[Field::new("USERDEF1", "SWEATER")], "0.1.0");
        write_record(
            &mut s,
            &[Field::new("CALL", "W1AW"), Field::new("NAME", "Zoë")],
        );
        let f = parse(s.as_bytes());
        assert!(f.header.had_eoh);
        let names: Vec<_> = f.header.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            ["ADIF_VER", "PROGRAMID", "PROGRAMVERSION", "USERDEF1"]
        );
        assert_eq!(f.records.len(), 1);
        assert_eq!(f.records[0].get("NAME"), Some("Zoë"));
        assert_eq!(f.all_issues().count(), 1, "only the characters-length note");
    }
}
