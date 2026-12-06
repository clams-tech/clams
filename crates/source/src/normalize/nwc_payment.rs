#![doc = "NWC payment facts."]
use super::{
    DatasetKind, EntityStatus, NormalizeError, NwcPaymentDirection, NwcPaymentEligibility,
    NwcPaymentState, NwcPaymentType, SourceProtocol, eligibility, encode_component, hex,
};
use crate::nwc::{
    Direction, LegacyBolt11Record, PaymentDetails, PaymentRecord, PaymentState, PaymentType,
};
use serde::{Deserialize, Serialize};
use std::fmt;

#[doc = r" One NWC payment fact derived from a retained list row or lookup response."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NwcPaymentFact {
    #[doc = r" Native transaction ID, or a provisional legacy BOLT11 key."]
    pub transaction_id: String,
    #[doc = r" Provider direction observation."]
    pub direction: NwcPaymentDirection,
    #[doc = r" Provider lifecycle observation."]
    pub state: NwcPaymentState,
    #[doc = r" Provider payment-type observation."]
    pub payment_type: NwcPaymentType,
    #[doc = r" Exact payment principal observation in millisatoshis."]
    pub amount_msat: u64,
    #[doc = r" Exact attributed fee; missing remains unknown while zero is present."]
    pub fees_paid_msat: Option<u64>,
    #[doc = r" Native creation second, never a settlement substitute."]
    pub created_at: u64,
    #[doc = r" Optional provider update observation, never a source revision."]
    pub updated_at: Option<u64>,
    #[doc = r" Optional provider expiration observation."]
    pub expires_at: Option<u64>,
    #[doc = r" Native settlement second when supplied."]
    pub settled_at: Option<u64>,
    #[doc = r" BOLT11 payment hash used only for correlation."]
    pub payment_hash: Option<[u8; 32]>,
    #[doc = r" Optional hash-checked BOLT11 preimage."]
    pub preimage: Option<[u8; 32]>,
    #[doc = r" Optional invoice or payment description text from the wallet service."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl NwcPaymentFact {
    #[doc = r" Recomputes exact-journal eligibility from the retained native fields."]
    #[must_use]
    pub fn eligibility(&self) -> NwcPaymentEligibility {
        eligibility(
            &self.direction,
            &self.state,
            &self.payment_type,
            self.amount_msat,
            self.fees_paid_msat,
            self.settled_at,
            self.payment_hash,
        )
    }

    #[doc = r" Canonical entity status without inventing a rank for unsupported states."]
    #[must_use]
    pub fn entity_status(&self) -> EntityStatus {
        if matches!(self.eligibility(), NwcPaymentEligibility::Eligible) {
            return EntityStatus::Complete;
        }
        match &self.state {
            NwcPaymentState::Pending | NwcPaymentState::Accepted => EntityStatus::Pending,
            NwcPaymentState::Failed | NwcPaymentState::Expired | NwcPaymentState::Canceled => {
                EntityStatus::Failed
            }
            NwcPaymentState::Settled | NwcPaymentState::Unsupported(_) => EntityStatus::Unresolved,
        }
    }
}

impl fmt::Debug for NwcPaymentFact {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NwcPaymentFact")
            .field("eligibility", &self.eligibility())
            .finish_non_exhaustive()
    }
}

fn legacy_key(record: &LegacyBolt11Record) -> String {
    let direction = match &record.direction {
        Direction::Incoming => "incoming".to_owned(),
        Direction::Outgoing => "outgoing".to_owned(),
        Direction::Unsupported(value) => format!("unsupported:{}", encode_component(value)),
    };
    format!(
        "legacy-bolt11:{direction}:{}:{}",
        hex(&record.payment_hash.to_byte_array()),
        record.created_at.value()
    )
}

