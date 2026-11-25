#![doc = r" Places a build's journals in the process transaction and records the generation that covers them."]

use super::{
    CapturedSources, ProcessJournalsReceipt, ProcessPublicationStatus, coverage, outcomes,
};
use crate::projection::{self, Engine, ProjectionError};
use crate::seams::CommitStep;

pub(super) struct PlaceInput<'a> {
    pub captured: CapturedSources<'a>,
    #[doc = r" The Lightning record units planning redid; `None` when it redid every unit."]
    pub lightning_dirty: Option<&'a clams_journal::artifact::DirtyUnits>,
    #[doc = r" The statement events planning redid; `None` when it redid every statement event."]
    pub statement_events: Option<&'a [String]>,
}

#[doc = r" A build whose journals and unit issues are in the journal tables, awaiting its generation."]
pub(super) struct Placed {
    contexts: Vec<clams_journal::artifact::SourceContext>,
}

#[doc = r" Places the planned journals and unit issues; `None` when the Lightning record units or the on-chain"]
#[doc = r" units it redoes differ from those planning redid, which happens when a connection's context moved"]
#[doc = r" after planning began, or when a statement or plugin transfer linked to a redone counterleg was not"]
#[doc = r" replanned with it."]
pub(super) fn place(
    engine: &Engine,
    input: PlaceInput<'_>,
) -> Result<Option<Placed>, ProjectionError> {
    let PlaceInput {
        captured,
        lightning_dirty,
        statement_events,
    } = input;
    let CapturedSources {
        direct,
        unit_issues,
        mut prepared,
    } = captured;
    let mut dirty = prepared.scope_units.take();
    if let Some(dirty) = dirty.as_mut() {
        if let Some(planned) = lightning_dirty
            && !projection::dirty::same_lightning_records(planned, dirty)
        {
            return Ok(None);
        }
        if let Some(planned) = statement_events
            && !projection::dirty::same_statement_events(planned, dirty)
        {
            return Ok(None);
        }
        let Some(onchain) = prepared.dirty.as_ref() else {
            return Ok(None);
        };
        if !projection::dirty::onchain_planned(onchain, dirty) {
            return Ok(None);
        }
        dirty.networks.clone_from(&onchain.networks);
        dirty.units.extend(
            onchain
                .units
                .iter()
                .filter(|(kind, _)| *kind == clams_storage_sqlite::UNIT_KIND_BITCOIN_TX)
                .cloned(),
        );
        dirty
            .units
            .extend(prepared.lightning_hash_units.iter().cloned());
        if !projection::dirty::links_covered(engine, dirty)? {
            return Ok(None);
        }
    }
    direct.finish(dirty.as_ref())?;
    engine
        .store
        .correlate_linked_transfers(dirty.as_ref())
        .map_err(ProjectionError::SourceStorage)?;
    engine
        .store
        .place_unit_issues(&unit_issues, dirty.as_ref())
        .map_err(ProjectionError::SourceStorage)?;
    Ok(Some(Placed {
        contexts: prepared.contexts,
    }))
}

#[doc = r" Records the generation covering the placed journals and reports every source's outcome."]
pub(super) fn run(
    engine: &Engine,
    placed: &Placed,
) -> Result<ProcessJournalsReceipt, ProjectionError> {
    let sources = outcomes::derive(engine)?;
    engine
        .seams
        .gate
        .before(CommitStep::JournalPublication)
        .map_err(|source| ProjectionError::Io {
            action: "write the journal generation",
            path: std::path::PathBuf::new(),
            source,
        })?;
    let published = engine
        .store
        .write_generation(
            &projection::code_version::current(),
            coverage::root(&sources),
            &placed.contexts,
        )
        .map_err(ProjectionError::SourceStorage)?;
    Ok(ProcessJournalsReceipt {
        publication: ProcessPublicationStatus::Published,
        sources,
        published,
    })
}
