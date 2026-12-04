#![doc = "Drops and rebuilds secondary movement indexes around a full movement rewrite."]

use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::map_sql_error;

const INDEX_BUILD_CACHE_KIB: i64 = 64 * 1024;
const INDEX_BUILD_THREADS: i64 = 4;

impl SqliteStorage {
    #[doc = "Drops secondary movement indexes so a full movement rewrite does not maintain them."]
    #[doc = ""]
    #[doc = "The process transaction rolls the drop back when the build fails."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when the drop fails."]
    pub fn drop_movement_link_key_index(&self) -> Result<(), StorageError> {
        self.connection
            .execute_batch(
                "DROP INDEX IF EXISTS movement_link_keys_by_key; \
                 DROP INDEX IF EXISTS movements_by_occurred_at;",
            )
            .map_err(|error| map_sql_error("dropping the movement indexes", error))
    }

    #[doc = "Deletes every movement and movement link key in one bulk pass ahead of a full rebuild."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when the delete fails."]
    pub fn clear_all_movements(&self) -> Result<(), StorageError> {
        self.connection
            .execute_batch("DELETE FROM movement_link_keys; DELETE FROM movements;")
            .map_err(|error| map_sql_error("clearing all movements for full rebuild", error))
    }

    #[doc = "Rebuilds secondary movement indexes after a full movement rewrite."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error when the build fails."]
    pub fn create_movement_link_key_index(&self) -> Result<(), StorageError> {
        let cache: i64 = self
            .connection
            .pragma_query_value(None, "cache_size", |row| row.get(0))
            .map_err(|error| map_sql_error("reading the page cache size", error))?;
        self.connection
            .pragma_update(None, "cache_size", -INDEX_BUILD_CACHE_KIB)
            .and_then(|()| {
                self.connection
                    .pragma_update(None, "threads", INDEX_BUILD_THREADS)
            })
            .map_err(|error| map_sql_error("configuring movement index build", error))?;
        let built = self
            .connection
            .execute_batch(
                "CREATE INDEX movements_by_occurred_at ON movements(connection_id, occurred_at); \
                 CREATE INDEX movement_link_keys_by_key ON movement_link_keys(key_kind, key);",
            )
            .map_err(|error| map_sql_error("building the movement indexes", error));
        let restored = self
            .connection
            .pragma_update(None, "cache_size", cache)
            .and_then(|()| self.connection.pragma_update(None, "threads", 0))
            .map_err(|error| map_sql_error("restoring movement index build settings", error));
        built.and(restored)
    }
}
