#![doc = "Funder roles in node-wallet channel funding."]
use clams_journal::{
    bitcoin::{InputPurpose, OutputPurpose, Ownership, ResolvedBitcoinTransaction},
    channel::{
        ChannelId, FeeAllocation, FeeSource, FeeTreatment, InputDisposition, InputRole,
        OutputDisposition, OutputRole,
    },
};
use clams_ledger::ConnectionId;

use super::transaction::Reviewable;
use super::types::{
    NodeWalletFundingError, NodeWalletFundingReviewReason,
    NodeWalletTransactionReview as TransactionReview,
};

#[doc = r" Who the node reports funded a channel's opening transaction."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Funders {
    #[doc = r" This wallet alone; every input and change output is its own."]
    Wallet(ConnectionId),
    #[doc = r" A peer outside the accounting scope; no value is owned."]
    Peer,
    #[doc = r" This wallet and a peer outside the accounting scope together."]
    Both(ConnectionId),
}

impl Funders {
    pub(super) const fn from_wallet(wallet: Option<ConnectionId>) -> Self {
        match wallet {
            Some(wallet) => Self::Wallet(wallet),
            None => Self::Peer,
        }
    }

    pub(super) const fn wallet(self) -> Option<ConnectionId> {
        match self {
            Self::Wallet(wallet) | Self::Both(wallet) => Some(wallet),
            Self::Peer => None,
        }
    }

    fn owns(self, ownership: Ownership) -> Option<ConnectionId> {
        match (self.wallet(), ownership) {
            (Some(wallet), Ownership::Owned(owner)) if wallet == owner => Some(wallet),
            (
                Some(_) | None,
                Ownership::Owned(_) | Ownership::OutsideScope | Ownership::Unknown,
            ) => None,
        }
    }

    const fn peer_may_own(self, ownership: Ownership) -> bool {
        matches!(self, Self::Peer | Self::Both(_))
            && matches!(ownership, Ownership::OutsideScope | Ownership::Unknown)
    }
}

fn unsupported_ownership<T>() -> Reviewable<T> {
    Err(NodeWalletFundingReviewReason::Transaction(
        TransactionReview::UnsupportedFunderOwnership,
    ))
}

pub(super) fn resolve_inputs(
    transaction: &ResolvedBitcoinTransaction,
    funders: Funders,
) -> Result<Reviewable<(u64, Vec<InputDisposition>)>, NodeWalletFundingError> {
    let mut input_total = 0_u64;
    let mut inputs = Vec::with_capacity(transaction.inputs().len());
    for input in transaction.inputs() {
        if matches!(input.purpose(), InputPurpose::Specialized(_)) {
            return Ok(Err(NodeWalletFundingReviewReason::Transaction(
                TransactionReview::UnsupportedTransactionRole {
                    location: format!("input {}", input.previous_output()),
                },
            )));
        }
        let owner = funders.owns(input.ownership());
        if input.purpose() == InputPurpose::Unknown
            && owner.is_none()
            && !funders.peer_may_own(input.ownership())
        {
            return Ok(unsupported_ownership());
        }
        let Some(amount_sats) = input.amount_sats() else {
            return Ok(Err(NodeWalletFundingReviewReason::Transaction(
                TransactionReview::MissingInputAmount {
                    previous_output: input.previous_output(),
                },
            )));
        };
        input_total = input_total
            .checked_add(amount_sats)
            .ok_or(NodeWalletFundingError::AmountOverflow)?;
        let role = match (owner, funders.peer_may_own(input.ownership())) {
            (Some(wallet), _) => InputRole::Wallet(wallet),
            (None, true) => InputRole::External,
            (None, false) => return Ok(unsupported_ownership()),
        };
        inputs.push(InputDisposition {
            previous_output: input.previous_output(),
            role,
        });
    }
    Ok(Ok((input_total, inputs)))
}

pub(super) fn resolve_outputs(
    transaction: &ResolvedBitcoinTransaction,
    channels: &std::collections::BTreeMap<u32, ChannelId>,
    funders: Funders,
) -> Result<Reviewable<(u64, Vec<OutputDisposition>)>, NodeWalletFundingError> {
    let mut output_total = 0_u64;
    let mut outputs = Vec::with_capacity(transaction.outputs().len());
    let mut funded = 0_usize;
    for output in transaction.outputs() {
        output_total = output_total
            .checked_add(output.amount_sats())
            .ok_or(NodeWalletFundingError::AmountOverflow)?;
        let funding = channels.get(&output.vout());
        let role = match (funding, output.purpose()) {
            (
                Some(channel_id),
                OutputPurpose::Specialized(
                    clams_journal::bitcoin::SpecializedPurpose::ChannelFunding,
                ),
            ) => {
                funded = funded.saturating_add(1);
                OutputRole::Funding(channel_id.clone())
            }
            (Some(_), _) => {
                return Ok(Err(NodeWalletFundingReviewReason::FundingOutputMissing));
            }
            (None, OutputPurpose::Specialized(_)) => {
                return Ok(Err(NodeWalletFundingReviewReason::Transaction(
                    TransactionReview::UnsupportedTransactionRole {
                        location: format!("output {}", output.vout()),
                    },
                )));
            }
            (None, OutputPurpose::Burn) => OutputRole::Unspendable,
            (None, purpose @ (OutputPurpose::Unknown | OutputPurpose::Ordinary)) => {
                let unknown = purpose == OutputPurpose::Unknown;
                match (
                    funders.owns(output.ownership()),
                    funders.peer_may_own(output.ownership()),
                ) {
                    (Some(wallet), _) if !unknown || output.amount_sats() > 0 => {
                        OutputRole::Wallet(wallet)
                    }
                    (None, true) => OutputRole::External,
                    (Some(_), _) | (None, false) => return Ok(unsupported_ownership()),
                }
            }
        };
        outputs.push(OutputDisposition {
            vout: output.vout(),
            role,
        });
    }
    if funded != channels.len() {
        return Ok(Err(NodeWalletFundingReviewReason::FundingOutputMissing));
    }
    Ok(Ok((output_total, outputs)))
}

pub(super) fn fee_allocations(
    fee_sats: u64,
    funders: Funders,
) -> Result<Vec<FeeAllocation>, NodeWalletFundingError> {
    if fee_sats == 0 {
        return Ok(Vec::new());
    }
    let amount_msats = fee_sats
        .checked_mul(1_000)
        .ok_or(NodeWalletFundingError::AmountOverflow)?;
    Ok(vec![FeeAllocation {
        source: funders
            .wallet()
            .map_or(FeeSource::External, FeeSource::Wallet),
        treatment: FeeTreatment::Mining,
        amount_msats,
    }])
}
