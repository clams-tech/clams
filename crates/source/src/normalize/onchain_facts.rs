#![doc = "Normalized channel and on-chain transaction facts."]
use super::{
    Deserialize, EntityKind, ExactAmount, ForwardFact, InvoiceFact, ObservedPaymentPartFact,
    PaymentFact, Serialize, SourceOrdering, SourceRecordId, Timestamp,
};

#[doc = r" Representative Lightning channel evidence."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelFact {
    #[doc = r" Source channel identifier."]
    pub channel_id: String,
    #[doc = r" Funding transaction hash when exposed."]
    pub funding_txid: Option<[u8; 32]>,
    #[doc = r" Funding output index when exposed."]
    pub funding_output_index: Option<u32>,
    #[doc = r" Remote node public key when exposed."]
    pub remote_node: Option<String>,
    #[doc = r" Channel capacity in millisatoshis."]
    pub capacity: Option<ExactAmount>,
    #[doc = r" Whether the channel is currently active."]
    pub active: Option<bool>,
    #[doc = r" Reported opening block height when exposed."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_height: Option<u32>,
    #[doc = r" Reported closing block height when exposed."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_height: Option<u32>,
    #[doc = r" Closing transaction hash when closed and exposed."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_txid: Option<[u8; 32]>,
}

#[doc = r" Representative on-chain transaction evidence."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnchainTransactionFact {
    #[doc = r" Transaction hash."]
    pub txid: [u8; 32],
    #[doc = r" Block hash when confirmed and exposed."]
    pub block_hash: Option<[u8; 32]>,
    #[doc = r" Block height when confirmed and exposed."]
    pub block_height: Option<u32>,
    #[doc = r" Confirmation count at observation time."]
    pub confirmations: Option<u32>,
    #[doc = r" Source transaction time when exposed."]
    pub timestamp: Option<Timestamp>,
    #[doc = r" Bounded previous outpoints spent by this transaction."]
    pub inputs: Vec<OnchainInputFact>,
    #[doc = r" Bounded outputs created by this transaction."]
    pub outputs: Vec<OnchainOutputFact>,
}

#[doc = r" One representative previous outpoint consumed by a transaction."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnchainInputFact {
    #[doc = r" Previous transaction hash."]
    pub previous_txid: [u8; 32],
    #[doc = r" Previous transaction output index."]
    pub previous_output_index: u32,
}

#[doc = r" One representative output created by a transaction."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnchainOutputFact {
    #[doc = r" Output index within the transaction."]
    pub output_index: u32,
    #[doc = r" Decoded destination address when the source exposes one."]
    pub address: Option<String>,
    #[doc = r" Exact output amount when exposed."]
    pub amount: Option<ExactAmount>,
}

#[doc = r" Stable network outpoint fact used by channel, output, and spend relationships."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnchainOutpointFact {
    #[doc = r" Transaction hash which created the output."]
    pub txid: [u8; 32],
    #[doc = r" Output index within the transaction."]
    pub output_index: u32,
}

#[doc = r" A protocol record decoded into one supported source fact."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "fact")]
pub enum DecodedFact {
    #[doc = r" Outgoing payment."]
    Payment(PaymentFact),
    #[doc = r" One independently observed outgoing payment part."]
    PaymentPart(ObservedPaymentPartFact),
    #[doc = r" Incoming invoice."]
    Invoice(InvoiceFact),
    #[doc = r" Forwarding event."]
    Forward(ForwardFact),
    #[doc = r" Channel evidence."]
    Channel(ChannelFact),
    #[doc = r" On-chain transaction evidence."]
    Transaction(OnchainTransactionFact),
    #[doc = r" One validated Core Lightning native coin-movement assertion."]
    NativeMovement(crate::movements::NativeMovementRecord),
}

impl DecodedFact {
    #[doc = r" Returns the canonical entity kind represented by this decoded fact."]
    #[must_use]
    pub const fn entity_kind(&self) -> EntityKind {
        match self {
            Self::Payment(_) => EntityKind::LightningPayment,
            Self::PaymentPart(_) => EntityKind::LightningPaymentPart,
            Self::Invoice(_) => EntityKind::LightningInvoice,
            Self::Forward(_) => EntityKind::LightningForward,
            Self::Channel(_) => EntityKind::LightningChannel,
            Self::Transaction(_) => EntityKind::OnchainTransaction,
            Self::NativeMovement(_) => EntityKind::LightningNativeMovement,
        }
    }
}

#[doc = r" Source metadata and fact decoded without storage or I/O."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedRecord {
    #[doc = r" Stable source record identity."]
    pub source_id: SourceRecordId,
    #[doc = r" Source ordering evidence."]
    pub source_order: Option<SourceOrdering>,
    #[doc = r" Source event time."]
    pub source_event_time: Option<Timestamp>,
    #[doc = r" Validated fact."]
    pub fact: DecodedFact,
}
