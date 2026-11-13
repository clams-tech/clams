#![doc = "How a full resync stages a chain or Liquid checkpoint: only the checkpoint that completes the scan stores the scan position and finishes the pass."]

use clams_ledger::Revision;
use clams_storage_sqlite::{FrontierUpdate, FullPass, ScanCompletion, SourceCursor};

#[doc = "The scan-position parts of one checkpoint that a full resync holds back."]
pub(crate) struct ScanPosition<'a> {
    pub(crate) frontier: &'a mut Option<FrontierUpdate>,
    pub(crate) cursors: &'a mut Vec<SourceCursor>,
    pub(crate) completion: Option<ScanCompletion>,
}

#[doc = "The full-pass stamp of a checkpoint of the pass that started at `mark`, or `None` outside a full resync."]
#[doc = ""]
#[doc = "A checkpoint without a completion marker keeps the stored scan position: its frontier and cursors"]
#[doc = "are dropped so an interrupted pass leaves the old position in place. The checkpoint that completes the"]
#[doc = "scan stores its position and finishes the pass, removing every row the pass did not return."]
pub(crate) fn stage(position: &mut ScanPosition<'_>, mark: Option<Revision>) -> Option<FullPass> {
    let mark = mark?;
    let finish = position.completion.is_some();
    if !finish {
        *position.frontier = None;
        position.cursors.clear();
    }
    Some(FullPass { mark, finish })
}
