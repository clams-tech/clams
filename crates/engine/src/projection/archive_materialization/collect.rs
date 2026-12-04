#![doc = "Classifies each archived observation as a settling record or its own journals and issues."]

use super::super::{
    ArchivedLightningOptions, ArchivedLightningProjection, ArchivedSettlementFact,
    ArchivedSettlementRecord, ArchivedSettlementRole, DecodedFact, DecodedRecord, EntityStatus,
    ProjectionError, canonical_journal_origin, failed_projection, invoice_correlation,
    observation_label, payment_correlation, project_decoded_lightning_with_origin,
    project_onchain_invoice_skip,
};
use crate::connections::archived_record::{ArchivedRecord, Decoded};
use clams_ledger::ConnectionId;
use clams_source::DatasetKind;
use std::collections::BTreeMap;

#[doc = r" What one archived observation becomes: a record that settles under a correlation with"]
#[doc = r" others, or its own journals and issues."]
enum Observed {
    Settled(Box<ArchivedSettlementRecord>),
    Projected(ArchivedLightningProjection),
}

#[doc = r" What one archived observation yields in each way a hash group can use it."]
pub(in crate::projection) struct Seen {
    #[doc = r" The record it settles under a correlation, when it settles."]
    pub(in crate::projection) settled: Option<ArchivedSettlementRecord>,
    #[doc = r" The record a successful Core Lightning payment part settles as a payment of its own."]
    pub(in crate::projection) part: Option<ArchivedSettlementRecord>,
    #[doc = r" The journals and issues it becomes on its own, when it does not settle."]
    pub(in crate::projection) projection: Option<ArchivedLightningProjection>,
}

#[doc = r" Source authority of each connection and dataset, derived once from the first observation read."]
pub(in crate::projection) type Authorities = BTreeMap<(ConnectionId, DatasetKind), Option<String>>;

enum Authority<'a> {
    Cached(&'a mut Authorities),
    Fixed(Option<&'a str>),
}

impl Authority<'_> {
    fn of(&mut self, record: &ArchivedRecord) -> Result<Option<String>, ProjectionError> {
        match self {
            Self::Cached(authorities) => {
                let key = (record.connection_id, record.dataset);
                if let Some(found) = authorities.get(&key) {
                    return Ok(found.clone());
                }
                let found = super::super::archived_issue::source_authority(record)?;
                authorities.insert(key, found.clone());
                Ok(found)
            }
            Self::Fixed(authority) => Ok(authority.map(str::to_owned)),
        }
    }
}

#[doc = r" Classifies one archived record and what its bytes decoded to."]
pub(in crate::projection) fn see(
    record: &ArchivedRecord,
    decoded: Decoded,
    options: &ArchivedLightningOptions,
    authorities: &mut Authorities,
) -> Result<Seen, ProjectionError> {
    see_inner(
        record,
        decoded,
        options,
        &mut Authority::Cached(authorities),
    )
}

#[doc = r" Classifies one archived record with a pre-resolved source authority, safe for parallel workers."]
pub(in crate::projection) fn see_with_authority(
    record: &ArchivedRecord,
    decoded: Decoded,
    options: &ArchivedLightningOptions,
    authority: Option<&str>,
) -> Result<Seen, ProjectionError> {
    see_inner(record, decoded, options, &mut Authority::Fixed(authority))
}

fn see_inner(
    record: &ArchivedRecord,
    decoded: Decoded,
    options: &ArchivedLightningOptions,
    authority: &mut Authority<'_>,
) -> Result<Seen, ProjectionError> {
    let decoded = match decoded {
        Ok(decoded) => decoded,
        Err(error) => return Ok(Seen::projected(decode_failure(record, &error))),
    };
    let origin = match origin_of(record, &decoded, options) {
        Ok(origin) => origin,
        Err(projection) => return Ok(Seen::projected(projection)),
    };
    let part = part_of(record, &decoded, &origin, authority)?;
    Ok(
        match classify(record, decoded, &origin, options, authority)? {
            Observed::Settled(settled) => Seen {
                settled: Some(*settled),
                part,
                projection: None,
            },
            Observed::Projected(projection) => Seen {
                settled: None,
                part,
                projection: Some(projection),
            },
        },
    )
}

impl Seen {
    #[doc = r" An observation that only becomes `projection`."]
    pub(in crate::projection) const fn projected(projection: ArchivedLightningProjection) -> Self {
        Self {
            settled: None,
            part: None,
            projection: Some(projection),
        }
    }

    #[doc = r" An observation the planning leaves out."]
    pub(in crate::projection) const fn none() -> Self {
        Self {
            settled: None,
            part: None,
            projection: None,
        }
    }
}

