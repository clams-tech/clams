#![doc = "Posting and fee-leg construction shared by Lightning payment, invoice and forward plans."]
use super::{
    AccountRole, Amount, AssetId, ConnectionId, EntrySide, LightningPlanError, LineId,
    PostingIntent, SettledForward, SettledInvoice, SettlementAssetLocation, SettlementAttribution,
};
use clams_ledger::Instrument;

pub(super) fn msats_sum(
    left: u64,
    right: u64,
    calculation: &'static str,
) -> Result<u64, LightningPlanError> {
    left.checked_add(right)
        .ok_or(LightningPlanError::AmountOverflow { calculation })
}

pub(super) fn msats_difference(
    left: u64,
    right: u64,
    calculation: &'static str,
) -> Result<u64, LightningPlanError> {
    left.checked_sub(right)
        .ok_or(LightningPlanError::AmountOverflow { calculation })
}
pub(super) fn add_invoice_debits(
    postings: &mut Vec<PostingIntent>,
    instrument: Instrument,
    prefix: &str,
    asset: AssetId,
    amounts: InvoiceDebitMsats,
    physical_role: AccountRole,
    activity: crate::LightningActivityKind,
) -> Result<(), LightningPlanError> {
    let InvoiceDebitMsats {
        net: net_msats,
        liquidity_fee: liquidity_fee_msats,
    } = amounts;
    if net_msats > 0 {
        postings.push(intent(
            instrument,
            &format!("{prefix}asset-net"),
            asset,
            EntrySide::Debit,
            net_msats,
            physical_role,
            activity,
        )?);
    }
    if liquidity_fee_msats > 0 {
        postings.push(intent(
            instrument,
            &format!("{prefix}liquidity-fee"),
            asset,
            EntrySide::Debit,
            liquidity_fee_msats,
            AccountRole::LiquidityFee,
            activity,
        )?);
    }
    Ok(())
}
pub(super) fn plan_forward(
    forward: &SettledForward,
    internal_routing_fee_msats: u64,
    asset: AssetId,
) -> Result<Vec<PostingIntent>, LightningPlanError> {
    let external_fee_msats = forward
        .earned_fee_msats()
        .checked_sub(internal_routing_fee_msats)
        .ok_or(LightningPlanError::InternalFeeExceedsTotal)?;
    let mut postings = Vec::new();
    let incoming = lineage_instrument(forward.wallet(), forward.incoming_htlc());
    let earned = if forward.has_explicit_leg_evidence() {
        incoming
    } else {
        Instrument::unattributed(forward.wallet())
    };
    if forward.has_explicit_leg_evidence() {
        let incoming_suffix = lineage_suffix("forward-incoming", forward.incoming_htlc());
        postings.push(intent(
            incoming,
            &incoming_suffix,
            asset,
            EntrySide::Debit,
            forward.incoming_msats(),
            asset_role(forward.incoming_asset_location()),
            crate::LightningActivityKind::Forward,
        )?);
        let outgoing_suffix = lineage_suffix("forward-outgoing", forward.outgoing_htlc());
        postings.push(intent(
            lineage_instrument(forward.wallet(), forward.outgoing_htlc()),
            &outgoing_suffix,
            asset,
            EntrySide::Credit,
            forward.outgoing_msats(),
            asset_role(forward.outgoing_asset_location()),
            crate::LightningActivityKind::Forward,
        )?);
    } else if forward.earned_fee_msats() > 0 {
        postings.push(intent(
            earned,
            "routing-asset",
            asset,
            EntrySide::Debit,
            forward.earned_fee_msats(),
            AccountRole::LightningAsset,
            crate::LightningActivityKind::Forward,
        )?);
    }
    if external_fee_msats > 0 {
        postings.push(intent(
            earned,
            "routing-income",
            asset,
            EntrySide::Credit,
            external_fee_msats,
            AccountRole::Counterparty,
            crate::LightningActivityKind::Forward,
        )?);
    }
    if internal_routing_fee_msats > 0 {
        postings.push(intent(
            earned,
            "routing-internal",
            asset,
            EntrySide::Credit,
            internal_routing_fee_msats,
            AccountRole::InternalTransfer,
            crate::LightningActivityKind::Forward,
        )?);
    }
    Ok(postings)
}
pub(super) const fn attribution_role(attribution: &SettlementAttribution) -> AccountRole {
    match attribution {
        SettlementAttribution::External => AccountRole::Counterparty,
        SettlementAttribution::OwnedWallets(_) | SettlementAttribution::LinkedInternal(_) => {
            AccountRole::InternalTransfer
        }
    }
}
pub(super) fn add_external_invoice_credits(
    postings: &mut Vec<PostingIntent>,
    invoice: &SettledInvoice,
    asset: AssetId,
) -> Result<(), LightningPlanError> {
    let mut remaining_requested = invoice.requested_msats().unwrap_or(invoice.gross_msats());
    if invoice.htlc_parts().is_empty() {
        let ordinary_msats = remaining_requested.min(invoice.gross_msats());
        add_invoice_credit(
            postings,
            Instrument::unattributed(invoice.wallet()),
            "receipt-counterparty",
            asset,
            ordinary_msats,
            AccountRole::Counterparty,
        )?;
        add_invoice_credit(
            postings,
            Instrument::unattributed(invoice.wallet()),
            "overpayment",
            asset,
            msats_difference(invoice.gross_msats(), ordinary_msats, "invoice overpayment")?,
            AccountRole::Overpayment,
        )?;
        return Ok(());
    }

    for part in invoice.htlc_parts() {
        let prefix = htlc_prefix(part.lineage());
        let instrument = lineage_instrument(invoice.wallet(), Some(part.lineage()));
        let ordinary_msats = remaining_requested.min(part.gross_msats());
        remaining_requested = msats_difference(
            remaining_requested,
            ordinary_msats,
            "invoice requested remainder",
        )?;
        add_invoice_credit(
            postings,
            instrument,
            &format!("{prefix}:receipt-counterparty"),
            asset,
            ordinary_msats,
            AccountRole::Counterparty,
        )?;
        add_invoice_credit(
            postings,
            instrument,
            &format!("{prefix}:overpayment"),
            asset,
            msats_difference(
                part.gross_msats(),
                ordinary_msats,
                "invoice part overpayment",
            )?,
            AccountRole::Overpayment,
        )?;
    }
    Ok(())
}
pub(super) fn add_invoice_credit(
    postings: &mut Vec<PostingIntent>,
    instrument: Instrument,
    suffix: &str,
    asset: AssetId,
    amount_msats: u64,
    role: AccountRole,
) -> Result<(), LightningPlanError> {
    if amount_msats > 0 {
        postings.push(intent(
            instrument,
            suffix,
            asset,
            EntrySide::Credit,
            amount_msats,
            role,
            crate::LightningActivityKind::Receive,
        )?);
    }
    Ok(())
}
pub(super) fn htlc_prefix(lineage: &super::super::HtlcLineage) -> String {
    format!(
        "channel:{}:htlc:{}",
        lineage.channel_id(),
        lineage.htlc_id()
    )
}
pub(super) fn lineage_suffix(
    fallback: &str,
    lineage: Option<&super::super::HtlcLineage>,
) -> String {
    lineage.map_or_else(
        || fallback.to_owned(),
        |lineage| format!("{fallback}:{}", htlc_prefix(lineage)),
    )
}
pub(super) const fn asset_role(location: &SettlementAssetLocation) -> AccountRole {
    match location {
        SettlementAssetLocation::Lightning => AccountRole::LightningAsset,
        SettlementAssetLocation::ChannelClaim(_) => AccountRole::ChannelClaim,
    }
}
#[doc = r" The channel an HTLC moved through, when the node named it, else the unattributed instrument."]
pub(super) fn lineage_instrument(
    wallet: ConnectionId,
    lineage: Option<&super::super::HtlcLineage>,
) -> Instrument {
    crate::instruments::channel_or_unattributed(
        wallet,
        lineage.and_then(super::super::HtlcLineage::funding),
    )
}
pub(super) fn intent(
    instrument: Instrument,
    suffix: &str,
    asset: AssetId,
    side: EntrySide,
    amount_msats: u64,
    role: AccountRole,
    activity: crate::LightningActivityKind,
) -> Result<PostingIntent, LightningPlanError> {
    let line_value = format!("wallet:{}:{suffix}", instrument.connection_id());
    let line_id = LineId::new(&line_value).map_err(|source| LightningPlanError::LineId {
        value: line_value,
        source,
    })?;
    Ok(PostingIntent::new(
        line_id,
        instrument,
        asset,
        side,
        Amount::from_msats(amount_msats),
        role,
        activity.into(),
    ))
}

#[derive(Clone, Copy)]
pub(super) struct InvoiceDebitMsats {
    pub(super) net: u64,
    pub(super) liquidity_fee: u64,
}
