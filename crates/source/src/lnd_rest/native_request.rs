#![doc = "LND transaction page requests and pagination modes."]
use super::MAX_PAGE_RECORDS;
use serde::{Deserialize, Deserializer, Serialize, de};
use std::fmt;

#[doc = r" One bounded indexed or whole-response `GetTransactions` request."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TransactionPageRequest {
    start_height: u32,
    index_offset: u32,
    max_transactions: u16,
    mode: TransactionPaginationMode,
}

#[doc = r" Native transaction traversal contract selected from a known LND version."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransactionPaginationMode {
    #[doc = r" The node supports inclusive transaction indexes and bounded pages."]
    #[default]
    Indexed,
    #[doc = r" The node returns one whole transaction response without pagination indexes."]
    WholeResponse,
}

#[doc = r" Failures selecting transaction traversal from a reported node version."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransactionModeError {
    #[doc = r" The version is malformed or outside an explicitly reviewed schema range."]
    #[error("unsupported LND version for transaction traversal")]
    UnsupportedNodeVersion,
}

#[doc = r" Selects the transaction traversal supported by one exact LND version."]
#[doc = r""]
#[doc = r" LND v0.17 and v0.18 omit transaction pagination request and response fields."]
#[doc = r" LND v0.19 and v0.21.3-beta include them. Other versions require an explicit"]
#[doc = r" review."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects malformed versions and versions outside the reviewed v0.17-v0.19"]
#[doc = r" families plus exact v0.21.3-beta. The caller must select this from the exact"]
#[doc = r" validated `GetInfo` result."]
pub fn transaction_mode_for_node_version(
    version: &str,
) -> Result<TransactionPaginationMode, TransactionModeError> {
    let (major, minor, patch, release_channel) =
        parse_node_version(version).ok_or(TransactionModeError::UnsupportedNodeVersion)?;
    if major != 0 {
        return Err(TransactionModeError::UnsupportedNodeVersion);
    }
    match minor {
        17 | 18 => Ok(TransactionPaginationMode::WholeResponse),
        19 if matches!(
            release_channel,
            NodeReleaseChannel::Beta | NodeReleaseChannel::Stable
        ) =>
        {
            Ok(TransactionPaginationMode::Indexed)
        }
        21 if patch == 3 && release_channel == NodeReleaseChannel::Beta => {
            Ok(TransactionPaginationMode::Indexed)
        }
        _ => Err(TransactionModeError::UnsupportedNodeVersion),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeReleaseChannel {
    Beta,
    Stable,
}

#[doc = r" Parses only the reviewed LND version spelling and its optional commit field."]
fn parse_node_version(version: &str) -> Option<(u32, u32, u32, NodeReleaseChannel)> {
    let (release, metadata) = match version.split_once(' ') {
        Some((release, metadata)) if metadata.starts_with("commit=") => (release, Some(metadata)),
        Some(_) => return None,
        None => (version, None),
    };
    if metadata.is_some_and(|value| {
        !value.starts_with("commit=")
            || value.len() == "commit=".len()
            || value.bytes().any(|byte| byte.is_ascii_whitespace())
    }) {
        return None;
    }
    let (numbers, channel) = match release.split_once('-') {
        Some((numbers, "beta")) => (numbers, NodeReleaseChannel::Beta),
        Some(_) => return None,
        None => (release, NodeReleaseChannel::Stable),
    };
    let mut parts = numbers.split('.');
    let major = parse_version_component(parts.next()?)?;
    let minor = parse_version_component(parts.next()?)?;
    let patch = parse_version_component(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, channel))
}

fn parse_version_component(value: &str) -> Option<u32> {
    if value.len() > 1 && value.starts_with('0') {
        return None;
    }
    crate::native_json::parse_ascii_u32(value)
}

impl TransactionPageRequest {
    #[doc = r" Constructs the only supported current-chain transaction request shape."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects heights outside LND's signed domain and page sizes outside"]
    #[doc = r" `2..=1000`; a size of one cannot progress past an inclusive overlap."]
    pub const fn new(
        start_height: u32,
        index_offset: u32,
        max_transactions: u16,
    ) -> Result<Self, NativeRequestError> {
        if start_height > i32::MAX.cast_unsigned() {
            return Err(NativeRequestError::InvalidStartHeight);
        }
        if max_transactions < 2 || max_transactions > MAX_PAGE_RECORDS {
            return Err(NativeRequestError::InvalidTransactionLimit);
        }
        Ok(Self {
            start_height,
            index_offset,
            max_transactions,
            mode: TransactionPaginationMode::Indexed,
        })
    }

    #[doc = r" Constructs the one-shot whole-response request used by reviewed legacy LND versions."]
    #[doc = r""]
    #[doc = r" Its offset is always zero because the legacy endpoint ignores pagination."]
    #[doc = r" The count remains a local response row cap."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects heights outside LND's signed domain or row caps outside `1..=1000`."]
    pub const fn new_legacy_complete(
        start_height: u32,
        max_rows: u16,
    ) -> Result<Self, NativeRequestError> {
        if start_height > i32::MAX.cast_unsigned() {
            return Err(NativeRequestError::InvalidStartHeight);
        }
        if max_rows == 0 || max_rows > MAX_PAGE_RECORDS {
            return Err(NativeRequestError::InvalidLegacyTransactionLimit);
        }
        Ok(Self {
            start_height,
            index_offset: 0,
            max_transactions: max_rows,
            mode: TransactionPaginationMode::WholeResponse,
        })
    }

    #[doc = r" Inclusive starting block height."]
    #[must_use]
    pub const fn start_height(self) -> u32 {
        self.start_height
    }
    #[doc = r" Fixed current-chain end-height sentinel sent to LND."]
    #[must_use]
    pub const fn end_height(self) -> i32 {
        -1
    }
    #[doc = r" Fixed empty account scope sent to LND."]
    #[must_use]
    pub const fn account(self) -> &'static str {
        ""
    }
    #[doc = r" Inclusive positional offset."]
    #[must_use]
    pub const fn index_offset(self) -> u32 {
        self.index_offset
    }
    #[doc = r" Maximum returned rows, including indexed overlap when applicable."]
    #[must_use]
    pub const fn max_transactions(self) -> u16 {
        self.max_transactions
    }

    #[doc = r" Explicit version-selected response and traversal contract."]
    #[must_use]
    pub const fn mode(self) -> TransactionPaginationMode {
        self.mode
    }
}

