#![doc = "Bounded CSV statement reading shared by statement-file sources."]
use crate::Cause;
use csv::{ReaderBuilder, StringRecord};

#[doc = r" Byte, row, column and field bounds shared by the CSV statement decoders."]
#[derive(Clone, Copy, Debug)]
pub(crate) struct CsvBounds {
    pub bytes: usize,
    pub columns: usize,
    pub field_bytes: usize,
}

#[doc = r" Whole-file failure shared by the CSV statement decoders."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CsvFault {
    #[doc = r" The input is invalid UTF-8 or malformed CSV."]
    Syntax(Cause),
    #[doc = r" A caller-selected bound was exceeded."]
    Limit(&'static str, Cause),
}

#[doc = r" One data record with the byte range it was parsed from."]
pub(crate) struct CsvRecord {
    pub row_number: u64,
    pub record: StringRecord,
    pub byte_start: u64,
    pub byte_end: u64,
}

#[doc = r" Headers, data records and the byte length of one CSV file."]
pub(crate) struct CsvDocument {
    pub headers: StringRecord,
    pub records: Vec<CsvRecord>,
    pub byte_length: u64,
}

#[doc = r" Rejects input above the byte bound before any parsing."]
pub(crate) const fn check_bytes(bytes: &[u8], bounds: &CsvBounds) -> Result<(), CsvFault> {
    if bytes.len() > bounds.bytes {
        return Err(CsvFault::Limit("bytes", Cause::Rejected));
    }
    Ok(())
}

#[doc = r" Reads one bounded CSV file; `check_headers` validates the header row before any data record is read."]
pub(crate) fn read_csv<E: From<CsvFault>>(
    bytes: &[u8],
    bounds: &CsvBounds,
    check_headers: impl FnOnce(&StringRecord) -> Result<(), E>,
) -> Result<CsvDocument, E> {
    std::str::from_utf8(bytes).map_err(|error| CsvFault::Syntax(Cause::from(error)))?;
    validate_quotes(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?;

    let mut reader = ReaderBuilder::new().flexible(true).from_reader(bytes);
    let headers = reader
        .headers()
        .map_err(|error| CsvFault::Syntax(Cause::from(error)))?
        .clone();
    check_record_bounds(&headers, bounds)?;
    check_headers(&headers)?;

    let mut records = Vec::new();
    let mut record = StringRecord::new();
    while reader
        .read_record(&mut record)
        .map_err(|error| CsvFault::Syntax(Cause::from(error)))?
    {
        check_record_bounds(&record, bounds)?;
        let byte_start = record
            .position()
            .ok_or(CsvFault::Syntax(Cause::Rejected))?
            .byte();
        let byte_end = reader.position().byte();
        let row_number = u64::try_from(records.len())
            .map_err(|error| CsvFault::Limit("rows", Cause::from(error)))?
            .checked_add(1)
            .ok_or(CsvFault::Limit("rows", Cause::Rejected))?;
        records.push(CsvRecord {
            row_number,
            record: record.clone(),
            byte_start,
            byte_end,
        });
    }
    Ok(CsvDocument {
        headers,
        records,
        byte_length: u64::try_from(bytes.len())
            .map_err(|error| CsvFault::Limit("bytes", Cause::from(error)))?,
    })
}

fn check_record_bounds(record: &StringRecord, bounds: &CsvBounds) -> Result<(), CsvFault> {
    if record.len() > bounds.columns {
        return Err(CsvFault::Limit("columns", Cause::Rejected));
    }
    if record.iter().any(|field| field.len() > bounds.field_bytes) {
        return Err(CsvFault::Limit("field bytes", Cause::Rejected));
    }
    Ok(())
}

#[doc = r" The csv crate intentionally tolerates malformed quotes; reject them before interpreting fields."]
fn validate_quotes(bytes: &[u8]) -> Result<(), CsvFault> {
    enum State {
        Start,
        Plain,
        Quoted,
        EndQuote,
    }
    let mut state = State::Start;
    for byte in bytes {
        state = match (&state, byte) {
            (State::Quoted, b'"') => State::EndQuote,
            (State::Start | State::EndQuote, b'"') | (State::Quoted, _) => State::Quoted,
            (_, b',' | b'\r' | b'\n') => State::Start,
            (State::EndQuote, _) | (State::Plain, b'"') => {
                return Err(CsvFault::Syntax(Cause::Rejected));
            }
            _ => State::Plain,
        };
    }
    if matches!(state, State::Quoted) {
        return Err(CsvFault::Syntax(Cause::Rejected));
    }
    Ok(())
}
