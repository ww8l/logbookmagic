//! A forgiving reader for ADIF `.adi` files, written from the public ADIF
//! specification.
//!
//! It never drops data silently. Anything it had to guess at is reported as an
//! [`Issue`] on the record or the file, and every record keeps the byte range
//! it came from so the original text can be stored untouched.

use std::ops::Range;

/// One ADIF field: `<NAME:LEN:T>value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Field name in upper case. ADIF names are case-insensitive.
    pub name: String,
    pub value: String,
    /// The optional data-type letter, such as `N` in `<FREQ:6:N>`, in upper case.
    pub type_code: Option<char>,
}

impl Field {
    pub fn new(name: &str, value: &str) -> Self {
        Field {
            name: name.to_ascii_uppercase(),
            value: value.to_string(),
            type_code: None,
        }
    }
}

/// What kind of problem the reader worked around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    /// The length in a tag didn't fit the data. The value was recovered.
    LengthMismatch,
    /// The length counted characters, not bytes (or the other way round).
    /// Not an error, but worth knowing about the file.
    LengthInCharacters,
    /// The same field appears twice in one record. Both are kept.
    DuplicateField,
    /// A second `<EOH>`, or `<EOH>` after the first record. Ignored.
    StrayEoh,
    /// The file ends partway through a record (no `<EOR>`).
    UnfinishedRecord,
}

/// A problem the reader worked around.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub kind: IssueKind,
    /// Byte offset in the file where it was found.
    pub offset: usize,
    pub message: String,
}

/// One record: the fields between two `<EOR>` tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub fields: Vec<Field>,
    /// Bytes of the file this record came from, from its first tag through
    /// its `<EOR>`.
    pub span: Range<usize>,
    pub issues: Vec<Issue>,
}

impl Record {
    /// The value of the first field with this name (any letter case).
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(name))
            .map(|f| f.value.as_str())
    }
}

/// The file header.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Header {
    /// Free text before the first tag.
    pub preamble: String,
    /// Header fields such as `ADIF_VER`, `PROGRAMID` and `USERDEF1`.
    pub fields: Vec<Field>,
    /// True if the header ended with `<EOH>`.
    pub had_eoh: bool,
}

/// How the file's text was decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    /// Not valid UTF-8, so read as Windows-1252 (which covers Latin-1).
    Windows1252,
}

/// Everything read from one file.
#[derive(Debug, Clone)]
pub struct AdifFile {
    pub header: Header,
    /// Complete records, each ended by `<EOR>`.
    pub records: Vec<Record>,
    /// Fields after the last `<EOR>`, if any. Never imported; a watched file
    /// may still be being written.
    pub unfinished: Option<Record>,
    /// Byte offset just after the last `<EOR>` (or the header, or the BOM).
    /// A watched folder resumes from here.
    pub complete_until: usize,
    pub encoding: Encoding,
    pub had_bom: bool,
    /// Problems not tied to a single record.
    pub issues: Vec<Issue>,
}

impl AdifFile {
    /// Every issue in the file, its records and its unfinished tail.
    pub fn all_issues(&self) -> impl Iterator<Item = &Issue> {
        self.issues
            .iter()
            .chain(self.records.iter().flat_map(|r| r.issues.iter()))
            .chain(self.unfinished.iter().flat_map(|r| r.issues.iter()))
    }
}

/// Fields that belong in the header. When a file has no `<EOH>`, these are
/// moved out of the first record into the header.
const HEADER_ONLY: &[&str] = &[
    "ADIF_VER",
    "PROGRAMID",
    "PROGRAMVERSION",
    "CREATED_TIMESTAMP",
];

