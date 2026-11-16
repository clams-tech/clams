#![doc = "Signed satoshi accounting helpers for channel plans."]
use super::{
    AccountRole, Amount, AssetId, BTreeMap, BTreeSet, ChannelPlanError, ChannelReviewReason,
    ChannelTransaction, ConnectionId, EntrySide, FeeAllocation, FeeTreatment, InputDisposition,
    InputRole, JournalId, JournalPlan, LineId, OutputRole, PostingIntent,
};
use clams_ledger::Instrument;

pub(super) fn compare_wallet_nets(
    transaction: &ChannelTransaction,
    expected: &BTreeMap<ConnectionId, i128>,
    input_amounts: &[(&InputDisposition, u64)],
) -> Result<Option<ChannelReviewReason>, ChannelPlanError> {
    let wallets = transaction
        .inputs()
        .iter()
        .filter_map(|input| match input.role {
            InputRole::Wallet(wallet) => Some(wallet),
            InputRole::Funding(_)
            | InputRole::Claim { .. }
            | InputRole::Penalty { .. }
            | InputRole::External
            | InputRole::Unknown => None,
        })
        .chain(
            transaction
                .outputs()
                .iter()
                .filter_map(|output| match output.role {
                    OutputRole::Wallet(wallet) => Some(wallet),
                    OutputRole::Funding(_)
                    | OutputRole::Claim { .. }
                    | OutputRole::External
                    | OutputRole::Unspendable
                    | OutputRole::Unknown => None,
                }),
        )
        .chain(expected.keys().copied())
        .collect::<BTreeSet<_>>();
    for wallet in wallets {
        let actual = wallet_net_sats(transaction, wallet, input_amounts)?;
        let wanted = expected.get(&wallet).copied().unwrap_or(0);
        if actual != wanted {
            return Ok(Some(ChannelReviewReason::WalletNetMismatch {
                wallet,
                expected_sats: wanted,
                actual_sats: actual,
            }));
        }
    }
    Ok(None)
}
pub(super) fn wallet_net_sats(
    transaction: &ChannelTransaction,
    wallet: ConnectionId,
    input_amounts: &[(&InputDisposition, u64)],
) -> Result<i128, ChannelPlanError> {
    let inputs = input_amounts
        .iter()
        .filter(|(input, _)| input.role == InputRole::Wallet(wallet))
        .try_fold(0_i128, |sum, (_, value)| {
            sum.checked_add(i128::from(*value))
                .ok_or(ChannelPlanError::AmountOverflow {
                    calculation: "wallet input total",
                })
        })?;
    let outputs = transaction
        .outputs_with_facts()
        .filter(|(output, _)| output.role == OutputRole::Wallet(wallet))
        .try_fold(0_i128, |sum, (_, fact)| {
            sum.checked_add(i128::from(fact.amount_sats())).ok_or(
                ChannelPlanError::AmountOverflow {
                    calculation: "wallet output total",
                },
            )
        })?;
    inputs
        .checked_sub(outputs)
        .ok_or(ChannelPlanError::AmountOverflow {
            calculation: "wallet net total",
        })
}
pub(super) fn negative_sats(amount: u64) -> Result<i128, ChannelPlanError> {
    i128::from(amount)
        .checked_neg()
        .ok_or(ChannelPlanError::AmountOverflow {
            calculation: "wallet expected net",
        })
}
pub(super) fn input_amount(
    input_amounts: &[(&InputDisposition, u64)],
    previous_output: crate::bitcoin::OutPoint,
) -> Option<u64> {
    input_amounts
        .iter()
        .find(|(input, _)| input.previous_output == previous_output)
        .map(|(_, amount)| *amount)
}
pub(super) fn add_signed(
    totals: &mut BTreeMap<ConnectionId, i128>,
    wallet: ConnectionId,
    amount: i128,
) -> Result<(), ChannelPlanError> {
    let current = totals.get(&wallet).copied().unwrap_or(0);
    let next = current
        .checked_add(amount)
        .ok_or(ChannelPlanError::AmountOverflow {
            calculation: "wallet expected net",
        })?;
    totals.insert(wallet, next);
    Ok(())
}
pub(super) fn sats_to_msats(sats: u64) -> Result<u64, ChannelPlanError> {
    clams_ledger::sats_to_msats(sats).ok_or(ChannelPlanError::AmountOverflow {
        calculation: "satoshi to millisatoshi conversion",
    })
}
pub(super) fn whole_fee_sats(allocation: &FeeAllocation) -> Option<u64> {
    (allocation.treatment == FeeTreatment::Mining && allocation.amount_msats.is_multiple_of(1_000))
        .then_some(allocation.amount_msats / 1_000)
}
pub(super) fn add(
    left: u64,
    right: u64,
    calculation: &'static str,
) -> Result<u64, ChannelPlanError> {
    left.checked_add(right)
        .ok_or(ChannelPlanError::AmountOverflow { calculation })
}

pub(super) struct ChannelPosting {
    pub(super) line_id: LineId,
    pub(super) instrument: Instrument,
    pub(super) asset: AssetId,
    pub(super) side: EntrySide,
    pub(super) amount: Amount,
    pub(super) role: AccountRole,
}
pub(super) fn intent(
    line_value: String,
    instrument: Instrument,
    asset: AssetId,
    side: EntrySide,
    amount_msats: u64,
    role: AccountRole,
) -> Result<ChannelPosting, ChannelPlanError> {
    let line_id = LineId::new(&line_value).map_err(|source| ChannelPlanError::LineId {
        value: line_value,
        source,
    })?;
    Ok(ChannelPosting {
        line_id,
        instrument,
        asset,
        side,
        amount: Amount::from_msats(amount_msats),
        role,
    })
}
pub(super) fn plan(
    journal_value: String,
    timestamp: clams_ledger::DateTime<clams_ledger::Utc>,
    activity: crate::ChannelActivityKind,
    postings: Vec<ChannelPosting>,
) -> Result<JournalPlan, ChannelPlanError> {
    let id = JournalId::new(&journal_value).map_err(|source| ChannelPlanError::JournalId {
        value: journal_value,
        source,
    })?;
    let postings = postings
        .into_iter()
        .map(|posting| {
            PostingIntent::new(
                posting.line_id,
                posting.instrument,
                posting.asset,
                posting.side,
                posting.amount,
                posting.role,
                activity.into(),
            )
        })
        .collect();
    Ok(JournalPlan::new(id, timestamp, activity.into(), postings))
}
