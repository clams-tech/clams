#![doc = r" Page limits and the page container."]

use super::{Deserialize, Deserializer, MAX_PAGE_ROWS, NonZeroU32, Serialize, StorageError, de};

#[doc = "Maximum returned rows for one local read page."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct PageLimit {
    rows: NonZeroU32,
}

impl<'de> Deserialize<'de> for PageLimit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Rows {
            rows: NonZeroU32,
        }
        Self::new(Rows::deserialize(deserializer)?.rows).map_err(de::Error::custom)
    }
}

impl PageLimit {
    #[doc = "Validates the requested local page row count."]
    #[doc = "# Errors"]
    #[doc = "Rejects requests above the interactive page row ceiling."]
    pub fn new(rows: NonZeroU32) -> Result<Self, StorageError> {
        if rows.get() > MAX_PAGE_ROWS {
            return Err(StorageError::LimitExceeded {
                resource: "page rows",
                maximum: u64::from(MAX_PAGE_ROWS),
                actual: u64::from(rows.get()),
            });
        }
        Ok(Self { rows })
    }

    #[doc = "Maximum returned rows."]
    #[must_use]
    pub const fn rows(self) -> u32 {
        self.rows.get()
    }
}

impl Default for PageLimit {
    fn default() -> Self {
        Self {
            rows: NonZeroU32::new(MAX_PAGE_ROWS).unwrap_or(NonZeroU32::MIN),
        }
    }
}

#[doc = r" A bounded keyset page from one consistent read view."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Page<T, C> {
    #[doc = r" Returned items in deterministic order."]
    pub items: Vec<T>,
    #[doc = r" Continuation after the final returned item, absent at exact EOF."]
    pub next: Option<C>,
}