fn is_header_only(name: &str) -> bool {
    HEADER_ONLY.contains(&name)
        || (name.starts_with("USERDEF") && name[7..].bytes().all(|b| b.is_ascii_digit()))
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tag {
    Eoh,
    Eor,
    Field {
        name: String,
        len: usize,
        type_code: Option<char>,
    },
}

/// Longest tag we look for. ADIF names are short; this bounds the scan.
const MAX_TAG: usize = 200;

/// Tries to read a tag starting at `bytes[i] == b'<'`. Returns the tag and the
/// offset just past its `>`.
fn parse_tag(bytes: &[u8], i: usize) -> Option<(Tag, usize)> {
    debug_assert_eq!(bytes[i], b'<');
    let limit = (i + MAX_TAG).min(bytes.len());
    let close = bytes[i + 1..limit].iter().position(|&b| b == b'>')? + i + 1;
    let inner = &bytes[i + 1..close];
    if inner.contains(&b'<') {
        return None;
    }
    let inner = std::str::from_utf8(inner).ok()?;
    let end = close + 1;
    let mut parts = inner.split(':');
    let name = parts.next()?;
    let len = parts.next();
    let type_part = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let Some(len) = len else {
        return if name.eq_ignore_ascii_case("EOR") {
            Some((Tag::Eor, end))
        } else if name.eq_ignore_ascii_case("EOH") {
            Some((Tag::Eoh, end))
        } else {
            None
        };
    };
    if !valid_name(name) {
        return None;
    }
    let len = len.trim();
    if len.is_empty() || len.len() > 9 || !len.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let len: usize = len.parse().ok()?;
    let type_code = match type_part.map(str::trim) {
        None | Some("") => None,
        Some(t) => {
            let mut cs = t.chars();
            let c = cs.next()?;
            if cs.next().is_some() || !c.is_ascii_alphabetic() {
                return None;
            }
            Some(c.to_ascii_uppercase())
        }
    };
    Some((
        Tag::Field {
            name: name.to_ascii_uppercase(),
            len,
            type_code,
        },
        end,
    ))
}

/// ADIF field names: no angle brackets, commas, colons or braces, and no
/// leading or trailing space. User-defined names may contain inner spaces.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        && !name.bytes().any(|b| matches!(b, b',' | b'{' | b'}'))
}

/// Finds the next valid tag at or after `from`.
fn next_tag(bytes: &[u8], from: usize) -> Option<(usize, Tag, usize)> {
    let mut i = from;
    while i < bytes.len() {
        let at = i + bytes[i..].iter().position(|&b| b == b'<')?;
        if let Some((tag, end)) = parse_tag(bytes, at) {
            return Some((at, tag, end));
        }
        i = at + 1;
    }
    None
}

/// Byte length of the first `n` UTF-8 characters of `bytes`, or `None` if
/// the text runs out first.
fn utf8_char_len(bytes: &[u8], n: usize) -> Option<usize> {
    let mut count = 0;
    let mut i = 0;
    while count < n {
        let b = *bytes.get(i)?;
        let w = match b {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => 1,
        };
        i += w;
        count += 1;
    }
    (i <= bytes.len()).then_some(i)
}

/// Decodes bytes as text.
fn decode(bytes: &[u8], enc: Encoding) -> String {
    match enc {
        Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Encoding::Windows1252 => bytes.iter().map(|&b| cp1252(b)).collect(),
    }
}

fn cp1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// How a value's length was settled.
enum Fit {
    Exact,
    Characters,
    Recovered,
}

