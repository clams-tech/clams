#![doc = r" `SQLite` adapter tuning configuration."]

use std::time::Duration;

#[doc = r" `SQLite` adapter tuning which does not affect logical storage semantics."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SqliteConfig {
    #[doc = r" Maximum `SQLite` busy wait for a bounded operation."]
    pub busy_timeout: Duration,
    #[doc = r" Automatic passive WAL checkpoint threshold in pages."]
    pub wal_autocheckpoint_pages: u32,
    #[doc = r" `SQLite` page-cache target in KiB."]
    pub cache_kib: u32,
}

impl SqliteConfig {
    #[doc = r" Creates the default `SQLite` tuning configuration."]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            busy_timeout: Duration::from_secs(5),
            wal_autocheckpoint_pages: 4_096,
            cache_kib: 64 * 1024,
        }
    }

    #[doc = r" Sets the maximum `SQLite` busy wait for a bounded operation."]
    #[must_use]
    pub const fn with_busy_timeout(mut self, busy_timeout: Duration) -> Self {
        self.busy_timeout = busy_timeout;
        self
    }

    #[doc = r" Sets the automatic passive WAL checkpoint threshold in pages."]
    #[must_use]
    pub const fn with_wal_autocheckpoint_pages(mut self, wal_autocheckpoint_pages: u32) -> Self {
        self.wal_autocheckpoint_pages = wal_autocheckpoint_pages;
        self
    }

    #[doc = r" Sets the `SQLite` page-cache target in KiB."]
    #[must_use]
    pub const fn with_cache_kib(mut self, cache_kib: u32) -> Self {
        self.cache_kib = cache_kib;
        self
    }
}

impl Default for SqliteConfig {
    fn default() -> Self {
        Self::new()
    }
}
