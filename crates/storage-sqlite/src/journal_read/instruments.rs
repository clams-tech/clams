#![doc = r" The stored instruments postings refer to, keyed by their integer storage key."]

use std::collections::{BTreeMap, HashMap};

use clams_ledger::{ConnectionId, Instrument, InstrumentKind, Uuid};

use super::{SqliteJournalRead, map_sql_error};
use crate::api::StorageError;

impl SqliteJournalRead<'_> {
    #[doc = r" Every stored instrument by its storage key. The table holds one row per wallet, channel or"]
    #[doc = r" account a connection has posted to, so it stays small beside the postings."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns storage read failures or a stored row that is not a valid instrument."]
    pub(crate) fn instruments(&self) -> Result<HashMap<i64, Instrument>, StorageError> {
        Ok(self
            .instrument_rows()?
            .into_iter()
            .map(|(key, instrument, _)| (key, instrument))
            .collect())
    }

    #[doc = r" The labels sources reported for their instruments; unlabelled instruments are absent."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns storage read failures or a stored row that is not a valid instrument."]
    pub(crate) fn instrument_labels(&self) -> Result<BTreeMap<Instrument, String>, StorageError> {
        Ok(self
            .instrument_rows()?
            .into_iter()
            .filter_map(|(_, instrument, label)| label.map(|label| (instrument, label)))
            .collect())
    }

    fn instrument_rows(&self) -> Result<Vec<(i64, Instrument, Option<String>)>, StorageError> {
        let operation = "reading the stored instruments";
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT instrument_key,connection_id,kind,provider_key,label FROM instruments",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|error| map_sql_error(operation, error))?;
        let mut instruments = Vec::new();
        for row in rows {
            let (key, connection, kind, provider_key, label) =
                row.map_err(|error| map_sql_error(operation, error))?;
            instruments.push((key, decode(&connection, kind, &provider_key)?, label));
        }
        Ok(instruments)
    }
}

fn decode(connection: &[u8], kind: i64, provider_key: &[u8]) -> Result<Instrument, StorageError> {
    let corrupt = |what: String| StorageError::Corruption(format!("stored instrument {what}"));
    let connection = Uuid::from_slice(connection)
        .map_err(|error| corrupt(format!("connection is invalid: {error}")))
        .and_then(|uuid| {
            ConnectionId::try_from(uuid)
                .map_err(|error| corrupt(format!("connection is invalid: {error}")))
        })?;
    let kind = u8::try_from(kind).map_err(|error| corrupt(format!("kind is invalid: {error}")))?;
    let kind = InstrumentKind::from_code(kind)
        .ok_or_else(|| corrupt(format!("kind {kind} is unknown")))?;
    Instrument::try_new(connection, kind, provider_key)
        .map_err(|error| corrupt(format!("is invalid: {error}")))
}
