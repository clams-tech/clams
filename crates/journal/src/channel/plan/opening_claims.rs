#![doc = r" Direct claim-to-funding custody; no synthetic intermediate wallet receipt."]
use super::{
    AccountRole, AssetId, BTreeSet, ChannelParty, ChannelPlanError, ChannelPosting,
    ChannelTransaction, ConnectionId, EntrySide, FeeSource, InputRole, OutputRole, intent,
    sats_to_msats,
};
use clams_ledger::Instrument;

pub(super) fn claim_wallet(
    channels: &[super::ValidatedFundingChannel<'_>],
    owner: ConnectionId,
) -> Option<ConnectionId> {
    let wallets = channels
        .iter()
        .flat_map(|(_, parties)| {
            [super::PartySide::A, super::PartySide::B].map(|side| parties.get(side))
        })
        .filter_map(|party| match party.party {
            ChannelParty::Owned {
                lightning_wallet,
                onchain_wallet,
            } if lightning_wallet == owner => Some(onchain_wallet),
            ChannelParty::Owned { .. } | ChannelParty::External | ChannelParty::Unknown => None,
        })
        .collect::<BTreeSet<_>>();
    if wallets.len() == 1 {
        wallets.into_iter().next()
    } else {
        None
    }
}

pub(super) fn post_custody(
    transaction: &ChannelTransaction,
    asset: AssetId,
    postings: &mut Vec<ChannelPosting>,
    input_amounts: &[(&super::InputDisposition, u64)],
) -> Result<(), ChannelPlanError> {
    for (input, amount) in input_amounts {
        if let InputRole::Claim {
            owner,
            funding_outpoint,
            ..
        } = input.role
        {
            postings.push(intent(
                format!("funding:claim:{}", input.previous_output),
                crate::instruments::channel(owner, funding_outpoint),
                asset,
                EntrySide::Credit,
                sats_to_msats(*amount)?,
                AccountRole::ChannelClaim,
            )?);
        }
    }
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
        .collect::<BTreeSet<_>>();
    for wallet in wallets {
        let amount = super::accounting::wallet_net_sats(transaction, wallet, input_amounts)?;
        if amount == 0 {
            continue;
        }
        let sats = u64::try_from(amount.unsigned_abs()).map_err(|source| {
            ChannelPlanError::AmountConversion {
                calculation: "funding wallet net",
                source,
            }
        })?;
        postings.push(intent(
            format!("funding:wallet:{wallet}"),
            Instrument::wallet(wallet),
            asset,
            if amount > 0 {
                EntrySide::Credit
            } else {
                EntrySide::Debit
            },
            sats_to_msats(sats)?,
            AccountRole::WalletAsset,
        )?);
    }
    for fee in transaction.fee_allocations() {
        if let FeeSource::Wallet(wallet) = fee.source {
            postings.push(intent(
                format!("{}:expense", super::fee_line_stem(fee)),
                Instrument::wallet(wallet),
                asset,
                EntrySide::Debit,
                fee.amount_msats,
                AccountRole::Fee,
            )?);
        }
    }
    Ok(())
}
