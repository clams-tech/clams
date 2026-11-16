#![doc = "Posting plan for an observed Lightning payment part."]
use clams_ledger::{AssetId, EntrySide, JournalId};

use crate::{AccountRole, JournalPlan};

use super::{LightningPlanError, asset_role, intent, msats_sum};
use crate::lightning::ObservedPaymentPart;

#[doc = r" Plans one independently observed outgoing payment part."]
#[doc = r""]
#[doc = r" The principal is always external because this partial evidence carries no"]
#[doc = r" correspondence or counterparty-ownership authority. The asset credit uses"]
#[doc = r" the caller-proven custody location. No aggregation or settlement matching is"]
#[doc = r" performed, and each source part produces one independent journal."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`LightningPlanError`] if a stable journal or posting-line identity"]
#[doc = r" cannot be represented by the ledger."]
pub fn plan_observed_payment_part(
    part: &ObservedPaymentPart,
    asset: AssetId,
) -> Result<JournalPlan, LightningPlanError> {
    let activity = crate::LightningActivityKind::Send;
    let total_msats = msats_sum(
        part.principal_msats(),
        part.fee_msats(),
        "payment part asset gross",
    )?;
    let postings = [
        (
            "principal-counterparty",
            EntrySide::Debit,
            part.principal_msats(),
            AccountRole::Counterparty,
        ),
        (
            "asset-gross",
            EntrySide::Credit,
            total_msats,
            asset_role(part.asset_location()),
        ),
    ]
    .into_iter()
    .chain((part.fee_msats() > 0).then_some((
        "routing-fee-expense",
        EntrySide::Debit,
        part.fee_msats(),
        AccountRole::Fee,
    )))
    .map(|(suffix, side, amount, role)| {
        intent(
            clams_ledger::Instrument::unattributed(part.wallet()),
            suffix,
            asset,
            side,
            amount,
            role,
            activity,
        )
    })
    .collect::<Result<Vec<_>, _>>()?;
    let value = format!(
        "lightning:{}:payment-part:{}:{}",
        part.network(),
        part.wallet(),
        part.id()
    );
    let id =
        JournalId::new(&value).map_err(|source| LightningPlanError::JournalId { value, source })?;
    Ok(
        JournalPlan::new(id, part.settled_at(), activity.into(), postings)
            .with_event_kind(crate::PlanEventKind::PaymentPart),
    )
}
