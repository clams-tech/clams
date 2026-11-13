#![doc = "Round sizing for Bitcoin Core scans of gap-limited and finite members."]

use bitcoin::Script;
use clams_source::{bitcoin_rpc::Request, electrum::ScriptHash};
use clams_storage_sqlite::WatchedScript;
use serde_json::Value;

use super::{error::BitcoindSyncError, gathered::Lookup};
use crate::connections::chain_sync::{ChainPlan, MemberProgress, ScriptEntry, ScriptSource};

#[doc = "Fewest indexes a gap-limited member asks for in one round, so a round rarely repeats the chain pass."]
const MIN_WINDOW: u32 = 1_024;

#[doc = "Most indexes of a finite member scanned in one round."]
const MAX_WINDOW: u32 = 8_192;

#[doc = "Scripts derived per call, the derivation batch maximum."]
const DERIVE_CHUNK: u32 = 256;

#[doc = "The scripts one round scans: the indexes to derive, what Bitcoin Core is asked, what we match."]
pub(super) struct Round {
    pub(super) scripts: Vec<(u32, Vec<ScriptEntry>)>,
    pub(super) objects: Vec<Value>,
    pub(super) lookup: Lookup,
}

fn window_size(progress: &MemberProgress) -> u32 {
    let remaining = progress.spec.end.saturating_sub(progress.next_index);
    let wanted = progress
        .spec
        .gap_limit
        .map_or(MAX_WINDOW, |gap| gap.max(MIN_WINDOW));
    remaining.min(wanted)
}

fn derive_window(
    plan: &ChainPlan,
    member: u32,
    start: u32,
    end: u32,
) -> Result<Vec<ScriptEntry>, BitcoindSyncError> {
    let mut entries = Vec::new();
    let mut next = start;
    while next < end {
        let stop = next.saturating_add(DERIVE_CHUNK).min(end);
        entries.extend(plan.derive(member, next, stop)?);
        next = stop;
    }
    Ok(entries)
}

#[doc = "The scan objects for `entries`: one ranged descriptor when Core can derive them, else raw scripts."]
pub(super) fn scan_objects(
    plan: &ChainPlan,
    member: u32,
    start: u32,
    end: u32,
    entries: &[ScriptEntry],
) -> Result<Vec<Value>, BitcoindSyncError> {
    if let ScriptSource::Derived(members) = &plan.source {
        let derived = members
            .get(usize::try_from(member)?)
            .ok_or(BitcoindSyncError::Derivation)?;
        if let Some(descriptor) = derived.descriptor().filter(|_| derived.is_ranged()) {
            return Ok(vec![Request::ranged_scan_object(
                &descriptor.to_string(),
                start,
                end,
            )]);
        }
    }
    Ok(entries
        .iter()
        .flat_map(|entry| Request::scan_objects(&[Script::from_bytes(&entry.script)]))
        .collect())
}

impl Round {
    #[doc = "Derives the next window of every unfinished member."]
    pub(super) fn plan(
        plan: &ChainPlan,
        members: &[MemberProgress],
    ) -> Result<Self, BitcoindSyncError> {
        let mut round = Self {
            scripts: Vec::new(),
            objects: Vec::new(),
            lookup: Lookup::new(),
        };
        for progress in members.iter().filter(|progress| !progress.is_done()) {
            let member = progress.spec.member;
            let start = progress.next_index;
            let end = start.saturating_add(window_size(progress));
            let entries = derive_window(plan, member, start, end)?;
            round
                .objects
                .extend(scan_objects(plan, member, start, end, &entries)?);
            for entry in &entries {
                round
                    .lookup
                    .insert(entry.script.clone(), (member, entry.index));
            }
            round.scripts.push((member, entries));
        }
        Ok(round)
    }

    pub(super) fn script_count(&self) -> usize {
        self.scripts.iter().map(|(_, entries)| entries.len()).sum()
    }
}

pub(super) fn watched(member: u32, entry: &ScriptEntry, newest_use: Option<u32>) -> WatchedScript {
    WatchedScript {
        member,
        index: entry.index,
        script_hash: *ScriptHash::from_script(Script::from_bytes(&entry.script)).as_bytes(),
        script: entry.script.clone(),
        status: newest_use.map(|height| height.to_be_bytes().to_vec()),
    }
}
