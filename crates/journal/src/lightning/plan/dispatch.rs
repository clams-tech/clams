#![doc = "Dispatch of reconciled Lightning activity to payment, invoice and forward posting plans."]
use super::postings::lineage_instrument;
use super::{
    AccountRole, AssetId, ConnectionId, EntrySide, Error, IdError, JournalPlan, LightningActivity,
    PostingIntent, ResolvedLightningActivity, SettledInvoice, SettledPayment,
    SettlementAttribution, add_external_invoice_credits, add_invoice_debits, asset_role,
    attribution_role, intent, msats_sum, plan_forward,
};
use clams_ledger::Instrument;

#[doc = r" A failure to construct a stable Lightning posting-line identifier."]
#[non_exhaustive]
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
    let kind = payment_activity(payment.wallet(), attribution);
    let mut postings = Vec::new();
    let parts = payment_parts(payment);
    for part in &parts {
        postings.push(intent(
            part.instrument,
            &part.suffix("principal-counterparty"),
            asset,
            EntrySide::Debit,
            part.principal_msats,
            attribution_role(attribution),
            kind,
        )?);
        postings.push(intent(
            part.instrument,
            &part.suffix("asset-gross"),
            asset,
            EntrySide::Credit,
            msats_sum(
                part.principal_msats,
                part.fee_msats,
                "payment part asset gross",
            )?,
            asset_role(part.asset_location),
            kind,
        )?);
    }
    let fee = PaidFee {
        wallet: payment.wallet(),
        total_msats: payment.fee_msats(),
        internal_msats: internal_routing_fee_msats,
    };
    fee.post(&mut postings, &parts, asset, kind)?;
    Ok(postings)
}
#[doc = r" One outgoing contribution of a payment: an HTLC part, a successful attempt, or the whole"]
#[doc = r" payment when the source splits it no further."]
struct PaymentPart<'a> {
    prefix: Option<String>,
    instrument: Instrument,
    principal_msats: u64,
    fee_msats: u64,
    asset_location: &'a crate::lightning::SettlementAssetLocation,
}
impl PaymentPart<'_> {
    fn suffix(&self, name: &str) -> String {
        self.prefix
            .as_ref()
            .map_or_else(|| name.to_owned(), |prefix| format!("{prefix}:{name}"))
    }
}
fn payment_parts(payment: &SettledPayment) -> Vec<PaymentPart<'_>> {
    if !payment.htlc_parts().is_empty() {
        let disambiguate = payment.htlc_parts().len() > 1;
        return payment
            .htlc_parts()
            .iter()
            .enumerate()
            .map(|(index, part)| PaymentPart {
                prefix: disambiguate
                    .then(|| format!("part:{index}:{}", part.lineage().channel_id().as_str())),
                instrument: lineage_instrument(payment.wallet(), Some(part.lineage())),
                principal_msats: part.principal_msats(),
                fee_msats: part.fee_msats(),
                asset_location: part.asset_location().unwrap_or(payment.asset_location()),
            })
            .collect();
    }
    if !payment.attempt_amounts().is_empty() {
        let disambiguate = payment.attempt_amounts().len() > 1;
        return payment
            .attempt_amounts()
            .iter()
            .enumerate()
            .map(|(index, attempt)| PaymentPart {
                prefix: disambiguate.then(|| format!("part:{index}")),
                instrument: crate::instruments::channel_or_unattributed(
                    payment.wallet(),
                    attempt.first_hop(),
                ),
                principal_msats: attempt.principal_msats(),
                fee_msats: attempt.fee_msats(),
                asset_location: payment.asset_location(),
            })
            .collect();
    }
    vec![PaymentPart {
        prefix: None,
        instrument: Instrument::unattributed(payment.wallet()),
        principal_msats: payment.principal_msats(),
        fee_msats: payment.fee_msats(),
        asset_location: payment.asset_location(),
    }]
}
#[doc = r" The routing fee a payment paid and the part of it proven internal."]
pub(super) struct PaidFee {
    pub(super) wallet: ConnectionId,
    pub(super) total_msats: u64,
    pub(super) internal_msats: u64,
}
impl PaidFee {
    #[doc = r" Posts the external fee on each part's instrument when the parts carry the whole fee and none"]
    #[doc = r" of it is internal; otherwise one external and one internal line on the instrument all parts"]
    #[doc = r" share, or the unattributed instrument when they differ."]
    fn post(
        &self,
        postings: &mut Vec<PostingIntent>,
        parts: &[PaymentPart<'_>],
        asset: AssetId,
        activity: crate::LightningActivityKind,
    ) -> Result<(), LightningPlanError> {
        let part_fees = parts
            .iter()
            .try_fold(0_u64, |total, part| total.checked_add(part.fee_msats));
        if parts.len() > 1 && self.internal_msats == 0 && part_fees == Some(self.total_msats) {
            for part in parts.iter().filter(|part| part.fee_msats > 0) {
                postings.push(intent(
                    part.instrument,
                    &part.suffix("routing-fee-expense"),
                    asset,
                    EntrySide::Debit,
                    part.fee_msats,
                    AccountRole::Fee,
                    activity,
                )?);
            }
            return Ok(());
        }
        let shared = parts
            .first()
            .map(|part| part.instrument)
            .filter(|first| parts.iter().all(|part| part.instrument == *first));
        add_paid_fee(
            postings,
            shared.unwrap_or_else(|| Instrument::unattributed(self.wallet)),
            self.total_msats,
            self.internal_msats,
            asset,
            activity,
        )
    }
}
pub(super) fn add_paid_fee(
    postings: &mut Vec<PostingIntent>,
    instrument: Instrument,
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
            instrument,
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
            instrument,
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
            Instrument::unattributed(invoice.wallet()),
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
        let disambiguate = invoice.htlc_parts().len() > 1;
        for (index, part) in invoice.htlc_parts().iter().enumerate() {
            let prefix = if disambiguate {
                format!("part:{index}:{}:", part.lineage().channel_id().as_str())
            } else {
                String::new()
            };
            add_invoice_debits(
                &mut postings,
                lineage_instrument(invoice.wallet(), Some(part.lineage())),
                &prefix,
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
                    Instrument::unattributed(invoice.wallet()),
                    "receipt-internal",
                    asset,
                    EntrySide::Credit,
                    invoice.gross_msats(),
                    AccountRole::InternalTransfer,
                    kind,
                )?);
            } else {
                let disambiguate = invoice.htlc_parts().len() > 1;
                for (index, part) in invoice.htlc_parts().iter().enumerate() {
                    let suffix = if disambiguate {
                        format!(
                            "part:{index}:{}:receipt-internal",
                            part.lineage().channel_id().as_str()
                        )
                    } else {
                        "receipt-internal".to_owned()
                    };
                    postings.push(intent(
                        lineage_instrument(invoice.wallet(), Some(part.lineage())),
                        &suffix,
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