/// Decides where a value that starts at `start` ends, given the declared
/// length. A length fits when only whitespace lies between the value's end
/// and the next tag, and the value holds no tag of its own.
fn fit_value(bytes: &[u8], start: usize, len: usize, enc: Encoding) -> (usize, Fit) {
    let rest = &bytes[start..];
    let fits = |n: usize| -> bool {
        if n > rest.len() {
            return false;
        }
        if enc == Encoding::Utf8 && std::str::from_utf8(&rest[..n]).is_err() {
            return false;
        }
        // The value must not swallow a tag...
        if next_tag(&rest[..n], 0).is_some() {
            return false;
        }
        // ...and only whitespace may follow it before the next tag.
        let after = &rest[n..];
        let gap_end = next_tag(after, 0)
            .map(|(at, _, _)| at)
            .unwrap_or(after.len());
        after[..gap_end].iter().all(|b| b.is_ascii_whitespace())
    };

    if fits(len) {
        return (start + len, Fit::Exact);
    }
    if enc == Encoding::Utf8 {
        if let Some(n) = utf8_char_len(rest, len) {
            if n != len && fits(n) {
                return (start + n, Fit::Characters);
            }
        }
    }
    // Neither fits. A value cut off by the end of the file is simply short:
    // keep what there is.
    if len > rest.len() && next_tag(rest, 0).is_none() {
        return (bytes.len(), Fit::Exact);
    }
    // Run to the next valid tag, trimming trailing whitespace.
    let stop = next_tag(rest, 0).map(|(at, _, _)| at).unwrap_or(rest.len());
    let mut end = stop;
    while end > 0 && rest[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    (start + end, Fit::Recovered)
}

/// Reads an ADIF `.adi` file.
pub fn parse(bytes: &[u8]) -> AdifFile {
    let had_bom = bytes.starts_with(BOM);
    let body_start = if had_bom { BOM.len() } else { 0 };
    // A file still being written can end partway through a character; that
    // doesn't make it Windows-1252.
    let encoding = match std::str::from_utf8(&bytes[body_start..]) {
        Ok(_) => Encoding::Utf8,
        Err(e) if e.error_len().is_none() => Encoding::Utf8,
        Err(_) => Encoding::Windows1252,
    };

    let mut header = Header::default();
    let mut records = Vec::new();
    let mut file_issues = Vec::new();
    let mut complete_until = body_start;

    // The current run of fields, which becomes the header or a record.
    let mut fields: Vec<Field> = Vec::new();
    let mut issues: Vec<Issue> = Vec::new();
    let mut rec_start: Option<usize> = None;
    let mut in_header = true;
    let mut chars_lengths_noted = false;

    let mut pos = body_start;
    if let Some((first, _, _)) = next_tag(bytes, pos) {
        header.preamble = decode(&bytes[pos..first], encoding);
    }

    while let Some((at, tag, end)) = next_tag(bytes, pos) {
        match tag {
            Tag::Eoh => {
                if in_header {
                    header.fields = std::mem::take(&mut fields);
                    header.had_eoh = true;
                    file_issues.append(&mut issues);
                    in_header = false;
                    complete_until = end;
                } else {
                    file_issues.push(Issue {
                        kind: IssueKind::StrayEoh,
                        offset: at,
                        message: "An extra <EOH> was ignored".into(),
                    });
                }
                rec_start = None;
                pos = end;
            }
            Tag::Eor => {
                if in_header {
                    // No <EOH>: header fields, if any, sit in the first record.
                    in_header = false;
                    let (h, r): (Vec<_>, Vec<_>) =
                        fields.drain(..).partition(|f| is_header_only(&f.name));
                    header.fields = h;
                    fields = r;
                }
                if !fields.is_empty() {
                    records.push(Record {
                        fields: std::mem::take(&mut fields),
                        span: rec_start.unwrap_or(at)..end,
                        issues: std::mem::take(&mut issues),
                    });
                } else {
                    // An empty record: nothing to keep, but keep its issues.
                    file_issues.append(&mut issues);
                }
                rec_start = None;
                complete_until = end;
                pos = end;
            }
            Tag::Field {
                name,
                len,
                type_code,
            } => {
                if rec_start.is_none() && !in_header {
                    rec_start = Some(at);
                }
                if rec_start.is_none() && in_header {
                    // Might be a record if no <EOH> turns up.
                    rec_start = Some(at);
                }
                let (vend, fit) = fit_value(bytes, end, len, encoding);
                let value = decode(&bytes[end..vend], encoding);
                match fit {
                    Fit::Exact => {}
                    Fit::Characters => {
                        if !chars_lengths_noted {
                            chars_lengths_noted = true;
                            file_issues.push(Issue {
                                kind: IssueKind::LengthInCharacters,
                                offset: at,
                                message: "Field lengths count characters, not bytes".into(),
                            });
                        }
                    }
                    Fit::Recovered => issues.push(Issue {
                        kind: IssueKind::LengthMismatch,
                        offset: at,
                        message: format!(
                            "{name} says {len} but the value is {} bytes; read up to the next tag",
                            vend - end
                        ),
                    }),
                }
                if fields.iter().any(|f| f.name == name) {
                    issues.push(Issue {
                        kind: IssueKind::DuplicateField,
                        offset: at,
                        message: format!("{name} appears more than once; all values kept"),
                    });
                }
                fields.push(Field {
                    name,
                    value,
                    type_code,
                });
                pos = vend;
            }
        }
    }

    let unfinished = if fields.is_empty() {
        None
    } else {
        // Fields after the last <EOR>. If there was never an <EOR> nor an
        // <EOH>, header fields are still header fields.
        if in_header {
            let (h, r): (Vec<_>, Vec<_>) = fields.drain(..).partition(|f| is_header_only(&f.name));
            header.fields = h;
            fields = r;
        }
        if fields.is_empty() {
            None
        } else {
            let start = rec_start.unwrap_or(complete_until);
            issues.push(Issue {
                kind: IssueKind::UnfinishedRecord,
                offset: start,
                message: "The file ends before this record's <EOR>".into(),
            });
            Some(Record {
                fields,
                span: start..bytes.len(),
                issues,
            })
        }
    };

    AdifFile {
        header,
        records,
        unfinished,
        complete_until,
        encoding,
        had_bom,
        issues: file_issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Record {
        let f = parse(text.as_bytes());
        assert_eq!(f.records.len(), 1, "{:?}", f.records);
        f.records.into_iter().next().unwrap()
    }

    #[test]
    fn simple_record() {
        let r = one("<CALL:4>W1AW <BAND:3>20m <EOR>");
        assert_eq!(r.get("call"), Some("W1AW"));
        assert_eq!(r.get("BAND"), Some("20m"));
        assert!(r.issues.is_empty());
    }

    #[test]
    fn tag_parsing() {
        let t = |s: &str| parse_tag(s.as_bytes(), 0).map(|(t, _)| t);
        assert_eq!(t("<eor>"), Some(Tag::Eor));
        assert_eq!(t("<Eoh>"), Some(Tag::Eoh));
        assert_eq!(
            t("<freq:6:n>"),
            Some(Tag::Field {
                name: "FREQ".into(),
                len: 6,
                type_code: Some('N')
            })
        );
        assert_eq!(t("<3>"), None);
        assert_eq!(t("<CALL>"), None);
        assert_eq!(t("<CALL:x>"), None);
        assert_eq!(t("<:4>"), None);
        assert_eq!(t("<CALL:4:NN>"), None);
        assert_eq!(t("< 3 is less>"), None);
    }

    #[test]
    fn value_may_hold_angle_brackets() {
        let r = one("<COMMENT:9>I <3 cats<EOR>");
        assert_eq!(r.get("COMMENT"), Some("I <3 cats"));
        assert!(r.issues.is_empty());
    }

    #[test]
    fn value_may_hold_line_breaks() {
        let r = one("<NOTES:9>line1\r\nl2<EOR>");
        assert_eq!(r.get("NOTES"), Some("line1\r\nl2"));
    }

    #[test]
    fn empty_value() {
        let r = one("<NAME:0><CALL:4>W1AW<EOR>");
        assert_eq!(r.get("NAME"), Some(""));
        assert_eq!(r.get("CALL"), Some("W1AW"));
    }

    #[test]
    fn duplicate_fields_are_kept_and_reported() {
        let r = one("<CALL:4>W1AW <CALL:4>K1AB <EOR>");
        assert_eq!(r.fields.len(), 2);
        assert_eq!(r.issues[0].kind, IssueKind::DuplicateField);
    }

    #[test]
    fn empty_file() {
        let f = parse(b"");
        assert!(f.records.is_empty() && f.unfinished.is_none());
    }
}
