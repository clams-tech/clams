#![doc = "Bounded CSV statement reading shared by statement-file sources."]
use crate::Cause;
use crate::csv_mapping::CsvDialect;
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

#[doc = r" Data records and the byte length of one CSV file."]
pub(crate) struct CsvDocument {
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

#[doc = "Compiles a header layout before reading the statement data records."]
pub(crate) fn read_csv_with_layout<E: From<CsvFault>, T>(
    bytes: &[u8],
    bounds: &CsvBounds,
    dialect: CsvDialect,
    compile_layout: impl FnOnce(&StringRecord) -> Result<T, E>,
) -> Result<(CsvDocument, T), E> {
    std::str::from_utf8(bytes).map_err(|error| CsvFault::Syntax(Cause::from(error)))?;
    let (prefix_offset, body) = skip_preamble(bytes, dialect.skip_rows)?;
    let delimiter = dialect.delimiter.byte();
    let mut builder = ReaderBuilder::new();
    builder.flexible(true).delimiter(delimiter);
    if let Some(quote) = dialect.quote.byte() {
        validate_quotes(
            body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body),
            delimiter,
            quote,
        )?;
        builder.quote(quote);
    } else {
        builder.quoting(false);
    }
    let mut reader = builder.from_reader(body);
    let headers = reader
        .headers()
        .map_err(|error| CsvFault::Syntax(Cause::from(error)))?
        .clone();
    check_record_bounds(&headers, bounds)?;
    let layout = compile_layout(&headers)?;

    let mut records = Vec::new();
    let mut record = StringRecord::new();
    while reader
        .read_record(&mut record)
        .map_err(|error| CsvFault::Syntax(Cause::from(error)))?
    {
        check_record_bounds(&record, bounds)?;
        let start = record
            .position()
            .ok_or(CsvFault::Syntax(Cause::Rejected))?
            .byte();
        let (rel_start, rel_end) = record_span(body, start, reader.position().byte())?;
        let byte_start = prefix_offset
            .checked_add(rel_start)
            .ok_or(CsvFault::Limit("bytes", Cause::Rejected))?;
        let byte_end = prefix_offset
            .checked_add(rel_end)
            .ok_or(CsvFault::Limit("bytes", Cause::Rejected))?;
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
    let byte_length =
        u64::try_from(bytes.len()).map_err(|error| CsvFault::Limit("bytes", Cause::from(error)))?;
    Ok((
        CsvDocument {
            records,
            byte_length,
        },
        layout,
    ))
}

fn skip_preamble(bytes: &[u8], skip_rows: usize) -> Result<(u64, &[u8]), CsvFault> {
    if skip_rows == 0 {
        return Ok((0, bytes));
    }
    let mut skipped = 0_usize;
    let mut offset = 0_usize;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' {
            skipped = skipped.saturating_add(1);
            if skipped == skip_rows {
                offset = index
                    .checked_add(1)
                    .ok_or(CsvFault::Limit("bytes", Cause::Rejected))?;
                break;
            }
        }
    }
    if skipped < skip_rows || offset >= bytes.len() {
        return Err(CsvFault::Syntax(Cause::Rejected));
    }
    let body = bytes
        .get(offset..)
        .ok_or(CsvFault::Syntax(Cause::Rejected))?;
    let prefix =
        u64::try_from(offset).map_err(|error| CsvFault::Limit("bytes", Cause::from(error)))?;
    Ok((prefix, body))
}

fn record_span(bytes: &[u8], start: u64, end: u64) -> Result<(u64, u64), CsvFault> {
    let start_index =
        usize::try_from(start).map_err(|error| CsvFault::Limit("bytes", Cause::from(error)))?;
    let end_index =
        usize::try_from(end).map_err(|error| CsvFault::Limit("bytes", Cause::from(error)))?;
    let span = bytes
        .get(start_index..end_index)
        .ok_or(CsvFault::Syntax(Cause::Rejected))?;
    let leading = span
        .iter()
        .take_while(|byte| matches!(byte, b'\r' | b'\n'))
        .count();
    let count =
        u64::try_from(leading).map_err(|error| CsvFault::Limit("bytes", Cause::from(error)))?;
    let byte_start = start
        .checked_add(count)
        .ok_or(CsvFault::Limit("bytes", Cause::Rejected))?;
    let remaining_terminator =
        u64::from(span.ends_with(b"\r") && bytes.get(end_index) == Some(&b'\n'));
    let byte_end = end
        .checked_add(remaining_terminator)
        .ok_or(CsvFault::Limit("bytes", Cause::Rejected))?;
    Ok((byte_start, byte_end))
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
fn validate_quotes(bytes: &[u8], delimiter: u8, quote: u8) -> Result<(), CsvFault> {
    enum State {
        Start,
        Plain,
        Quoted,
        EndQuote,
    }
    let mut state = State::Start;
    for &byte in bytes {
        state = match (&state, byte) {
            (State::Quoted, byte) if byte == quote => State::EndQuote,
            (State::Start | State::EndQuote, byte) if byte == quote => State::Quoted,
            (State::Quoted, _) => State::Quoted,
            (_, b'\r' | b'\n') => State::Start,
            (_, byte) if byte == delimiter => State::Start,
            (State::EndQuote, _) => return Err(CsvFault::Syntax(Cause::Rejected)),
            (State::Plain, byte) if byte == quote => {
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
