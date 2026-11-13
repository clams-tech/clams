#![doc = r" Selection of the funding output a close spends from retained evidence."]

use super::{CloseSelection, PreparedClosingAdapterFailure, closing_errors, selected_observation};
use crate::transaction::{PreparedTransactionEvidence, validation::validate_observation_group};
use clams_bitcoin::SpentOutputRecord;

#[doc = r" Selects the funding output named by `funding_observed`."]
#[doc = r""]
#[doc = r" A retained observation of the full funding transaction is preferred; when no"]
#[doc = r" such observation carries the selected identity, a source-reported spent"]
#[doc = r" output for the funding outpoint with that identity is used instead."]
pub(super) fn select(
    input: &PreparedTransactionEvidence,
    application: CloseSelection<'_>,
) -> Result<SpentOutputRecord, PreparedClosingAdapterFailure> {
    if let Some(reported) = reported(input, application) {
        return Ok(reported.clone());
    }
    validate_observation_group(
        input,
        &input.previous,
        application.funding_observed,
        application.funding_outpoint.txid,
        false,
        false,
    )
    .map_err(closing_errors::observation_error)?;
    let funding = selected_observation(&input.previous, application.funding_observed)
        .ok_or(PreparedClosingAdapterFailure::MissingFundingObservation)?;
    crate::bitcoin::output_at(&funding.transaction, application.funding_outpoint.vout)
        .map(|output| {
            SpentOutputRecord::new(
                application.funding_outpoint,
                output.clone(),
                funding.observed.clone(),
            )
        })
        .ok_or(PreparedClosingAdapterFailure::BindingMismatch(
            "funding outpoint",
        ))
}

fn reported<'a>(
    input: &'a PreparedTransactionEvidence,
    application: CloseSelection<'_>,
) -> Option<&'a SpentOutputRecord> {
    if input
        .previous
        .iter()
        .any(|observation| observation.observed == *application.funding_observed)
    {
        return None;
    }
    input.spent.iter().find(|record| {
        record.outpoint() == application.funding_outpoint
            && record.evidence() == application.funding_observed
    })
}
