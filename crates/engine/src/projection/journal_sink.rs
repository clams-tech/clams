#![doc = r" Where planned journals go: straight into the journal tables of the process transaction."]

use std::collections::{BTreeSet, HashMap};

use clams_journal::JournalEnvelope;
use clams_journal::artifact::DirtyUnits;
use clams_ledger::{ConnectionId, Instrument, InstrumentKind};

use super::ProjectionError;
use clams_storage_sqlite::SqliteStore;

type JournalPlacement = (JournalEnvelope, Option<(i64, Vec<u8>)>);

#[doc = r" The journals one process build places directly in the journal tables."]
#[doc = r""]
#[doc = r" A full build clears the tables and inserts each journal as it is planned. An incremental build holds the"]
#[doc = r" journals it planned, which scale with the change, until the dirty units are final, then replaces exactly"]
#[doc = r" those units' journals. Row ids follow planning order; readers order by journal id."]
pub(crate) struct DirectJournals<'a> {
    store: &'a SqliteStore,
    held: Option<Vec<JournalPlacement>>,
    #[doc = r" Posting line keys already stored in this build. A line is entered only after it already existed,"]
    #[doc = r" so shared lines are remembered and lines that occur once are not."]
    lines: HashMap<String, i64>,
    #[doc = r" Lightning node connections, whose onchain wallet is their `node_wallet` instrument."]
    nodes: BTreeSet<ConnectionId>,
}

#[doc = r" A Lightning node's onchain postings move its node wallet; every other instrument is kept."]
fn place(nodes: &BTreeSet<ConnectionId>, instrument: Instrument) -> Instrument {
    if instrument.kind() == InstrumentKind::Wallet && nodes.contains(&instrument.connection_id()) {
        Instrument::node_wallet(instrument.connection_id())
    } else {
        instrument
    }
}

fn nodes(store: &SqliteStore) -> Result<BTreeSet<ConnectionId>, ProjectionError> {
    Ok(store
        .connection_sources()
        .map_err(ProjectionError::SourceStorage)?
        .into_iter()
        .filter(|source| source.node)
        .map(|source| source.connection_id)
        .collect())
}

impl<'a> DirectJournals<'a> {
    #[doc = r" A build that replaces every journal. Secondary indexes are dropped before the tables are"]
    #[doc = r" cleared, so the delete does not maintain them; they are built again after the journals are placed."]
    pub(crate) fn full(store: &'a SqliteStore) -> Result<Self, ProjectionError> {
        store
            .drop_journal_indexes()
            .map_err(ProjectionError::SourceStorage)?;
        store
            .clear_journals()
            .map_err(ProjectionError::SourceStorage)?;
        Ok(Self {
            store,
            held: None,
            lines: HashMap::new(),
            nodes: nodes(store)?,
        })
    }

    #[doc = r" A build that replaces only the journals of its dirty units."]
    pub(crate) fn incremental(store: &'a SqliteStore) -> Result<Self, ProjectionError> {
        Ok(Self {
            store,
            held: Some(Vec::new()),
            lines: HashMap::new(),
            nodes: nodes(store)?,
        })
    }

    pub(crate) fn push(
        &mut self,
        journal: JournalEnvelope,
        unit: Option<(i64, Vec<u8>)>,
    ) -> Result<(), ProjectionError> {
        let journal = journal.map_instruments(|instrument| place(&self.nodes, instrument));
        if let Some(held) = self.held.as_mut() {
            held.push((journal, unit));
            return Ok(());
        }
        self.store
            .place_journal_lines(
                &journal,
                unit.as_ref().map(|(kind, key)| (*kind, key.as_slice())),
                None,
                &mut self.lines,
            )
            .map_err(ProjectionError::SourceStorage)?;
        Ok(())
    }

    #[doc = r" Replaces the dirty units' journals with the held ones."]
    pub(crate) fn finish(mut self, dirty: Option<&DirtyUnits>) -> Result<(), ProjectionError> {
        let full = self.held.is_none();
        if let Some(held) = self.held.take() {
            let dirty = dirty.ok_or(ProjectionError::InvalidRequest(
                "an incremental journal build has no dirty units",
            ))?;
            self.store
                .delete_dirty_journals(dirty)
                .map_err(ProjectionError::SourceStorage)?;
            for (journal, unit) in held {
                let placed = self
                    .store
                    .place_journal_lines(
                        &journal,
                        unit.as_ref().map(|(kind, key)| (*kind, key.as_slice())),
                        Some(dirty),
                        &mut self.lines,
                    )
                    .map_err(ProjectionError::SourceStorage)?;
                if placed {}
            }
        }
        if full {
            self.store
                .create_journal_indexes()
                .map_err(ProjectionError::SourceStorage)?;
        }
        Ok(())
    }
}

#[doc = r" Where a planner sends each journal it produces: the process build's [`DirectJournals`], or, for the"]
#[doc = r" archived archive, the sorted run files."]
pub(crate) type PushJournal<'a> =
    dyn FnMut(JournalEnvelope, Option<(i64, Vec<u8>)>) -> Result<(), ProjectionError> + 'a;