impl<'de> Deserialize<'de> for TransactionPageRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            start_height: u32,
            index_offset: u32,
            max_transactions: u16,
            mode: TransactionPaginationMode,
        }
        let value = Repr::deserialize(deserializer)?;
        let request = match value.mode {
            TransactionPaginationMode::Indexed => Self::new(
                value.start_height,
                value.index_offset,
                value.max_transactions,
            ),
            TransactionPaginationMode::WholeResponse
                if value.index_offset == 0
                    && value.max_transactions >= 1
                    && value.max_transactions <= MAX_PAGE_RECORDS =>
            {
                Self::new_legacy_complete(value.start_height, value.max_transactions)
            }
            TransactionPaginationMode::WholeResponse => {
                Err(NativeRequestError::InvalidLegacyTransactionLimit)
            }
        };
        request.map_err(de::Error::custom)
    }
}

impl fmt::Debug for TransactionPageRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TransactionPageRequest([redacted])")
    }
}

#[doc = r" Local row bound for an unpaginated channel snapshot."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ChannelSnapshotRequest {
    max_records: u16,
}

impl ChannelSnapshotRequest {
    #[doc = r" Constructs a bounded snapshot request."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a row cap outside `1..=1000`."]
    pub const fn new(max_records: u16) -> Result<Self, NativeRequestError> {
        if max_records == 0 || max_records > MAX_PAGE_RECORDS {
            return Err(NativeRequestError::InvalidChannelLimit);
        }
        Ok(Self { max_records })
    }
    #[doc = r" Maximum decoded rows for this unpaginated response."]
    #[must_use]
    pub const fn max_records(self) -> u16 {
        self.max_records
    }
}

impl<'de> Deserialize<'de> for ChannelSnapshotRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            max_records: u16,
        }
        Self::new(Repr::deserialize(deserializer)?.max_records).map_err(de::Error::custom)
    }
}

impl fmt::Debug for ChannelSnapshotRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChannelSnapshotRequest([redacted])")
    }
}

#[doc = r" Secret-safe native request validation failures."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NativeRequestError {
    #[doc = r" Start height is outside LND's signed height domain."]
    #[error("LND transaction start height exceeds signed height domain")]
    InvalidStartHeight,
    #[doc = r" Transaction page size cannot make progress or exceeds the cap."]
    #[error("LND transaction page requires 2..=1000 records")]
    InvalidTransactionLimit,
    #[doc = r" Unpaginated whole-response row cap is zero or too large."]
    #[error("LND legacy transaction response requires 1..=1000 rows")]
    InvalidLegacyTransactionLimit,
    #[doc = r" Unpaginated channel row cap is zero or too large."]
    #[error("LND channel snapshot requires 1..=1000 records")]
    InvalidChannelLimit,
}
