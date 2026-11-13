#![doc = "Reconciliation of per-source Lightning facts into settlement groups with review and skip outcomes."]
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use ::bitcoin::Network;
use clams_ledger::{ConnectionId, JournalId};

use super::facts::{
    AmpSetId, CorrelationGroupId, ForwardId, InternalRoutingFee, InvoiceId, PaymentAddress,
    PaymentHash, PaymentId, SettledForward, SettledInvoice, SettledPayment, SettlementCorrelation,
    SettlementLinkId, SettlementRail, UnresolvedEndpointIdentity, UnresolvedSettlementEndpoint,
};

mod keys;
use keys::CorrelationKey;
use keys::ForwardSourceKey;
use keys::InvoiceSourceKey;
pub use keys::LightningActivity;
pub use keys::LightningGroupKey;
pub use keys::LightningReconcileOutcome;
pub use keys::LightningReviewReason;
pub use keys::LightningSkipReason;
use keys::PaymentSourceKey;
pub use keys::ResolvedLightningActivity;
use keys::RoutingClaims;
pub use keys::SettlementAttribution;
use keys::SettlementGroup;

mod collect;
pub use collect::reconcile_lightning;
pub use collect::reconcile_lightning_with_presence;

mod matching;
use matching::add_invoice;
use matching::add_routing_claims;
use matching::correlation_key;
use matching::resolve_settlement_group;
use matching::routing_claims;

mod presence;
use presence::{CorrelationPresence, collect_presence};

mod attribution;
use attribution::checked_sum;
use attribution::invoice_source_group_key;
use attribution::needs_review;
use attribution::payment_source_group_key;
use attribution::resolve;
use attribution::resolved_forward;
use attribution::source_attribution;
use attribution::unique_wallets;
