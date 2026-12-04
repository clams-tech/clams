#![doc = r" Typed catalogue columns: which columns each record table selects and how a row becomes a record."]

use std::fmt::Display;
use std::str::FromStr;

use rusqlite::types::FromSql;
use rusqlite::{Connection, Params, Row};

use crate::api::StorageError;
use crate::codec::map_sql_error;

mod account;
mod asset;
mod onchain;

pub(crate) use account::{ACCOUNTS, write_account};
pub(crate) use asset::{ASSETS, asset_by_reference, write_asset};
pub(crate) use onchain::{ONCHAIN_SOURCES, write_onchain_source};

use crate::api::catalogue::ConnectionConfigurationRecord;

#[doc = r" Connection configurations, still read from their serialized `record_json` copy."]
pub(crate) const CONFIGURATIONS: RecordTable<ConnectionConfigurationRecord> = RecordTable {
    table: "catalogue_connection_configurations",
    columns: "id,record_json",
    decode: |row| super::decode(&column::<Vec<u8>>(row, "record_json")?),
    attach: None,
};

#[doc = r" Decodes one selected row into a record without its child rows."]
pub(crate) type DecodeRow<T> = fn(&Row<'_>) -> Result<T, StorageError>;

#[doc = r" Fills the child rows of every decoded record with one query, whatever their number."]
pub(crate) type AttachChildren<T> = fn(&Connection, &mut [&mut T]) -> Result<(), StorageError>;

#[doc = r" A catalogue table whose `columns` select exactly what `decode` reads, by column name."]
pub(crate) struct RecordTable<T> {
    pub(crate) table: &'static str,
    pub(crate) columns: &'static str,
    pub(crate) decode: DecodeRow<T>,
    pub(crate) attach: Option<AttachChildren<T>>,
}

impl<T> RecordTable<T> {
    #[doc = r" Selects this table's record columns from rows matching `filter`, which may order and limit."]
    pub(crate) fn select(&self, filter: &str) -> String {
        format!("SELECT {} FROM {} WHERE {filter}", self.columns, self.table)
    }

    #[doc = r" Fills the child rows of `records`, if this table has any."]
    pub(crate) fn attach_children(
        &self,
        db: &Connection,
        records: &mut [&mut T],
    ) -> Result<(), StorageError> {
        match self.attach {
            Some(attach) if !records.is_empty() => attach(db, records),
            Some(_) | None => Ok(()),
        }
    }

    #[doc = r" Reads every record matching `filter`, bound to `parameters`, with its child rows."]
    pub(crate) fn read_all(
        &self,
        db: &Connection,
        filter: &str,
        parameters: impl Params,
    ) -> Result<Vec<T>, StorageError> {
        let mut statement = db
            .prepare_cached(&self.select(filter))
            .map_err(|e| map_sql_error("preparing catalogue record read", e))?;
        let mut rows = statement
            .query(parameters)
            .map_err(|e| map_sql_error("querying catalogue records", e))?;
        let mut records = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|e| map_sql_error("reading catalogue record", e))?
        {
            records.push((self.decode)(row)?);
        }
        self.attach_children(db, &mut records.iter_mut().collect::<Vec<_>>())?;
        Ok(records)
    }

    #[doc = r" Reads the one record matching `filter`, bound to `parameters`."]
    pub(crate) fn read_one(
        &self,
        db: &Connection,
        filter: &str,
        parameters: impl Params,
    ) -> Result<Option<T>, StorageError> {
        Ok(self.read_all(db, filter, parameters)?.pop())
    }
}

#[doc = r" Reads one named column of a catalogue row."]
pub(crate) fn column<T: FromSql>(row: &Row<'_>, name: &str) -> Result<T, StorageError> {
    row.get(name)
        .map_err(|e| map_sql_error("reading catalogue column", e))
}

#[doc = r" Parses one named text column into a validated value; an unparsable value is corruption."]
pub(crate) fn parsed<T>(row: &Row<'_>, name: &str, what: &'static str) -> Result<T, StorageError>
where
    T: FromStr,
    T::Err: Display,
{
    column::<String>(row, name)?
        .parse()
        .map_err(StorageError::corrupt_because(what))
}

#[doc = r" Decodes one named 16-byte BLOB column into a typed UUID identity."]
pub(crate) fn uuid_id<Tag: clams_ledger::UuidIdTag>(
    row: &Row<'_>,
    name: &str,
    what: &'static str,
) -> Result<clams_ledger::UuidId<Tag>, StorageError> {
    let bytes: Vec<u8> = column(row, name)?;
    crate::codec::decode_uuid_id(&bytes, what)
}

#[doc = r" Decodes an optional named 16-byte BLOB column into a typed UUID identity."]
pub(crate) fn optional_uuid_id<Tag: clams_ledger::UuidIdTag>(
    row: &Row<'_>,
    name: &str,
    what: &'static str,
) -> Result<Option<clams_ledger::UuidId<Tag>>, StorageError> {
    column::<Option<Vec<u8>>>(row, name)?
        .map(|bytes| crate::codec::decode_uuid_id(&bytes, what))
        .transpose()
}

#[doc = r" The corruption error for a stored enum token no variant spells."]
pub(crate) fn unknown_token(what: &str, token: &str) -> StorageError {
    StorageError::Corruption(format!("unknown {what} `{token}` in the catalogue"))
}
