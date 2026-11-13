#![doc = "Entity kinds of source records."]
use super::{Deserialize, Serialize};

#[doc = r" A canonical entity kind kept distinct across Lightning participant roles."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    #[doc = r" A Lightning outgoing payment."]
    LightningPayment,
    #[doc = r" A Lightning incoming invoice."]
    LightningInvoice,
    #[doc = r" One outgoing Lightning payment attempt."]
    LightningPaymentAttempt,
    #[doc = r" One independently observed outgoing Lightning payment part."]
    LightningPaymentPart,
    #[doc = r" One incoming Lightning invoice HTLC."]
    LightningInvoiceHtlc,
    #[doc = r" A Lightning forwarding event."]
    LightningForward,
    #[doc = r" A Lightning channel."]
    LightningChannel,
    #[doc = r" One Core Lightning native coin-movement assertion."]
    LightningNativeMovement,
    #[doc = r" An on-chain transaction."]
    OnchainTransaction,
    #[doc = r" One transaction output identified by network outpoint."]
    OnchainOutput,
    #[doc = r" One network-scoped on-chain address."]
    OnchainAddress,
}

impl EntityKind {
    #[doc = r" Returns the stable persistence and API spelling for this canonical kind."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LightningPayment => "lightning-payment",
            Self::LightningInvoice => "lightning-invoice",
            Self::LightningPaymentAttempt => "lightning-payment-attempt",
            Self::LightningPaymentPart => "lightning-payment-part",
            Self::LightningInvoiceHtlc => "lightning-invoice-htlc",
            Self::LightningForward => "lightning-forward",
            Self::LightningChannel => "lightning-channel",
            Self::LightningNativeMovement => "lightning-native-movement",
            Self::OnchainTransaction => "onchain-transaction",
            Self::OnchainOutput => "onchain-output",
            Self::OnchainAddress => "onchain-address",
        }
    }
}

#[doc = r" Resolution status for current canonical facts."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityStatus {
    #[doc = r" Complete and usable evidence."]
    Complete,
    #[doc = r" A protocol operation remains pending."]
    Pending,
    #[doc = r" The protocol operation failed."]
    Failed,
    #[doc = r" Evidence is missing or contradictory."]
    Unresolved,
    #[doc = r" Every current contribution is explicitly absent."]
    Absent,
}

#[doc = r" The accounting-relevant relationship of a connection to an entity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributionRole {
    #[doc = r" The connection observed the entity without stronger ownership evidence."]
    Observer,
    #[doc = r" The connection supplied owned-wallet evidence."]
    Owned,
    #[doc = r" The connection acted as the incoming participant."]
    Incoming,
    #[doc = r" The connection acted as the outgoing participant."]
    Outgoing,
    #[doc = r" The connection routed between incoming and outgoing peers."]
    Forwarder,
}
