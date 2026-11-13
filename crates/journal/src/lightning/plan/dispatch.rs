#![doc = "Dispatch of reconciled Lightning activity to payment, invoice and forward posting plans."]
use super::{
    AccountRole, AssetId, ConnectionId, EntrySide, Error, IdError, JournalPlan, LightningActivity,
    PostingIntent, ResolvedLightningActivity, SettledInvoice, SettledPayment,
    SettlementAttribution, add_external_invoice_credits, add_invoice_debits, asset_role,
    attribution_role, htlc_prefix, intent, msats_sum, plan_forward,
};

#[doc = r" A failure to construct a stable Lightning posting-line identifier."]
#[derive(Debug, Error)]
pub enum LightningPlanError {
    #[doc = r" A deterministic line identifier could not be represented by the ledger."]
    #[error("could not construct Lightning posting line id `{value}`: {source}")]
    LineId {
        #[doc = r" The attempted stable line identifier."]
        value: String,
        #[doc = r" The ledger identifier validation error."]
        #[source]
        source: IdError,
    },
    #[doc = r" A deterministic source journal identifier could not be represented."]
    #[error("could not construct Lightning journal id `{value}`: {source}")]
    JournalId {
        #[doc = r" The attempted stable journal identifier."]
        value: String,
        #[doc = r" The ledger identifier validation error."]
        #[source]
        source: IdError,
    },
    #[doc = r" Attributed internal routing fees exceed the source-reported fee."]
    #[error("internal Lightning routing fee exceeds the source fee")]
    InternalFeeExceedsTotal,
    #[doc = r" A millisatoshi sum or difference left the representable range."]
    #[error("Lightning planning amount overflow in {calculation}")]
    AmountOverflow {
        #[doc = r" The calculation that overflowed."]
        calculation: &'static str,
    },
}
#[doc = r" Plans one source-native Lightning activity without choosing accounts."]
#[doc = r""]
#[doc = r" Correlated payment and invoice perspectives remain separate plans with their"]
#[doc = r" own source journal IDs and timestamps. Internal principal and proven internal"]
#[doc = r" routing fees use clearing roles so the independently timed journals cancel."]
#[doc = r" HTLC lineage remains available in the resolved source fact and produces"]
#[doc = r" stable part-specific payment, invoice, and forwarding lines."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`LightningPlanError`] if a posting-line identifier is invalid."]
pub fn plan_lightning_activity(
    activity: &ResolvedLightningActivity,
    asset: AssetId,
) -> Result<JournalPlan, LightningPlanError> {
    let (kind, timestamp, postings) = match activity.kind() {
        LightningActivity::Payment {
            payment,
            attribution,
            internal_routing_fee_msats,
        } => (
            payment_activity(payment.wallet(), attribution),
            payment.settled_at(),
            plan_payment(payment, attribution, *internal_routing_fee_msats, asset)?,
        ),
        LightningActivity::Invoice {
            invoice,
            attribution,
        } => (
            invoice_activity(invoice.wallet(), attribution),
            invoice.settled_at(),
            plan_invoice(invoice, attribution, asset)?,
        ),
        LightningActivity::Forward {
            forward,
            internal_routing_fee_msats,
        } => (
            crate::LightningActivityKind::Forward,
            forward.settled_at(),
            plan_forward(forward, *internal_routing_fee_msats, asset)?,
        ),
    };

    Ok(JournalPlan::new(
        activity.journal_id().clone(),
        timestamp,
        kind.into(),
        postings,
    )
    .with_event_kind(match activity.kind() {
        LightningActivity::Payment { .. } => crate::PlanEventKind::Payment,
        LightningActivity::Invoice { .. } => crate::PlanEventKind::Invoice,
        LightningActivity::Forward { .. } => crate::PlanEventKind::Forward,
    }))
}
pub(super) fn payment_activity(
    wallet: ConnectionId,
    attribution: &SettlementAttribution,
) -> crate::LightningActivityKind {
    match attribution {
        SettlementAttribution::External => crate::LightningActivityKind::Send,
        SettlementAttribution::OwnedWallets(wallets) if all_same_wallet(wallet, wallets) => {
            crate::LightningActivityKind::Rebalance
        }
        SettlementAttribution::OwnedWallets(_) | SettlementAttribution::LinkedInternal(_) => {
            crate::LightningActivityKind::Transfer
        }
    }
}
pub(super) fn invoice_activity(
    wallet: ConnectionId,
    attribution: &SettlementAttribution,
) -> crate::LightningActivityKind {
    match attribution {
        SettlementAttribution::External => crate::LightningActivityKind::Receive,
        SettlementAttribution::OwnedWallets(wallets) if all_same_wallet(wallet, wallets) => {
            crate::LightningActivityKind::Rebalance
        }
        SettlementAttribution::OwnedWallets(_) | SettlementAttribution::LinkedInternal(_) => {
            crate::LightningActivityKind::Transfer
        }
    }
}
pub(super) fn all_same_wallet(wallet: ConnectionId, wallets: &[ConnectionId]) -> bool {
    !wallets.is_empty() && wallets.iter().all(|counterpart| *counterpart == wallet)
}
pub(super) fn plan_payment(
    payment: &SettledPayment,
    attribution: &SettlementAttribution,
    internal_routing_fee_msats: u64,
    asset: AssetId,
) -> Result<Vec<PostingIntent>, LightningPlanError> {
    let principal_role = attribution_role(attribution);
    let kind = payment_activity(payment.wallet(), attribution);
    let event_asset_role = asset_role(payment.asset_location());
    let mut postings = Vec::new();

    if payment.htlc_parts().is_empty() {
        postings.push(intent(
            payment.wallet(),
            "principal-counterparty",
            asset,
            EntrySide::Debit,
            payment.principal_msats(),
            principal_role,
            kind,
        )?);
        postings.push(intent(
            payment.wallet(),
            "asset-gross",
            asset,
            EntrySide::Credit,
            msats_sum(
                payment.principal_msats(),
                payment.fee_msats(),
                "payment asset gross",
            )?,
            event_asset_role,
            kind,
        )?);
    } else {
        for part in payment.htlc_parts() {
            let prefix = htlc_prefix(part.lineage());
            postings.push(intent(
                payment.wallet(),
                &format!("{prefix}:principal-counterparty"),
                asset,
                EntrySide::Debit,
                part.principal_msats(),
                principal_role,
                kind,
            )?);
            postings.push(intent(
                payment.wallet(),
                &format!("{prefix}:asset-gross"),
                asset,
                EntrySide::Credit,
                msats_sum(
                    part.principal_msats(),
                    part.fee_msats(),
                    "payment part asset gross",
                )?,
                asset_role(part.asset_location().unwrap_or(payment.asset_location())),
                kind,
            )?);
        }
    }

    add_paid_fee(
        &mut postings,
        payment.wallet(),
        payment.fee_msats(),
        internal_routing_fee_msats,
        asset,
        kind,
    )?;
    Ok(postings)
}
pub(super) fn add_paid_fee(
    postings: &mut Vec<PostingIntent>,
    wallet: ConnectionId,
    total_fee_msats: u64,
    internal_fee_msats: u64,
    asset: AssetId,
    activity: crate::LightningActivityKind,
) -> Result<(), LightningPlanError> {
    let external_fee_msats = total_fee_msats
        .checked_sub(internal_fee_msats)
        .ok_or(LightningPlanError::InternalFeeExceedsTotal)?;
    if external_fee_msats > 0 {
        postings.push(intent(
            wallet,
            "routing-fee-expense",
            asset,
            EntrySide::Debit,
            external_fee_msats,
            AccountRole::Fee,
            activity,
        )?);
    }
    if internal_fee_msats > 0 {
        postings.push(intent(
            wallet,
            "routing-fee-internal",
            asset,
            EntrySide::Debit,
            internal_fee_msats,
            AccountRole::InternalTransfer,
            activity,
        )?);
    }
    Ok(())
}
pub(super) fn plan_invoice(
    invoice: &SettledInvoice,
    attribution: &SettlementAttribution,
    asset: AssetId,
) -> Result<Vec<PostingIntent>, LightningPlanError> {
    let kind = invoice_activity(invoice.wallet(), attribution);
    let mut postings = Vec::new();
    if invoice.htlc_parts().is_empty() {
        add_invoice_debits(
            &mut postings,
            invoice.wallet(),
            "",
            asset,
            super::postings::InvoiceDebitMsats {
                net: invoice.net_msats(),
                liquidity_fee: invoice.liquidity_fee_msats(),
            },
            asset_role(invoice.asset_location()),
            kind,
        )?;
    } else {
        for part in invoice.htlc_parts() {
            add_invoice_debits(
                &mut postings,
                invoice.wallet(),
                &format!("{}:", htlc_prefix(part.lineage())),
                asset,
                super::postings::InvoiceDebitMsats {
                    net: part.net_msats(),
                    liquidity_fee: part.liquidity_fee_msats(),
                },
                asset_role(part.asset_location().unwrap_or(invoice.asset_location())),
                kind,
            )?;
        }
    }

    match attribution {
        SettlementAttribution::External => {
            add_external_invoice_credits(&mut postings, invoice, asset)?;
        }
        SettlementAttribution::OwnedWallets(_) | SettlementAttribution::LinkedInternal(_) => {
            if invoice.htlc_parts().is_empty() {
                postings.push(intent(
                    invoice.wallet(),
                    "receipt-internal",
                    asset,
                    EntrySide::Credit,
                    invoice.gross_msats(),
                    AccountRole::InternalTransfer,
                    kind,
                )?);
            } else {
                for part in invoice.htlc_parts() {
                    postings.push(intent(
                        invoice.wallet(),
                        &format!("{}:receipt-internal", htlc_prefix(part.lineage())),
                        asset,
                        EntrySide::Credit,
                        part.gross_msats(),
                        AccountRole::InternalTransfer,
                        kind,
                    )?);
                }
            }
        }
    }
    Ok(postings)
}
