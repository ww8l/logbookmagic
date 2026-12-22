//! ADIF `.adi` reading and writing, from the public ADIF specification.

pub mod enums;
pub mod reader;
pub mod synthetic;
pub mod values;
pub mod writer;

pub use enums::{band_for_freq, canonical_band, normalize_mode, ModePair};
pub use reader::{parse, AdifFile, Encoding, Field, Header, Issue, IssueKind, Record};
pub use values::{
    format_freq_mhz, parse_date, parse_freq_mhz, parse_time, Date, Frequency, TimeOfDay,
};
pub use writer::{write_field, write_header, write_record};