pub(super) fn legacy_payment_fact(record: LegacyBolt11Record) -> NwcPaymentFact {
    let transaction_id = legacy_key(&record);
    let direction = match record.direction {
        Direction::Incoming => NwcPaymentDirection::Incoming,
        Direction::Outgoing => NwcPaymentDirection::Outgoing,
        Direction::Unsupported(value) => NwcPaymentDirection::Unsupported(value),
    };
    let state = record.state.unwrap_or(if record.settled_at.is_some() {
        PaymentState::Settled
    } else {
        PaymentState::Pending
    });
    let state = match state {
        PaymentState::Pending => NwcPaymentState::Pending,
        PaymentState::Accepted => NwcPaymentState::Accepted,
        PaymentState::Settled => NwcPaymentState::Settled,
        PaymentState::Failed => NwcPaymentState::Failed,
        PaymentState::Expired => NwcPaymentState::Expired,
        PaymentState::Canceled => NwcPaymentState::Canceled,
        PaymentState::Unsupported(value) => NwcPaymentState::Unsupported(value),
    };
    NwcPaymentFact {
        transaction_id,
        direction,
        state,
        payment_type: NwcPaymentType::Bolt11,
        amount_msat: record.amount.value(),
        fees_paid_msat: record.fees_paid.map(crate::nwc::Millisatoshi::value),
        created_at: record.created_at.value(),
        updated_at: None,
        expires_at: record.expires_at.map(crate::nwc::UnixSeconds::value),
        settled_at: record.settled_at.map(crate::nwc::UnixSeconds::value),
        payment_hash: Some(record.payment_hash.to_byte_array()),
        preimage: record.preimage.map(crate::nwc::Preimage::to_byte_array),
        description: None,
    }
}

pub(super) fn payment_fact(record: PaymentRecord) -> NwcPaymentFact {
    let direction = match record.direction {
        Direction::Incoming => NwcPaymentDirection::Incoming,
        Direction::Outgoing => NwcPaymentDirection::Outgoing,
        Direction::Unsupported(value) => NwcPaymentDirection::Unsupported(value),
    };
    let state = match record.state {
        PaymentState::Pending => NwcPaymentState::Pending,
        PaymentState::Accepted => NwcPaymentState::Accepted,
        PaymentState::Settled => NwcPaymentState::Settled,
        PaymentState::Failed => NwcPaymentState::Failed,
        PaymentState::Expired => NwcPaymentState::Expired,
        PaymentState::Canceled => NwcPaymentState::Canceled,
        PaymentState::Unsupported(value) => NwcPaymentState::Unsupported(value),
    };
    let payment_type = match record.payment_type {
        PaymentType::Bolt11 => NwcPaymentType::Bolt11,
        PaymentType::Unsupported(value) => NwcPaymentType::Unsupported(value),
    };
    let (payment_hash, preimage, description) = match record.details {
        PaymentDetails::Bolt11(details) => (
            Some(details.payment_hash.to_byte_array()),
            details.preimage.map(crate::nwc::Preimage::to_byte_array),
            details.description.filter(|text| !text.is_empty()),
        ),
        PaymentDetails::Unsupported => (None, None, None),
    };
    let amount_msat = record.amount.value();
    let fees_paid_msat = record.fees_paid.map(crate::nwc::Millisatoshi::value);
    let settled_at = record.settled_at.map(crate::nwc::UnixSeconds::value);
    NwcPaymentFact {
        transaction_id: record.transaction_id.as_str().to_owned(),
        direction,
        state,
        payment_type,
        amount_msat,
        fees_paid_msat,
        created_at: record.created_at.value(),
        updated_at: record.updated_at.map(crate::nwc::UnixSeconds::value),
        expires_at: record.expires_at.map(crate::nwc::UnixSeconds::value),
        settled_at,
        payment_hash,
        preimage,
        description,
    }
}

pub(super) const fn unsupported_unbound() -> NormalizeError {
    NormalizeError::UnsupportedRecord {
        protocol: SourceProtocol::Nwc,
        dataset: DatasetKind::Payments,
        detail: "NWC lookup decoding requires exact durable request binding",
    }
}
