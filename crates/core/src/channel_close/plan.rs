#![doc = "Planning of a channel close from a prepared source."]
use super::{CloseAudit, CloseFailure, CloseProcessingLimits, CloseReview};
use crate::prepared::{Preparation, PreparedAudit, PreparedSource};
use clams_journal::channel::{ChannelClose, plan_channel_close};
use clams_ledger::AssetId;

#[doc = r" A close preparation: a prepared source, a review, or a failure."]
pub(crate) type ClosePreparation<A> =
    Preparation<PreparedSource<ChannelClose, A>, CloseReview, CloseFailure>;

#[doc = r" Plans a normalized close and prepares the validated source when it owns value."]
#[doc = r""]
#[doc = r" A close whose funding spend is not established unique is deferred for review before any"]
#[doc = r" plan is made. The prepared source retains the audit, which must be within the bounds."]
pub(crate) fn plan_close<E, I>(
    audit: &CloseAudit<E, I>,
    close: ChannelClose,
    asset: AssetId,
    limits: CloseProcessingLimits,
    txid: bitcoin::Txid,
) -> Result<ClosePreparation<CloseAudit<E, I>>, CloseFailure>
where
    CloseAudit<E, I>: PreparedAudit<Limits = CloseProcessingLimits> + Clone,
{
    if !audit.spend_is_clear() {
        return Ok(Preparation::NeedsReview(CloseReview::Spends));
    }
    Preparation::from_plan(plan_channel_close(&close, asset)?, |plans| {
        if !audit.within_limits(limits) {
            return Err(CloseFailure::Limit);
        }
        let origin = crate::bitcoin::transaction_origin::<CloseFailure>(audit.network, txid)?;
        Ok(PreparedSource::new(
            close,
            plans,
            origin,
            audit.clone(),
            asset,
        ))
    })
}
