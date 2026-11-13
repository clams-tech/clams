#![doc = "Folds Electrum script histories into one member window after the gap limit."]

use std::collections::BTreeMap;

use bitcoin::Txid;
use clams_source::electrum::{HistoryEntry, ScriptHash};
use clams_storage_sqlite::WatchedScript;

use super::{error::ElectrumSyncError, rpc::status_bytes};
use crate::connections::chain_sync::{MemberProgress, ScriptEntry};

pub(super) fn script_hash(entry: &ScriptEntry) -> ScriptHash {
    ScriptHash::from_script(bitcoin::Script::from_bytes(&entry.script))
}

#[doc = "What one member window contributes after the gap limit is applied in memory."]
pub(super) struct WindowFold {
    pub(super) progress: MemberProgress,
    pub(super) watched: Vec<WatchedScript>,
}

#[doc = "Confirmed `(txid, height)` pairs; rows below height 1 never reach the archive."]
pub(super) type Confirmed = BTreeMap<Txid, u32>;

pub(super) fn confirmed_height(entry: &HistoryEntry) -> Result<Option<u32>, ElectrumSyncError> {
    if entry.height < 1 {
        return Ok(None);
    }
    Ok(Some(u32::try_from(entry.height)?))
}

pub(super) fn merge_confirmed(
    confirmed: &mut Confirmed,
    entries: &[HistoryEntry],
) -> Result<bool, ElectrumSyncError> {
    let mut used = false;
    for entry in entries {
        if let Some(height) = confirmed_height(entry)? {
            confirmed.insert(entry.txid, height);
            used = true;
        }
    }
    Ok(used)
}

pub(super) fn watched_script(
    member: u32,
    entry: &ScriptEntry,
    entries: &[HistoryEntry],
) -> Result<WatchedScript, ElectrumSyncError> {
    Ok(WatchedScript {
        member,
        index: entry.index,
        script_hash: *script_hash(entry).as_bytes(),
        script: entry.script.clone(),
        status: status_bytes(entries)?,
    })
}

#[doc = "Folds the histories of one window into progress, watched scripts and confirmed pairs."]
#[doc = ""]
#[doc = "Scripts are consumed in index order. Once the gap limit is met the remaining scripts of the"]
#[doc = "window are dropped, so nothing past the stopping point is archived."]
pub(super) fn fold_window(
    mut progress: MemberProgress,
    scripts: &[ScriptEntry],
    histories: &[Vec<HistoryEntry>],
    confirmed: &mut Confirmed,
) -> Result<WindowFold, ElectrumSyncError> {
    let mut watched = Vec::with_capacity(scripts.len());
    for (entry, history) in scripts.iter().zip(histories) {
        if progress.is_done() {
            break;
        }
        if merge_confirmed(confirmed, history)? {
            progress.unused_gap = 0;
        } else {
            progress.unused_gap = progress.unused_gap.saturating_add(1);
        }
        progress.next_index = entry.index.saturating_add(1);
        watched.push(watched_script(progress.spec.member, entry, history)?);
    }
    Ok(WindowFold { progress, watched })
}
