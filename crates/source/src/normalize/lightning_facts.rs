#![doc = "Normalized Lightning payment facts and source limits."]
use super::{Deserialize, EntityStatus, ExactAmount, Serialize, Timestamp};

#[doc = r" Caller-owned limits for pure source decoding and fanout."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLimits {
    #[doc = r" Maximum original record size."]
    pub max_payload_bytes: u64,
    #[doc = r" Maximum normalized canonical fact size."]
    pub max_fact_bytes: u64,
    #[doc = r" Maximum provenance, attribution, and relationship edges per observation."]
    pub max_edges: usize,
}

impl SourceLimits {
    #[doc = r" Constructs caller-owned source decoding and fanout limits."]
    #[must_use]
    pub const fn new(max_payload_bytes: u64, max_fact_bytes: u64, max_edges: usize) -> Self {
        Self {
            max_payload_bytes,
            max_fact_bytes,
            max_edges,
        }
    }
}

#[doc = r" A decoded outgoing Lightning payment."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentFact {
    #[doc = r" Positive native LND payment index. An unindexed imported payment uses its source record identity."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment_index: Option<u64>,
    #[doc = r" Payment hash bytes."]
    pub payment_hash: [u8; 32],
    #[doc = r" Optional basic-MPP payment address retained as correlation evidence."]
    pub payment_address: Option<[u8; 32]>,
    #[doc = r" Source payment group when the protocol exposes it."]
    pub group_id: Option<u64>,
    #[doc = r" Intended principal, economically delivered only when complete."]
    pub principal: ExactAmount,
    #[doc = r" Fees from successful attempts."]
    pub fee: ExactAmount,
    #[doc = r" Principal plus successful-attempt fees; an outflow only when complete."]
    pub gross: ExactAmount,
    #[doc = r" Creation time."]
    pub created_at: Timestamp,
    #[doc = r" Completion time when terminal."]
    pub completed_at: Option<Timestamp>,
    #[doc = r" Current protocol status."]
    pub status: EntityStatus,
    #[doc = r" Validated payment preimage when at least one attempt has succeeded."]
    pub preimage: Option<[u8; 32]>,
    #[doc = r" Static encoded payment request when exposed."]
    pub payment_request: Option<String>,
    #[doc = r" Optional payment description or memo retained from the source record."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[doc = r" Optional source-assigned payment label retained from the source record."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[doc = r" Distinct payment attempts preserved in stable source order."]
    pub attempts: Vec<PaymentAttemptFact>,
}

#[doc = r" One independently observed Core Lightning outgoing HTLC part."]
#[doc = r""]
#[doc = r" This fact is partial-coverage evidence. Its payment hash, group, and part"]
#[doc = r" identify native lineage but do not establish a whole payment or authorize"]
#[doc = r" invoice correlation."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedPaymentPartFact {
    #[doc = r" Positive native creation identity."]
    pub created_index: u64,
    #[doc = r" Native payment hash, retained as provenance and preimage evidence."]
    pub payment_hash: [u8; 32],
    #[doc = r" Native attempt group identifier."]
    pub group_id: u64,
    #[doc = r" Native part number; an omitted `partid` is zero."]
    pub part_id: u64,
    #[doc = r" Delivered principal when known; absence must not be interpreted as zero."]
    pub principal: Option<ExactAmount>,
    #[doc = r" Exact amount sent for this part, including its routing fee."]
    pub amount_sent: ExactAmount,
    #[doc = r" Native creation time."]
    pub created_at: Timestamp,
    #[doc = r" Native completion time when exposed."]
    pub completed_at: Option<Timestamp>,
    #[doc = r" Current native status of this part."]
    pub status: EntityStatus,
    #[doc = r" Payment preimage when exposed; complete facts are hash-checked."]
    pub preimage: Option<[u8; 32]>,
    #[doc = r" Description retained from the source record when exposed."]
    pub description: Option<String>,
    #[doc = r" Source-assigned payment label when exposed."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[doc = r" One source payment attempt retained beneath its aggregate payment."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentAttemptFact {
    #[doc = r" Source attempt or part identifier."]
    pub attempt_id: u64,
    #[doc = r" Route receiver principal, proposed until this attempt succeeds."]
    pub principal: ExactAmount,
    #[doc = r" Route fee, proposed until this attempt succeeds."]
    pub fee: ExactAmount,
    #[doc = r" Route gross including its proposed fee."]
    pub gross: ExactAmount,
    #[doc = r" Positive native attempt start time."]
    pub started_at: Timestamp,
    #[doc = r" Attempt resolution time when exposed."]
    pub resolved_at: Option<Timestamp>,
    #[doc = r" Attempt protocol status."]
    pub status: EntityStatus,
    #[doc = r" Successful attempt preimage after payment-hash validation."]
    pub preimage: Option<[u8; 32]>,
    #[doc = r" Basic-MPP payment address from the final hop when exposed."]
    pub payment_address: Option<[u8; 32]>,
    #[doc = r" Basic-MPP total principal from the final hop when exposed."]
    pub mpp_total_amount: Option<ExactAmount>,
    #[doc = r" Decimal short channel id of the first hop: the channel `gross` left."]
    pub first_hop_channel: String,
}