fn classify(
    record: &ArchivedRecord,
    decoded: DecodedRecord,
    origin: &clams_journal::JournalOrigin,
    options: &ArchivedLightningOptions,
    authority: &mut Authority<'_>,
) -> Result<Observed, ProjectionError> {
    if let DecodedFact::Invoice(fact) = &decoded.fact
        && let clams_source::InvoiceSettlementRail::Onchain { paid_outpoint } =
            &fact.settlement_rail
    {
        let outcomes = match project_onchain_invoice_skip(record, fact, paid_outpoint, options) {
            Ok(outcomes) => outcomes,
            Err(detail) => {
                return Ok(Observed::Projected(failed_projection(
                    Some(origin.canonical_entity_id().to_owned()),
                    observation_label(record),
                    detail,
                    authority.of(record)?,
                )));
            }
        };
        return Ok(Observed::Projected(
            super::super::lightning::collect_lightning_outcomes(
                &observation_label(record),
                origin,
                outcomes,
                authority.of(record)?.as_ref(),
            ),
        ));
    }
    let correlated = match decoded.fact {
        DecodedFact::Payment(fact) if fact.status == EntityStatus::Complete => {
            payment_correlation(&fact).map(|_| ArchivedSettlementFact::Payment(fact))
        }
        DecodedFact::Invoice(fact) if fact.status == EntityStatus::Complete => {
            invoice_correlation(&fact).map(|_| ArchivedSettlementFact::Invoice(fact))
        }
        fact @ (DecodedFact::Payment(_)
        | DecodedFact::PaymentPart(_)
        | DecodedFact::Invoice(_)
        | DecodedFact::Forward(_)
        | DecodedFact::Channel(_)
        | DecodedFact::Transaction(_)
        | DecodedFact::NativeMovement(_)) => {
            return Ok(Observed::Projected(project_decoded_lightning_with_origin(
                record,
                DecodedRecord { fact, ..decoded },
                origin,
                options,
            )));
        }
    };
    let fact = match correlated {
        Ok(correlated) => correlated,
        Err(detail) => {
            return Ok(Observed::Projected(failed_projection(
                Some(origin.canonical_entity_id().to_owned()),
                observation_label(record),
                detail,
                authority.of(record)?,
            )));
        }
    };
    Ok(Observed::Settled(Box::new(settlement_record(
        record, origin, fact, authority,
    )?)))
}

fn settlement_record(
    record: &ArchivedRecord,
    origin: &clams_journal::JournalOrigin,
    fact: ArchivedSettlementFact,
    authority: &mut Authority<'_>,
) -> Result<ArchivedSettlementRecord, ProjectionError> {
    Ok(ArchivedSettlementRecord {
        role: ArchivedSettlementRole::SelectedLightning,
        observation_id: observation_label(record),
        canonical_entity_id: origin.canonical_entity_id().to_owned(),
        canonical_kind: origin.canonical_kind().to_owned(),
        source_id: record.source_id.as_str().to_owned(),
        connection_id: record.connection_id.to_string(),
        source_authority: authority.of(record)?,
        fact,
    })
}

#[doc = r" The payment a successful Core Lightning payment part with a known principal settles as, so it can"]
#[doc = r" match an invoice under its payment hash."]
fn part_of(
    record: &ArchivedRecord,
    decoded: &DecodedRecord,
    origin: &clams_journal::JournalOrigin,
    authority: &mut Authority<'_>,
) -> Result<Option<ArchivedSettlementRecord>, ProjectionError> {
    let DecodedFact::PaymentPart(part) = &decoded.fact else {
        return Ok(None);
    };
    let Ok(Some(fact)) = super::super::observed_payment_part::as_payment(part) else {
        return Ok(None);
    };
    settlement_record(
        record,
        origin,
        ArchivedSettlementFact::Payment(fact),
        authority,
    )
    .map(Some)
}

fn decode_failure(
    record: &ArchivedRecord,
    error: &clams_source::NormalizeError,
) -> ArchivedLightningProjection {
    super::super::archived_issue::failed_observation(
        record,
        observation_label(record),
        error.to_string(),
    )
}

fn origin_of(
    record: &ArchivedRecord,
    decoded: &DecodedRecord,
    options: &ArchivedLightningOptions,
) -> Result<clams_journal::JournalOrigin, ArchivedLightningProjection> {
    canonical_journal_origin(record, decoded, options.decoder_version).map_err(|detail| {
        super::super::archived_issue::failed_observation(record, observation_label(record), detail)
    })
}
