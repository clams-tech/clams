#![doc = "Settled Lightning payment, invoice and forward facts and their validated constructors."]
use std::{collections::BTreeSet, fmt};

use ::bitcoin::{Amount as BitcoinAmount, Network, OutPoint};
use clams_ledger::{ConnectionId, DateTime, Utc};
use thiserror::Error;

pub use ::bitcoin::hashes::sha256::Hash as PaymentHash;

mod opaque_ids;
pub use opaque_ids::{
    CorrelationGroupId, CorrelationGroupIdError, CorrelationGroupIdTag, ForwardId, ForwardIdError,
    ForwardIdTag, InvoiceId, InvoiceIdError, InvoiceIdTag, OpaqueId, OpaqueIdError,
    OpaqueIdRejection, OpaqueIdTag, PaymentId, PaymentIdError, PaymentIdTag, PaymentPartId,
    PaymentPartIdError, PaymentPartIdTag, SettlementLinkId, SettlementLinkIdError,
    SettlementLinkIdTag, UnresolvedEndpointId, UnresolvedEndpointIdError, UnresolvedEndpointIdTag,
};

mod identities;
pub use header::SettlementHeader;
pub use identities::AmpSetId;
pub use identities::ChannelId;
pub use identities::ChannelIdError;
use identities::MILLISATS_PER_SAT;
pub use identities::PaymentAddress;
pub use identities::SettlementCorrelation;

mod unresolved_endpoints;
pub use unresolved_endpoints::{UnresolvedEndpointIdentity, UnresolvedSettlementEndpoint};

mod htlcs;
pub use htlcs::HtlcLineage;
pub use htlcs::InvoiceHtlcPart;
pub use htlcs::PaymentHtlcPart;
pub use htlcs::SettlementAssetLocation;
pub use htlcs::SettlementRail;

mod header;
mod payment_attempts;
mod payments;
pub use payment_attempts::PaymentAttemptAmounts;
pub use payments::InternalRoutingFee;
pub use payments::SettledPayment;

mod observed_payment_parts;
pub use observed_payment_parts::ObservedPaymentPart;

mod invoices;
pub use invoices::SettledInvoice;

mod channel_fundings;
mod forwards;
pub use forwards::SettledForward;

mod validation;
pub use validation::LightningFactsError;
use validation::checked_sum;
use validation::source_journal_id;
use validation::validate_maximum;
use validation::validate_payment_amounts;
use validation::validate_positive;
use validation::validate_unique_lineage;
