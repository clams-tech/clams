#![doc = r" Stored LND record values and their encodings."]

use bitcoin::Txid;

#[doc = "Longest provider id the typed Lightning tables accept."]
pub const MAX_LND_PROVIDER_ID_BYTES: usize = 128;

#[doc = "Longest provider record one typed Lightning row stores."]
pub const MAX_LND_RECORD_BYTES: usize = 8 * 1024 * 1024;

#[doc = "Wire format of the provider bytes kept in a row's `record` column."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LndRecordEncoding {
    #[doc = "One REST JSON object."]
    Json,
    #[doc = "One gRPC protobuf message."]
    Protobuf,
}

impl LndRecordEncoding {
    pub(super) const fn tag(self) -> u8 {
        match self {
            Self::Json => 1,
            Self::Protobuf => 2,
        }
    }

    pub(super) const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            1 => Some(Self::Json),
            2 => Some(Self::Protobuf),
            _ => None,
        }
    }
}

#[doc = "The provider's own encoding of one record, replaced whenever the source answers again."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndRecordBytes {
    #[doc = "Wire format of `bytes`."]
    pub encoding: LndRecordEncoding,
    #[doc = "Exact provider bytes of the single record."]
    pub bytes: Vec<u8>,
}

#[doc = "Settlement state of an invoice as the node reports it."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LndInvoiceState {
    #[doc = "Created and not yet paid; re-read from its own add index until it settles."]
    Open,
    #[doc = "Paid in full."]
    Settled,
    #[doc = "Canceled or expired: never stored; this answer removes any stored row of the invoice."]
    Canceled,
    #[doc = "Held payment accepted but not settled; re-read like an open invoice."]
    Accepted,
}

impl LndInvoiceState {
    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Open => 0,
            Self::Settled => 1,
            Self::Canceled => 2,
            Self::Accepted => 3,
        }
    }

    pub(super) const OPEN_CODES: &'static str = "0, 3";

    #[doc = "Whether the archive keeps an invoice in this state; a canceled one moved no value."]
    pub(super) const fn is_stored(self) -> bool {
        !matches!(self, Self::Canceled)
    }
}

#[doc = "Progress of an outgoing payment as the node reports it."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LndPaymentState {
    #[doc = "Still in flight; re-read from its own index until it resolves."]
    InFlight,
    #[doc = "Delivered."]
    Succeeded,
    #[doc = "Failed: never stored; this answer removes any stored row of the payment."]
    Failed,
}

impl LndPaymentState {
    pub(super) const fn code(self) -> i64 {
        match self {
            Self::InFlight => 0,
            Self::Succeeded => 1,
            Self::Failed => 2,
        }
    }

    pub(super) const IN_FLIGHT_CODES: &'static str = "0";

    #[doc = "Whether the archive keeps a payment in this state; a failed one moved no value."]
    pub(super) const fn is_stored(self) -> bool {
        !matches!(self, Self::Failed)
    }
}

#[doc = "One HTLC that moved balance through one channel: a settled invoice HTLC or a succeeded payment"]
#[doc = "attempt's first hop. A record keeps one per HTLC, so a multi-part payment or invoice spread over"]
#[doc = "several channels sums exactly per channel."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndHtlc {
    #[doc = "Short channel id as the node writes it, one to 128 bytes."]
    pub channel_id: Vec<u8>,
    #[doc = "Amount that crossed the channel in millisatoshis: received for an invoice, sent with its fees for a payment."]
    pub amount_msat: u64,
}

#[doc = "One invoice keyed by the connection and the provider id."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndInvoice {
    #[doc = "Stable provider identity, one to 128 bytes."]
    pub provider_id: Vec<u8>,
    #[doc = "Payment hash, when the node reported one."]
    pub payment_hash: Option<[u8; 32]>,
    #[doc = "Settlement state."]
    pub state: LndInvoiceState,
    #[doc = "Requested amount in millisatoshis."]
    pub amount_msat: Option<u64>,
    #[doc = "Received amount in millisatoshis."]
    pub received_msat: Option<u64>,
    #[doc = "Creation time in Unix seconds."]
    pub created_at: u64,
    #[doc = "Settlement time in Unix seconds."]
    pub settled_at: Option<u64>,
    #[doc = "The node's add index, the resume key for pending invoices."]
    pub add_index: u64,
    #[doc = "The AMP set every HTLC of the invoice belongs to; none unless exactly one set is named."]
    pub amp_set_id: Option<[u8; 32]>,
    #[doc = "The payment address of an AMP invoice; stored only with `amp_set_id`."]
    pub amp_payment_address: Option<[u8; 32]>,
    #[doc = "Settled HTLCs, by the channel each arrived on."]
    pub htlcs: Vec<LndHtlc>,
    #[doc = "Provider bytes."]
    pub record: LndRecordBytes,
}

