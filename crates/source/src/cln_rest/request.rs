#![doc = "Core Lightning REST page requests over created and updated indexes."]
use super::{MAX_PAGE_RECORDS, SnapshotRequest};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::{Value, json};
use std::{fmt, marker::PhantomData};

#[doc = r" Marker for the native created-index paging domain."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatedIndex {}

#[doc = r" Marker for the native updated-index paging domain."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatedIndex {}

#[doc = r" A bounded positive index request in one native paging domain; its start is inclusive."]
#[derive(Serialize)]
#[serde(bound = "")]
pub struct IndexedPageRequest<Index> {
    start: u64,
    limit: u16,
    #[serde(skip)]
    index: PhantomData<Index>,
}

#[doc = r" A bounded positive updated-index request; its start is inclusive."]
pub type UpdatedPageRequest = IndexedPageRequest<UpdatedIndex>;

#[doc = r" A bounded positive created-index request; its start is inclusive."]
pub type CreatedPageRequest = IndexedPageRequest<CreatedIndex>;

impl<Index> Clone for IndexedPageRequest<Index> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Index> Copy for IndexedPageRequest<Index> {}

impl<Index> PartialEq for IndexedPageRequest<Index> {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start && self.limit == other.limit
    }
}

impl<Index> Eq for IndexedPageRequest<Index> {}

#[doc = r" A bounded current `listpeerchannels` snapshot request."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PeerChannelsRequest {
    #[doc = r" Maximum number of rows accepted from this one response."]
    max_records: u16,
}

impl<'de> Deserialize<'de> for PeerChannelsRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            max_records: u16,
        }
        let value = Repr::deserialize(deserializer)?;
        Self::new(value.max_records).map_err(de::Error::custom)
    }
}

impl PeerChannelsRequest {
    #[doc = r" Constructs a snapshot request with a bounded row cap."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a cap outside `1..=1000`."]
    pub const fn new(max_records: u16) -> Result<Self, RequestError> {
        if max_records == 0 || max_records > MAX_PAGE_RECORDS {
            return Err(RequestError);
        }
        Ok(Self { max_records })
    }

    #[doc = r" Maximum number of rows accepted from this response."]
    #[must_use]
    pub const fn max_records(self) -> u16 {
        self.max_records
    }
}

impl<Index> IndexedPageRequest<Index> {
    #[doc = r" Constructs a page within the native positive index domain."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero start or a record limit outside `1..=1000`. Initial records"]
    #[doc = r" without an update index are intentionally outside the updated traversal."]
    pub const fn new(start: u64, limit: u16) -> Result<Self, RequestError> {
        if start == 0 || limit == 0 || limit > MAX_PAGE_RECORDS {
            return Err(RequestError);
        }
        Ok(Self {
            start,
            limit,
            index: PhantomData,
        })
    }

    #[doc = r" Inclusive native index start, independent of local CAS revisions."]
    #[must_use]
    pub const fn start(&self) -> u64 {
        self.start
    }

    #[doc = r" Maximum returned record count."]
    #[must_use]
    pub const fn limit(&self) -> u16 {
        self.limit
    }
}

impl<'de, Index> Deserialize<'de> for IndexedPageRequest<Index> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            start: u64,
            limit: u16,
        }
        let value = Repr::deserialize(deserializer)?;
        Self::new(value.start, value.limit).map_err(de::Error::custom)
    }
}

#[doc = r" Invalid paging input, with no input values in diagnostics."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Core Lightning paging requires positive start and 1..=1000 records")]
pub struct RequestError;

#[doc = r" The closed read-only surface of the CLN REST fetch contract."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    #[doc = r" Inspect node identity, native network, and software version."]
    GetInfo,
    #[doc = r" Query native channel-account movements with `index=created`."]
    ListChannelMoves(CreatedPageRequest),
    #[doc = r" Query native chain-account movements with `index=created`."]
    ListChainMoves(CreatedPageRequest),
    #[doc = r" Query one unfiltered current peer-channel snapshot."]
    ListPeerChannels(PeerChannelsRequest),
    #[doc = r" Query wallet outputs, including spent outputs."]
    ListFunds(SnapshotRequest),
    #[doc = r" Query complete native transaction records."]
    ListTransactions(SnapshotRequest),
    #[doc = r" Query historical closed channels."]
    ListClosedChannels(SnapshotRequest),
    #[doc = r" Query invoices with `index=updated`; no other filter is supplied."]
    ListInvoices(UpdatedPageRequest),
    #[doc = r" Query `status=settled` forwards with `index=updated`."]
    ListForwards(UpdatedPageRequest),
    #[doc = r" Query outgoing send attempts with `index=updated` and no status filter."]
    ListSendPays(UpdatedPageRequest),
}

impl Request {
    #[doc = r" Fixed CLN method name, never arbitrary caller-supplied RPC text."]
    #[must_use]
    pub const fn method(&self) -> &'static str {
        match self {
            Self::GetInfo => "getinfo",
            Self::ListChannelMoves(_) => "listchannelmoves",
            Self::ListChainMoves(_) => "listchainmoves",
            Self::ListPeerChannels(_) => "listpeerchannels",
            Self::ListFunds(_) => "listfunds",
            Self::ListTransactions(_) => "listtransactions",
            Self::ListClosedChannels(_) => "listclosedchannels",
            Self::ListInvoices(_) => "listinvoices",
            Self::ListForwards(_) => "listforwards",
            Self::ListSendPays(_) => "listsendpays",
        }
    }

    #[doc = " Builds the exact finite parameter object shared by CLN REST and Commando."]
    #[must_use]
    pub fn parameters(&self) -> Value {
        match self {
            Self::GetInfo
            | Self::ListPeerChannels(_)
            | Self::ListTransactions(_)
            | Self::ListClosedChannels(_) => json!({}),
            Self::ListFunds(_) => json!({"spent": true}),
            Self::ListChannelMoves(page) | Self::ListChainMoves(page) => json!({
                "index": "created",
                "start": page.start(),
                "limit": page.limit(),
            }),
            Self::ListInvoices(page) | Self::ListSendPays(page) => json!({
                "index": "updated",
                "start": page.start(),
                "limit": page.limit(),
            }),
            Self::ListForwards(page) => json!({
                "status": "settled",
                "index": "updated",
                "start": page.start(),
                "limit": page.limit(),
            }),
        }
    }
}

impl fmt::Debug for CreatedPageRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CreatedPageRequest([redacted])")
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(self.method()).finish_non_exhaustive()
    }
}

impl fmt::Debug for UpdatedPageRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("UpdatedPageRequest([redacted])")
    }
}
