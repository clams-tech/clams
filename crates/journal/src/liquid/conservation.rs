#![doc = "Conservation of allocated Liquid fees and burns against transaction totals."]
use super::{
    AccountRole, Amount, AssetId, BTreeMap, BTreeSet, ConnectionId, EntrySide, LiquidAllocation,
    LiquidAssetId, LiquidError, MovementError, OutputValue, PostingIntent, post,
};

struct ShareRules {
    line_prefix: &'static str,
    role: AccountRole,
    unfunded_wallet: &'static str,
    unknown_output: &'static str,
    total_overflow: &'static str,
    exceeds_output: &'static str,
    unallocated: &'static str,
}

const FEE_SHARES: ShareRules = ShareRules {
    line_prefix: "fee",
    role: AccountRole::Fee,
    unfunded_wallet: "fee share refers to a wallet that did not fund the transaction",
    unknown_output: "fee share does not refer to a fee output",
    total_overflow: "fee share total overflow",
    exceeds_output: "local fee shares exceed the actual fee output",
    unallocated: "wholly local funding must allocate every actual fee atom",
};

const BURN_SHARES: ShareRules = ShareRules {
    line_prefix: "burn",
    role: AccountRole::Burn,
    unfunded_wallet: "burn share refers to a wallet that did not fund the transaction",
    unknown_output: "burn share does not refer to a burn output",
    total_overflow: "burn share total overflow",
    exceeds_output: "local burn shares exceed the actual burn output",
    unallocated: "wholly local funding must allocate every burned atom",
};

struct ShareScope<'a> {
    actual_outputs: &'a BTreeMap<u32, OutputValue>,
    funding_wallets: &'a BTreeSet<ConnectionId>,
    require_full_allocation: bool,
    bindings: &'a BTreeMap<LiquidAssetId, AssetId>,
}

pub(super) fn append_allocated_fees(
    postings: &mut Vec<PostingIntent>,
    allocation: &LiquidAllocation,
    actual_outputs: &BTreeMap<u32, OutputValue>,
    funding_wallets: &BTreeSet<ConnectionId>,
    require_full_allocation: bool,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    activity: super::activity::LiquidActivity,
) -> Result<(), LiquidError> {
    let shares = allocation
        .fees
        .iter()
        .map(|share| (share.fee_vout, share.wallet, share.atoms));
    let scope = ShareScope {
        actual_outputs,
        funding_wallets,
        require_full_allocation,
        bindings,
    };
    append_allocated_shares(postings, shares, &FEE_SHARES, &scope, activity)
}
pub(super) fn append_allocated_burns(
    postings: &mut Vec<PostingIntent>,
    allocation: &LiquidAllocation,
    actual_outputs: &BTreeMap<u32, OutputValue>,
    funding_wallets: &BTreeSet<ConnectionId>,
    require_full_allocation: bool,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
) -> Result<(), LiquidError> {
    let shares = allocation
        .burns
        .iter()
        .map(|share| (share.burn_vout, share.wallet, share.atoms));
    let scope = ShareScope {
        actual_outputs,
        funding_wallets,
        require_full_allocation,
        bindings,
    };
    append_allocated_shares(
        postings,
        shares,
        &BURN_SHARES,
        &scope,
        super::activity::LiquidActivity::Send,
    )
}

fn append_allocated_shares(
    postings: &mut Vec<PostingIntent>,
    shares: impl Iterator<Item = (u32, ConnectionId, u64)>,
    rules: &ShareRules,
    scope: &ShareScope<'_>,
    activity: super::activity::LiquidActivity,
) -> Result<(), LiquidError> {
    let mut totals = BTreeMap::<u32, u64>::new();
    for (vout, wallet, atoms) in shares {
        if !scope.funding_wallets.contains(&wallet) {
            return Err(LiquidError::Invalid(rules.unfunded_wallet));
        }
        let actual = scope
            .actual_outputs
            .get(&vout)
            .ok_or(LiquidError::Invalid(rules.unknown_output))?;
        let total = totals.entry(vout).or_default();
        *total = total
            .checked_add(atoms)
            .ok_or(LiquidError::Invalid(rules.total_overflow))?;
        if *total > actual.atoms {
            return Err(LiquidError::Invalid(rules.exceeds_output));
        }
        postings.push(post(
            &format!("{}:{vout}:{wallet}", rules.line_prefix),
            wallet,
            OutputValue {
                asset: actual.asset,
                atoms,
            },
            EntrySide::Debit,
            rules.role,
            scope.bindings,
            activity,
        )?);
    }
    if scope.require_full_allocation
        && scope
            .actual_outputs
            .iter()
            .any(|(vout, actual)| totals.get(vout).copied().unwrap_or(0) != actual.atoms)
    {
        return Err(LiquidError::Invalid(rules.unallocated));
    }
    Ok(())
}
pub(super) fn conserves_per_wallet_asset(postings: &[PostingIntent]) -> Result<bool, LiquidError> {
    let mut totals = BTreeMap::<(ConnectionId, AssetId), (Amount, Amount)>::new();
    for posting in postings {
        let zero = Amount::from_sats(0);
        let (debit, credit) = totals
            .entry((posting.connection_id(), posting.asset_id()))
            .or_insert((zero, zero));
        match posting.side() {
            EntrySide::Debit => {
                *debit = debit
                    .checked_add(posting.amount())
                    .map_err(MovementError::from)?;
            }
            EntrySide::Credit => {
                *credit = credit
                    .checked_add(posting.amount())
                    .map_err(MovementError::from)?;
            }
        }
    }
    Ok(!totals.is_empty() && totals.values().all(|(debits, credits)| debits == credits))
}
