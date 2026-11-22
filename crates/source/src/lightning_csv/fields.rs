#![doc = "Field validation for mapped Lightning CSV rows."]
use super::RowError;
use crate::{Cause, EntityStatus, SourceRecordId, Timestamp, csv_mapping::CsvRow};
use std::str::FromStr;

pub(super) struct Fields<'a>(pub(super) CsvRow<'a>);

impl Fields<'_> {
    pub(super) const fn invalid(&self, field: &'static str) -> RowError {
        self.caused(field, Cause::Rejected)
    }

    pub(super) const fn caused(&self, field: &'static str, cause: Cause) -> RowError {
        RowError {
            row: self.0.row_number,
            field,
            cause,
        }
    }

    pub(super) fn value(&self, field: &str) -> Option<&str> {
        self.0.field(field).filter(|value| !value.is_empty())
    }

    pub(super) fn required(&self, field: &'static str) -> Result<&str, RowError> {
        self.value(field).ok_or_else(|| self.invalid(field))
    }

    pub(super) fn id(&self, field: &'static str) -> Result<SourceRecordId, RowError> {
        let text = self.required(field)?;
        if text.len() > 128 || text.trim() != text || text.chars().any(char::is_control) {
            return Err(self.invalid(field));
        }
        SourceRecordId::new(text).map_err(|error| self.caused(field, error.into()))
    }

    pub(super) fn parse<T: FromStr>(&self, field: &'static str) -> Result<Option<T>, RowError>
    where
        T::Err: Into<Cause>,
    {
        self.value(field)
            .map(|value| {
                value
                    .parse::<T>()
                    .map_err(|error| self.caused(field, error.into()))
            })
            .transpose()
    }

    pub(super) fn required_parsed<T: FromStr>(&self, field: &'static str) -> Result<T, RowError>
    where
        T::Err: Into<Cause>,
    {
        self.parse(field)?.ok_or_else(|| self.invalid(field))
    }

    pub(super) fn hash(&self) -> Result<[u8; 32], RowError> {
        let field = "payment_hash";
        crate::bytes32::decode_hex(self.required(field)?).ok_or_else(|| self.invalid(field))
    }

    pub(super) fn status(&self) -> Result<EntityStatus, RowError> {
        match self.required("status")? {
            "settled" => Ok(EntityStatus::Complete),
            "pending" => Ok(EntityStatus::Pending),
            "failed" => Ok(EntityStatus::Failed),
            _ => Err(self.invalid("status")),
        }
    }

    pub(super) fn timestamp(&self, field: &'static str) -> Result<Option<Timestamp>, RowError> {
        self.value(field)
            .map(|value| {
                if let Some(seconds) = crate::native_json::parse_ascii_i64(value) {
                    Timestamp::new(seconds, 0).map_err(|error| self.caused(field, error.into()))
                } else {
                    crate::rfc3339::parse_utc(value)
                        .map_err(|error| self.caused(field, error.into()))
                }
            })
            .transpose()
    }

    pub(super) fn settled_at(&self, status: EntityStatus) -> Result<Option<Timestamp>, RowError> {
        let settled_at = self.timestamp("settled_at")?;
        if status == EntityStatus::Complete && settled_at.is_none() {
            return Err(self.invalid("settled_at"));
        }
        Ok(settled_at)
    }
}
