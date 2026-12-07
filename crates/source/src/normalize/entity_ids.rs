#![doc = "Canonical entity identifiers for normalized records."]
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bitcoin::hashes::{Hash as _, sha256};

use super::{
    BitcoinNetwork, CanonicalEntityId, DecodedFact, DecodedRecord, IdentityError,
    NormalizationContext, encode_component, hex,
};

#[doc = "Compresses a full canonical identity tuple into a deterministic 25-character `ev_<22-char>` ID."]
fn short_event_id(canonical: &str) -> Result<CanonicalEntityId, IdentityError> {
    let digest = sha256::Hash::hash(canonical.as_bytes());
    let prefix = digest
        .as_byte_array()
        .get(..16)
        .ok_or(IdentityError::Empty {
            kind: "canonical entity hash",
        })?;
    let encoded = URL_SAFE_NO_PAD.encode(prefix);
    CanonicalEntityId::new(&format!("ev_{encoded}"))
}

#[doc = r" Builds the stable canonical identity for a decoded source fact."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns an identity error when a caller-supplied participant, source identity,"]
#[doc = r" or fact component cannot form a valid canonical identity."]
pub fn canonical_entity_id(
    context: &NormalizationContext,
    record: &DecodedRecord,
) -> Result<CanonicalEntityId, IdentityError> {
    let participant = encode_component(context.participant.as_str());
    let indexed_source = |index: u64| {
        if context.protocol == super::SourceProtocol::LightningCsv {
            encode_component(record.source_id.as_str())
        } else {
            index.to_string()
        }
    };
    let identity = match &record.fact {
        DecodedFact::Payment(value) => {
            let source = value.payment_index.map_or_else(
                || encode_component(record.source_id.as_str()),
                |index| format!("lnd-payment-index:{index}"),
            );
            format!(
                "ce:v1:{}:lightning-payment:{participant}:{source}",
                context.network.label()
            )
        }
        DecodedFact::PaymentPart(value) => format!(
            "ce:v1:{}:lightning-payment-part:{participant}:{}",
            context.network.label(),
            indexed_source(value.created_index)
        ),
        DecodedFact::Invoice(_) => format!(
            "ce:v1:{}:lightning-invoice:{participant}:{}",
            context.network.label(),
            encode_component(record.source_id.as_str())
        ),
        DecodedFact::Forward(_) => format!(
            "ce:v1:{}:lightning-forward:{participant}:{}",
            context.network.label(),
            encode_component(record.source_id.as_str())
        ),
        DecodedFact::NativeMovement(value) => format!(
            "ce:v1:{}:lightning-native-movement:{participant}:{}:{}",
            context.network.label(),
            match value.kind() {
                crate::movements::MovementKind::Channel => "channel",
                crate::movements::MovementKind::Chain => "chain",
            },
            indexed_source(value.created_index())
        ),
        DecodedFact::Channel(value) => {
            let (txid, output_index) =
                value
                    .funding_txid
                    .zip(value.funding_output_index)
                    .ok_or(IdentityError::Empty {
                        kind: "channel funding outpoint",
                    })?;
            return lightning_channel_id(context.network, txid, output_index);
        }
        DecodedFact::Transaction(value) => {
            return onchain_transaction_id(context.network, value.txid);
        }
    };
    short_event_id(&identity)
}

#[doc = r" Builds the stable canonical identity for an on-chain transaction."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns an identity error if the constructed identity is invalid."]
pub fn onchain_transaction_id(
    network: BitcoinNetwork,
    txid: [u8; 32],
) -> Result<CanonicalEntityId, IdentityError> {
    CanonicalEntityId::new(&format!("tx:{}:{}", network.label(), hex(&txid)))
}

fn lightning_channel_id(
    network: BitcoinNetwork,
    funding_txid: [u8; 32],
    funding_output_index: u32,
) -> Result<CanonicalEntityId, IdentityError> {
    let canonical = format!(
        "ce:v1:{}:lightning-channel:{}:{funding_output_index}",
        network.label(),
        hex(&funding_txid)
    );
    short_event_id(&canonical)
}