#[doc = "One outgoing payment keyed by the connection and the provider id."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndPayment {
    #[doc = "Stable provider identity, one to 128 bytes."]
    pub provider_id: Vec<u8>,
    #[doc = "Payment hash, when the node reported one."]
    pub payment_hash: Option<[u8; 32]>,
    #[doc = "CLN native payment group, retained as an unsigned 64-bit source identity."]
    pub group_id: Option<u64>,
    #[doc = "CLN native payment part, including the explicit zero part identity."]
    pub part_id: Option<u64>,
    #[doc = "Progress state."]
    pub state: LndPaymentState,
    #[doc = "Requested amount in millisatoshis."]
    pub amount_msat: Option<u64>,
    #[doc = "Amount sent in millisatoshis."]
    pub sent_msat: Option<u64>,
    #[doc = "Routing fee in millisatoshis."]
    pub fee_msat: Option<u64>,
    #[doc = "Creation time in Unix seconds."]
    pub created_at: u64,
    #[doc = "Resolution time in Unix seconds."]
    pub completed_at: Option<u64>,
    #[doc = "The node's payment index, the resume key for in-flight payments."]
    pub payment_index: u64,
    #[doc = "Succeeded attempts, by the channel each left through."]
    pub htlcs: Vec<LndHtlc>,
    #[doc = "Provider bytes."]
    pub record: LndRecordBytes,
}

#[doc = "Settlement state reported by a forwarding source."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LndForwardState {
    #[doc = "The HTLC has yet to resolve."]
    Pending,
    #[doc = "The amounts were forwarded."]
    Settled,
    #[doc = "The forwarding attempt failed."]
    Failed,
}

impl LndForwardState {
    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Pending => 0,
            Self::Settled => 1,
            Self::Failed => 2,
        }
    }
}

#[doc = "One forward keyed by the connection and the provider id."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndForward {
    #[doc = "Whether the reported forward settled."]
    pub state: LndForwardState,
    #[doc = "Stable provider identity, one to 128 bytes."]
    pub provider_id: Vec<u8>,
    #[doc = "Incoming channel id."]
    pub in_channel: Option<Vec<u8>>,
    #[doc = "Outgoing channel id."]
    pub out_channel: Option<Vec<u8>>,
    #[doc = "Incoming amount in millisatoshis."]
    pub in_msat: u64,
    #[doc = "Outgoing amount in millisatoshis."]
    pub out_msat: Option<u64>,
    #[doc = "Fee earned in millisatoshis."]
    pub fee_msat: Option<u64>,
    #[doc = "Time the forward was received, Unix seconds."]
    pub received_at: u64,
    #[doc = "Time the forward resolved, Unix seconds."]
    pub resolved_at: Option<u64>,
    #[doc = "Provider timestamp in nanoseconds, the forward cursor's ordering key."]
    pub timestamp_ns: u64,
    #[doc = "Provider bytes."]
    pub record: LndRecordBytes,
}

#[doc = "Whether a channel snapshot row describes an open or a closed channel."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LndChannelState {
    #[doc = "Currently open."]
    Open,
    #[doc = "Closed."]
    Closed,
}

impl LndChannelState {
    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Open => 0,
            Self::Closed => 1,
        }
    }
}

#[doc = "One channel from a current-state snapshot."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndChannel {
    #[doc = "Stable provider identity, one to 128 bytes."]
    pub provider_id: Vec<u8>,
    #[doc = "Funding transaction."]
    pub funding_txid: Txid,
    #[doc = "Funding output index."]
    pub funding_vout: u32,
    #[doc = "Capacity in satoshis."]
    pub capacity_sat: Option<u64>,
    #[doc = "Height the channel opened at."]
    pub opened_height: Option<u32>,
    #[doc = "Height the channel closed at."]
    pub closed_height: Option<u32>,
    #[doc = "Closing transaction."]
    pub closing_txid: Option<Txid>,
    #[doc = "Opening push in satoshis, known when the node reported it while the channel was open."]
    pub push_sat: Option<u64>,
    #[doc = "Short channel id as the node writes it in HTLC and forward records, when the row reports one."]
    pub channel_id: Option<Vec<u8>>,
    #[doc = "Provider bytes."]
    pub record: LndRecordBytes,
}

#[doc = "A complete answer for one channel state; it replaces every stored row of that state."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndChannelSnapshot {
    #[doc = "Which state the snapshot covers."]
    pub state: LndChannelState,
    #[doc = "Every channel the node reported in that state."]
    pub channels: Vec<LndChannel>,
}

#[doc = "The node's ownership answer for one output of a confirmed wallet transaction."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LndOutputAssertion {
    #[doc = "Transaction holding the output."]
    pub txid: Txid,
    #[doc = "Output index."]
    pub vout: u32,
    #[doc = "Whether the node reported the output as one of its wallet addresses."]
    pub owned: bool,
    #[doc = "Confirmation height of the transaction."]
    pub height: u32,
}

#[doc = "The node's ownership answer for one input of a confirmed wallet transaction."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LndInputAssertion {
    #[doc = "Transaction holding the input."]
    pub txid: Txid,
    #[doc = "Input index."]
    pub vin: u32,
    #[doc = "Whether the node reported the spent output as one of its own."]
    pub owned: bool,
    #[doc = "Confirmation height of the transaction."]
    pub height: u32,
}

#[doc = "What the node reported about the block and time of one confirmed wallet transaction."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LndWalletRow {
    #[doc = "Transaction the row describes."]
    pub txid: Txid,
    #[doc = "Confirmation height."]
    pub height: u32,
    #[doc = "Block hash, when the node reported one."]
    pub block_hash: Option<[u8; 32]>,
    #[doc = "Transaction time in Unix seconds, when the node reported one."]
    pub timestamp: Option<u64>,
}
