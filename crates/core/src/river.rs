#![doc = r" Pure composition of retained River account activity using explicit ownership and asset bindings."]

mod movement;
mod serde_text;
mod trade;
pub use trade::RiverTradeContext;

use bitcoin::Network;
use clams_journal::transfer::{
    MAX_TRANSFER_ID_BYTES, ManagedTransferEndpoint, ManagedTransferEndpointInput,
    ManagedTransferError, TransferDirection, TransferFee,
};
use clams_ledger::{AssetId, ConnectionId, JournalId, Timestamp};
use clams_source::river::{RiverDirection, RiverReviewReason, RiverRow, RiverRowOutcome};
use serde::{Deserialize, Serialize};

#[doc = r" Caller-established ownership and BTC binding, independent of node normalization."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverStatementContext {
    #[doc = r" Logical managed account explicitly asserted to be owned by the caller."]
    #[serde(with = "serde_text")]
    pub owned_connection: ConnectionId,
    #[doc = r" Caller-established BTC asset identity, with satoshi units and msat precision."]
    #[serde(with = "serde_text")]
    pub bitcoin_asset: AssetId,
    #[doc = r" Network of the statement activity; River requires Bitcoin mainnet."]
    #[serde(with = "serde_text")]
    pub network: Network,
    #[doc = r" Explicit USD asset binding for trades."]
    pub trade: Option<RiverTradeContext>,
}

#[doc = r" One row's accounting eligibility; original row evidence must also be retained."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RiverRowComposition {
    #[doc = r" Validated endpoint whose `plan()` produces the independent managed journal."]
    Supported(ManagedTransferEndpoint),
    #[doc = r" Validated completed managed exchange transaction."]
    Trade(clams_journal::trade::ManagedTrade),
    #[doc = r" Validated single-asset cash movement or balance adjustment."]
    Movement(clams_journal::transfer::ManagedMovement),
    #[doc = r" Moves value between River sub-accounts: no journal and no issue."]
    Skipped,
    #[doc = r" Retained row cannot safely become a managed endpoint."]
    Review(RiverCompositionReview),
}

#[doc = r" Evidence gap or contradiction that prevents accounting this row."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverCompositionReview {
    #[doc = r" Source decoder's unsupported or malformed record classification."]
    Source(RiverReviewReason),
    #[doc = r" No stable nonempty provider reference was supplied."]
    MissingReference,
    #[doc = r" Provider reference exceeds the endpoint bound or is not a ledger identifier."]
    InvalidReference,
    #[doc = r" Principal plus fee overflows the exact amount range."]
    ContradictoryAmounts,
    #[doc = r" Positive receive fees do not establish that this managed account pays them."]
    AmbiguousReceiveFee,
    #[doc = r" Source time cannot be represented by the ledger."]
    InvalidTimestamp,
    #[doc = r" No valid USD asset binding distinct from the bitcoin asset."]
    InvalidTradeBinding,
}

#[doc = r" Invalid application binding or endpoint construction."]
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RiverCompositionError {
    #[doc = r" River account activity requires Bitcoin mainnet."]
    #[error("River statement context requires Bitcoin mainnet")]
    InvalidContext,
    #[doc = r" Persistence must supply a positive retained source revision."]
    #[error("River source revision must be positive")]
    InvalidRevision,
    #[doc = r" The managed planner rejected source facts."]
    #[error(transparent)]
    Endpoint(#[from] ManagedTransferError),
    #[doc = r" Invalid managed trade facts."]
    #[error(transparent)]
    Trade(#[from] clams_journal::trade::ManagedTradeError),
}

#[doc = r" Composes one retained row into an explicitly owned managed BTC endpoint."]
#[doc = r""]
#[doc = r" The caller attests ownership and BTC asset binding, and retains the original"]
#[doc = r" file, row provenance, context and positive revision. Provider references are"]
#[doc = r" namespaced by stream; the managed planner adds wallet scope."]
#[doc = r" Repeated references must be checked for"]
#[doc = r" conflicting facts by the caller before publication. No history completeness,"]
#[doc = r" counterparty ownership, on-chain confirmation or transfer match is inferred."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a non-mainnet context, zero revision or invalid managed endpoint."]
pub fn compose_river_row(
    row: &RiverRow,
    context: &RiverStatementContext,
    revision: u64,
) -> Result<RiverRowComposition, RiverCompositionError> {
    if context.network != Network::Bitcoin {
        return Err(RiverCompositionError::InvalidContext);
    }
    if revision == 0 {
        return Err(RiverCompositionError::InvalidRevision);
    }
    let transfer = match &row.outcome {
        RiverRowOutcome::Review(reason) => {
            return Ok(review(RiverCompositionReview::Source(reason.clone())));
        }
        RiverRowOutcome::Supported(transfer) => transfer,
        RiverRowOutcome::Trade(value) => return trade::compose(row, value, context, revision),
        RiverRowOutcome::Movement(value) => {
            return movement::compose(row, value, context, revision);
        }
        RiverRowOutcome::InternalTransfer => return Ok(RiverRowComposition::Skipped),
    };
    let source_id = match source_id(row) {
        Ok(source_id) => source_id,
        Err(reason) => return Ok(review(reason)),
    };
    let fee = transfer.fee_msat;
    if transfer.direction == RiverDirection::Receive && fee > 0 {
        return Ok(review(RiverCompositionReview::AmbiguousReceiveFee));
    }
    if transfer.amount_msat == 0 || transfer.amount_msat.checked_add(fee).is_none() {
        return Ok(review(RiverCompositionReview::ContradictoryAmounts));
    }
    let Some(timestamp) = Timestamp::from_timestamp(
        transfer.timestamp.seconds(),
        transfer.timestamp.nanoseconds(),
    ) else {
        return Ok(review(RiverCompositionReview::InvalidTimestamp));
    };
    let endpoint = ManagedTransferEndpoint::try_from(ManagedTransferEndpointInput {
        source_id,
        wallet_id: context.owned_connection.to_string(),
        asset_id: context.bitcoin_asset.to_string(),
        revision,
        network: context.network.to_string(),
        settled_at: timestamp.to_rfc3339(),
        direction: match transfer.direction {
            RiverDirection::Receive => TransferDirection::Deposit,
            RiverDirection::Send => TransferDirection::Withdrawal,
        },
        principal_msat: transfer.amount_msat,
        fees: if fee == 0 {
            Vec::new()
        } else {
            vec![TransferFee {
                id: "btc-fee".into(),
                amount_msat: fee,
            }]
        },
        txid: None,
        payment_hash: None,
    })?;
    Ok(RiverRowComposition::Supported(endpoint))
}

fn source_id(row: &RiverRow) -> Result<String, RiverCompositionReview> {
    let Some(reference) = row
        .reference_code
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    else {
        return Err(RiverCompositionReview::MissingReference);
    };
    if reference
        .len()
        .saturating_add("river:account-activity:".len())
        > MAX_TRANSFER_ID_BYTES
        || reference.trim() != reference
    {
        return Err(RiverCompositionReview::InvalidReference);
    }
    let source_id = format!("river:account-activity:{reference}");
    if source_id.len() > MAX_TRANSFER_ID_BYTES || JournalId::new(&source_id).is_err() {
        return Err(RiverCompositionReview::InvalidReference);
    }
    Ok(source_id)
}

const fn review(reason: RiverCompositionReview) -> RiverRowComposition {
    RiverRowComposition::Review(reason)
}
