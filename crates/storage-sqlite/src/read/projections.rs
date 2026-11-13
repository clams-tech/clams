#![doc = "Read of the newest published generation, whose journals are the current journals."]

use crate::api::{PublishedGeneration, StorageError};
use rusqlite::OptionalExtension;

use super::{GENERATION_COLUMNS, SqliteReadView, row_generation};
use crate::codec::map_sql_error;

impl SqliteReadView {
    #[doc = r" Reads the newest published generation, whose journals are the current journals."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter access errors or corruption errors if the committed record cannot be read or decoded."]
    pub fn active_generation(&self) -> Result<Option<PublishedGeneration>, StorageError> {
        self.connection
            .query_row(
                &format!(
                    "SELECT {GENERATION_COLUMNS} FROM generations ORDER BY generation DESC LIMIT 1"
                ),
                [],
                row_generation,
            )
            .optional()
            .map_err(|error| map_sql_error("reading current generation", error))
    }
}
