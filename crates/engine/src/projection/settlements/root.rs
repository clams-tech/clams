#![doc = " Root-wide reconciliation of native payment and invoice hash candidates."]

use super::{ArchivedSettlementFact, ArchivedSettlementRecord};
use crate::projection::ProjectionError;
use clams_chart::ChartOfAccounts;
use clams_journal::lightning::{LightningGroupKey, Network};
use clams_journal::rules::{AccountRules, RuleConfig};
use clams_ledger::{AssetId, ConnectionId};
use std::str::FromStr as _;

mod candidates;
mod emit;
mod identity;
mod nwc;

pub(in crate::projection) use emit::{GroupOptions, emit_group};

pub(in crate::projection) struct RootLightningOptions {
    network: Network,
    asset: AssetId,
    rules: AccountRules,
}

impl RootLightningOptions {
    pub(in crate::projection) fn standard_v1(
        network: Network,
        asset: AssetId,
        wallets: &[ConnectionId],
        (chart, user_rules): (&ChartOfAccounts, RuleConfig),
    ) -> Result<Self, ProjectionError> {
        let rules = clams_core::build_standard_lightning_rules(chart, wallets, user_rules)
            .map_err(ProjectionError::StandardRules)?;
        Ok(Self {
            network,
            asset,
            rules,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum NativeKind {
    Payment,
    Invoice,
    Forward,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct NativeIdentity {
    kind: NativeKind,
    wallet: ConnectionId,
    source_id: String,
}

fn outcome_records<'a>(
    key: &LightningGroupKey,
    network: Network,
    correlation: &str,
    records: &'a [ArchivedSettlementRecord],
) -> Result<Vec<&'a ArchivedSettlementRecord>, ProjectionError> {
    let Some(identity) = source_identity(key, network, correlation)? else {
        return Ok(records.iter().collect());
    };
    let selected = records
        .iter()
        .filter(|record| {
            let (kind, source_id) = match &record.fact {
                ArchivedSettlementFact::Payment(_) => {
                    (NativeKind::Payment, record.source_id.as_str())
                }
                ArchivedSettlementFact::Invoice(_)
                | ArchivedSettlementFact::NwcIncomingReceipt { .. } => {
                    (NativeKind::Invoice, record.source_id.as_str())
                }
                ArchivedSettlementFact::NwcPayment(fact) => match &fact.direction {
                    clams_source::NwcPaymentDirection::Outgoing => {
                        (NativeKind::Payment, fact.transaction_id.as_str())
                    }
                    clams_source::NwcPaymentDirection::Incoming
                    | clams_source::NwcPaymentDirection::Unsupported(_) => {
                        (NativeKind::Invoice, record.source_id.as_str())
                    }
                },
            };
            let Ok(wallet) = ConnectionId::from_str(&record.connection_id) else {
                return false;
            };
            kind == identity.kind && wallet == identity.wallet && source_id == identity.source_id
        })
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err(ProjectionError::InvalidRequest(
            "Lightning source outcome has no captured matching record",
        ));
    }
    Ok(selected)
}

fn source_identity(
    key: &LightningGroupKey,
    network: Network,
    correlation: &str,
) -> Result<Option<NativeIdentity>, ProjectionError> {
    let identity = match key {
        LightningGroupKey::Settlement {
            network: outcome_network,
            correlation: outcome_correlation,
        } => {
            if *outcome_network != network || outcome_correlation.to_string() != correlation {
                return Err(ProjectionError::InvalidRequest(
                    "Lightning settlement outcome does not match its root bucket",
                ));
            }
            return Ok(None);
        }
        LightningGroupKey::PaymentSource {
            network: outcome_network,
            wallet,
            id,
        } => {
            if *outcome_network != network {
                return Err(ProjectionError::InvalidRequest(
                    "Lightning payment outcome network does not match its root bucket",
                ));
            }
            NativeIdentity {
                kind: NativeKind::Payment,
                wallet: *wallet,
                source_id: id.as_str().to_owned(),
            }
        }
        LightningGroupKey::InvoiceSource {
            network: outcome_network,
            wallet,
            id,
        } => {
            if *outcome_network != network {
                return Err(ProjectionError::InvalidRequest(
                    "Lightning invoice outcome network does not match its root bucket",
                ));
            }
            NativeIdentity {
                kind: NativeKind::Invoice,
                wallet: *wallet,
                source_id: id.as_str().to_owned(),
            }
        }
        LightningGroupKey::Forward {
            network: outcome_network,
            wallet,
            id,
        } => {
            if *outcome_network != network {
                return Err(ProjectionError::InvalidRequest(
                    "Lightning forward outcome network does not match its root bucket",
                ));
            }
            NativeIdentity {
                kind: NativeKind::Forward,
                wallet: *wallet,
                source_id: id.as_str().to_owned(),
            }
        }
    };
    Ok(Some(identity))
}
