#![doc = "Owned close output identities and their account roles."]
use super::ClosePartyContext;
use super::{
    AccountRole, ChannelPlanError, CloseOutputIdentity, ClosePostings, EntrySide, PartySide,
    PartyTotals, add, close_output_line_stem, intent, sats_to_msats,
};
use clams_ledger::{ConnectionId, Instrument};

#[doc = r" A close output posted to its party's own wallet or claim account."]
#[derive(Clone, Copy)]
pub(super) enum OwnedOutput {
    Wallet,
    Unspendable,
    Claim,
    ConditionalClaim { beneficiary: PartySide },
}

impl OwnedOutput {
    const fn identity(self) -> CloseOutputIdentity {
        match self {
            Self::Wallet => CloseOutputIdentity::Wallet,
            Self::Unspendable => CloseOutputIdentity::Unspendable,
            Self::Claim => CloseOutputIdentity::Claim,
            Self::ConditionalClaim { beneficiary } => {
                CloseOutputIdentity::ConditionalClaim { beneficiary }
            }
        }
    }

    const fn line_suffix(self) -> &'static str {
        match self {
            Self::Wallet => "wallet",
            Self::Unspendable => "burn",
            Self::Claim | Self::ConditionalClaim { .. } => "claim",
        }
    }

    const fn role(self) -> AccountRole {
        match self {
            Self::Wallet => AccountRole::WalletAsset,
            Self::Unspendable => AccountRole::Burn,
            Self::Claim | Self::ConditionalClaim { .. } => AccountRole::ChannelClaim,
        }
    }

    fn wallet(self, context: &ClosePartyContext<'_>) -> Option<ConnectionId> {
        match self {
            Self::Wallet => context.party.party.onchain_wallet(),
            Self::Unspendable | Self::Claim | Self::ConditionalClaim { .. } => {
                context.party.party.lightning_wallet()
            }
        }
    }

    #[doc = r" Wallet outputs land on the onchain wallet; burns and claims stay on the channel."]
    fn instrument(self, context: &ClosePartyContext<'_>, wallet: ConnectionId) -> Instrument {
        match self {
            Self::Wallet => Instrument::wallet(wallet),
            Self::Unspendable | Self::Claim | Self::ConditionalClaim { .. } => {
                context.in_channel(wallet)
            }
        }
    }
}

pub(super) fn append_owned_output(
    context: &ClosePartyContext<'_>,
    output: OwnedOutput,
    vout: u32,
    amount_sats: u64,
    totals: &mut PartyTotals,
    postings: &mut ClosePostings,
) -> Result<(), ChannelPlanError> {
    let value_msats = sats_to_msats(amount_sats)?;
    let unspendable = matches!(output, OwnedOutput::Unspendable);
    if unspendable {
        totals.rounding = add(totals.rounding, value_msats, "close unspendable output")?;
    } else {
        totals.regular = add(totals.regular, value_msats, "close regular value")?;
    }
    let Some(wallet) = output.wallet(context) else {
        return Ok(());
    };
    if unspendable && value_msats == 0 {
        return Ok(());
    }
    let stem = close_output_line_stem(
        &context.close.channel_id,
        context.party.side,
        output.identity(),
        vout,
    );
    let posting = intent(
        format!("{stem}:owner:{wallet}:{}", output.line_suffix()),
        output.instrument(context, wallet),
        context.asset,
        EntrySide::Debit,
        value_msats,
        output.role(),
    )?;
    if unspendable {
        postings.rounding_postings.push(posting);
    } else {
        postings.regular_postings.push(posting);
    }
    Ok(())
}
pub(super) fn append_funded_claim(
    context: &ClosePartyContext<'_>,
    parties: super::super::PartyPair<'_, crate::channel::CloseParty>,
    vout: u32,
    beneficiary: PartySide,
    amount_sats: u64,
    totals: &mut PartyTotals,
    postings: &mut ClosePostings,
) -> Result<(), ChannelPlanError> {
    let value_msats = sats_to_msats(amount_sats)?;
    totals.regular = add(totals.regular, value_msats, "close regular value")?;
    let source_wallet = context.party.party.lightning_wallet();
    let beneficiary_wallet = parties.get(beneficiary).party.lightning_wallet();
    let stem = close_output_line_stem(
        &context.close.channel_id,
        context.party.side,
        CloseOutputIdentity::FundedClaim { beneficiary },
        vout,
    );
    match (source_wallet, beneficiary_wallet) {
        (_, Some(wallet)) => postings.regular_postings.push(intent(
            format!("{stem}:owner:{wallet}:claim"),
            context.in_channel(wallet),
            context.asset,
            EntrySide::Debit,
            value_msats,
            AccountRole::ChannelClaim,
        )?),
        (Some(wallet), None) => postings.regular_postings.push(intent(
            format!("{stem}:owner:{wallet}:external-beneficiary"),
            context.in_channel(wallet),
            context.asset,
            EntrySide::Debit,
            value_msats,
            AccountRole::Counterparty,
        )?),
        (None, None) => {}
    }
    if source_wallet.is_none()
        && let Some(wallet) = beneficiary_wallet
    {
        postings.regular_postings.push(intent(
            format!("{stem}:owner:{wallet}:external-source"),
            context.in_channel(wallet),
            context.asset,
            EntrySide::Credit,
            value_msats,
            AccountRole::Counterparty,
        )?);
    }
    Ok(())
}