#[doc = r" Source evidence for the rail used to settle an invoice."]
#[doc = r""]
#[doc = r" An on-chain outpoint identifies the daemon's asserted payment output. It"]
#[doc = r" does not establish output ownership, confirmation or accounting treatment."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum InvoiceSettlementRail {
    #[doc = r" Ordinary Lightning invoice semantics."]
    Lightning,
    #[doc = r" The daemon reports payment at an exact on-chain outpoint."]
    Onchain {
        #[doc = r" Native correspondence evidence, not Bitcoin accounting authority."]
        paid_outpoint: super::OnchainOutpointFact,
    },
}

#[doc = r" A decoded incoming invoice with explicit settlement-rail evidence."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceFact {
    #[doc = r" Payment hash bytes."]
    pub payment_hash: [u8; 32],
    #[doc = r" Optional AMP payment address."]
    pub payment_address: Option<[u8; 32]>,
    #[doc = r" Requested amount for fixed-value invoices."]
    pub amount: Option<ExactAmount>,
    #[doc = r" Amount actually received."]
    pub amount_received: ExactAmount,
    #[doc = r" Invoice creation time when provided."]
    pub created_at: Option<Timestamp>,
    #[doc = r" Settlement time when paid."]
    pub settled_at: Option<Timestamp>,
    #[doc = r" Current protocol status."]
    pub status: EntityStatus,
    #[doc = r" Source-native settlement rail; never inferred from the payment request."]
    pub settlement_rail: InvoiceSettlementRail,
    #[doc = r" Description or memo retained from the source record when exposed."]
    pub description: Option<String>,
    #[doc = r" Source-assigned invoice label (e.g. CLN invoice label) when exposed."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[doc = r" Distinct incoming HTLCs, including AMP set identity."]
    pub htlcs: Vec<InvoiceHtlcFact>,
}

#[doc = r" One source invoice HTLC retained beneath its aggregate invoice."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceHtlcFact {
    #[doc = r" Incoming channel identifier."]
    pub channel_id: String,
    #[doc = r" Channel-scoped HTLC index."]
    pub htlc_index: u64,
    #[doc = r" This HTLC's amount."]
    pub amount: ExactAmount,
    #[doc = r" Total MPP amount when exposed."]
    pub mpp_total_amount: Option<ExactAmount>,
    #[doc = r" AMP set identifier, distinct from the payment hash and payment address."]
    pub amp_set_id: Option<[u8; 32]>,
    #[doc = r" AMP child index when exposed."]
    pub amp_child_index: Option<u32>,
    #[doc = r" Acceptance time when exposed."]
    pub accepted_at: Option<Timestamp>,
    #[doc = r" Resolution time when exposed."]
    pub resolved_at: Option<Timestamp>,
    #[doc = r" HTLC protocol status."]
    pub status: EntityStatus,
}

#[doc = r" A decoded aggregate Lightning forwarding event."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardFact {
    #[doc = r" Incoming channel identifier."]
    pub incoming_channel: String,
    #[doc = r" Outgoing channel identifier."]
    pub outgoing_channel: String,
    #[doc = r" Incoming HTLC identifier when exposed."]
    pub incoming_htlc_id: Option<u64>,
    #[doc = r" Outgoing HTLC identifier when exposed."]
    pub outgoing_htlc_id: Option<u64>,
    #[doc = r" Incoming amount."]
    pub amount_in: ExactAmount,
    #[doc = r" Outgoing amount."]
    pub amount_out: ExactAmount,
    #[doc = r" Earned routing fee."]
    pub fee: ExactAmount,
    #[doc = r" Receipt time when the source distinguishes it from resolution."]
    pub received_at: Option<Timestamp>,
    #[doc = r" Resolution time when exposed."]
    pub resolved_at: Option<Timestamp>,
    #[doc = r" Current protocol status."]
    pub status: EntityStatus,
}
