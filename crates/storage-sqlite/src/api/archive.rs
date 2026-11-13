#![doc = r" Row types of the compact Liquid archive that replay and journal processing consume."]

#[doc = r" Where a Liquid connection's archive stands."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidArchiveState {
    #[doc = r" The connection's `data_revision`, which advances with every archive checkpoint."]
    pub data_revision: u64,
    #[doc = r" Provider tip height observed by the last data change."]
    pub tip_height: Option<u32>,
    #[doc = r" Whether the scan reached its natural end."]
    pub complete: bool,
    #[doc = r" Completion time of the last complete scan, in Unix seconds."]
    pub completed_at: Option<u64>,
}

#[doc = r" One confirmed transaction attached to a Liquid connection."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidHistoryRow {
    #[doc = r" Transaction identifier bytes."]
    pub txid: [u8; 32],
    #[doc = r" Confirmation height."]
    pub height: u32,
}

#[doc = r" Block coordinates stored for one Liquid height."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidArchivedHeader {
    #[doc = r" Block hash bytes as read from the header or the provider."]
    pub hash: [u8; 32],
    #[doc = r" Block time in Unix seconds."]
    pub time: u32,
}

#[doc = r" Names one archive revision: the connection and its `data_revision` at read time."]
#[must_use]
pub fn archive_run_id(connection: &str, data_revision: u64) -> String {
    format!("{connection}@{data_revision}")
}
