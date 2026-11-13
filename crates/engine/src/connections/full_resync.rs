#![doc = "A full resync in progress: the revision mark its rows are restamped above and the cursors it holds back until it completes."]

use clams_ledger::Revision;
use clams_storage_sqlite::{
    ChainCheckpoint, FullPass, SourceCursor, SqliteStorage, api::StorageError,
};

#[doc = "One connection's full resync while it runs."]
#[doc = ""]
#[doc = "The stored cursors stay as they were until the pass completes; the pass resumes from the"]
#[doc = "cursors it holds here, and its final checkpoint replaces the stored cursors with them, so a stream that"]
#[doc = "returned nothing has none, and removes every row it did not return."]
pub(crate) struct FullResync {
    mark: Revision,
    held: Vec<SourceCursor>,
}

impl FullResync {
    #[doc = "Starts a pass at the book's current root data revision, which no row of the pass will be stamped with."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the root revision cannot be read."]
    pub(crate) fn begin(store: &SqliteStorage) -> Result<Self, StorageError> {
        Ok(Self {
            mark: store.root_info()?.data_revision,
            held: Vec::new(),
        })
    }

    #[doc = "The stamp of one of the pass's checkpoints; `finish` marks the one that completes it."]
    pub(crate) const fn pass(&self, finish: bool) -> FullPass {
        FullPass {
            mark: self.mark,
            finish,
        }
    }

    #[doc = "Stamps one node checkpoint of the pass. A checkpoint that does not `finish` the pass has its"]
    #[doc = "cursors held back in memory; the finishing one stores every held cursor with its own."]
    pub(crate) fn stage(&mut self, finish: bool, chain: &mut ChainCheckpoint) {
        if finish {
            let mut cursors = self.held.clone();
            cursors.append(&mut chain.cursors);
            chain.cursors = cursors;
        } else {
            self.hold(std::mem::take(&mut chain.cursors));
        }
        chain.full_pass = Some(self.pass(finish));
    }

    #[doc = "Keeps `cursors` in memory instead of storing them, each replacing the held cursor of its stream."]
    fn hold(&mut self, cursors: Vec<SourceCursor>) {
        for cursor in cursors {
            match self
                .held
                .iter_mut()
                .find(|held| held.stream == cursor.stream)
            {
                Some(held) => *held = cursor,
                None => self.held.push(cursor),
            }
        }
    }

    #[doc = "The cursors the pass has reached so far."]
    pub(crate) fn held(&self) -> &[SourceCursor] {
        &self.held
    }
}
