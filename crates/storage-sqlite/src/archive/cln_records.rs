#![doc = r" Stored CLN channel and chain moves and wallet outputs."]

use bitcoin::Txid;

use super::lnd_records::LndRecordBytes;

#[doc = "One native channel or chain movement keyed by the connection and its created index."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClnMove {
    #[doc = "Stable provider identity, one to 128 bytes."]
    pub provider_id: Vec<u8>,
    #[doc = "The node's created index, the resume key of the movement collection."]
    pub created_index: u64,
    #[doc = "Credit in millisatoshis."]
    pub credit_msat: u64,
    #[doc = "Debit in millisatoshis."]
    pub debit_msat: u64,
    #[doc = "Exact native channel identity, when the source identifies a channel account."]
    pub channel_id: Option<Vec<u8>>,
    #[doc = "Payment hash used by the existing movement correlation index."]
    pub payment_hash: Option<[u8; 32]>,
    #[doc = "CLN native payment group, retained as an unsigned 64-bit source identity."]
    pub group_id: Option<u64>,
    #[doc = "CLN native payment part, including the explicit zero part identity."]
    pub part_id: Option<u64>,
    #[doc = "Native timestamp in Unix seconds."]
    pub occurred_at: u64,
    #[doc = "Created or spent outpoint of a chain movement."]
    pub outpoint: Option<(Txid, u32)>,
    #[doc = "Block height of a chain movement."]
    pub height: Option<u32>,
    #[doc = "Provider bytes."]
    pub record: LndRecordBytes,
}

#[doc = "One wallet output from `listfunds`; each sync replaces the whole set."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClnWalletOutput {
    #[doc = "Transaction holding the output."]
    pub txid: Txid,
    #[doc = "Output index."]
    pub vout: u32,
    #[doc = "Provider bytes."]
    pub record: LndRecordBytes,
}
