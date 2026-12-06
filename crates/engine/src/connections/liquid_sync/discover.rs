#![doc = "Finite and gap-limited Liquid script discovery over Electrum or Esplora."]

use clams_storage_sqlite::api::catalogue::{LiquidDescriptorMember, WalletDiscoveryPolicy};
use clams_storage_sqlite::{FrontierMember, LiquidHeader, StopReason, WatchedScript};

use super::{
    error::LiquidSyncError,
    fold::{Confirmed, LiquidScript},
    session::Session,
    sync::LiquidSyncSpec,
};
use crate::connections::chain_sync::{ChainSyncKind, ChainSyncOutcome};

const DISCOVER_BATCH: u32 = 32;

pub(super) struct Discovered {
    pub(super) confirmed: Confirmed,
    pub(super) watched: Vec<WatchedScript>,
    pub(super) frontier: Vec<FrontierMember>,
}

#[derive(Clone, Copy)]
pub(super) struct MemberCursor<'a> {
    pub(super) ordinal: u32,
    pub(super) member: &'a LiquidDescriptorMember,
    pub(super) start_index: u32,
    pub(super) unused_gap: u32,
}

impl Session<'_> {
    #[doc = "Discovers scripts across every configured Liquid member (finite or gap-limited) and commits history."]
    pub(super) fn scan(
        &mut self,
        spec: &LiquidSyncSpec<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        tip: &LiquidHeader,
        kind: ChainSyncKind,
    ) -> Result<ChainSyncOutcome, LiquidSyncError> {
        let mut discovered = Discovered {
            confirmed: Confirmed::new(),
            watched: Vec::new(),
            frontier: Vec::new(),
        };
        self.scripts.clear();
        for (ordinal, member) in spec.settings.members.iter().enumerate() {
            let cursor = MemberCursor {
                ordinal: u32::try_from(ordinal)?,
                member,
                start_index: member.start,
                unused_gap: 0,
            };
            match self.discover_member(cursor, stop, &mut discovered)? {
                Ok(frontier) => discovered.frontier.push(frontier),
                Err(reason) => return Ok(self.stopped(kind, tip, reason)),
            }
        }
        self.commit_discovered(spec, stop, tip, discovered, kind)
    }

    #[doc = "Discovers scripts for one member from `cursor`, appending to `discovered`."]
    pub(super) fn discover_member(
        &mut self,
        cursor: MemberCursor<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        discovered: &mut Discovered,
    ) -> Result<Result<FrontierMember, StopReason>, LiquidSyncError> {
        match cursor.member.policy {
            WalletDiscoveryPolicy::GapLimited { gap_limit } => {
                self.discover_gap_limited(cursor, gap_limit, stop, discovered)
            }
            WalletDiscoveryPolicy::Finite | _ => self.discover_finite(cursor, stop, discovered),
        }
    }

    fn discover_finite(
        &mut self,
        cursor: MemberCursor<'_>,
        stop: &mut impl FnMut() -> Option<StopReason>,
        discovered: &mut Discovered,
    ) -> Result<Result<FrontierMember, StopReason>, LiquidSyncError> {
        let mut index = cursor.start_index;
        while index < cursor.member.end_exclusive {
            if let Some(reason) = stop() {
                return Ok(Err(reason));
            }
            let chunk_end = index
                .saturating_add(DISCOVER_BATCH)
                .min(cursor.member.end_exclusive);
            let batch = derive_batch(cursor.ordinal, cursor.member, index, chunk_end)?;
            self.query_batch(&batch, discovered)?;
            self.scripts.extend(batch);
            index = chunk_end;
        }
        Ok(Ok(FrontierMember {
            member: cursor.ordinal,
            next_index: cursor.member.end_exclusive,
            unused_gap: 0,
        }))
    }

    fn discover_gap_limited(
        &mut self,
        cursor: MemberCursor<'_>,
        gap_limit: u32,
        stop: &mut impl FnMut() -> Option<StopReason>,
        discovered: &mut Discovered,
    ) -> Result<Result<FrontierMember, StopReason>, LiquidSyncError> {
        let mut index = cursor.start_index;
        let mut unused_gap = cursor.unused_gap;
        let chunk_size = gap_limit.clamp(1, DISCOVER_BATCH);
        while index < cursor.member.end_exclusive && unused_gap < gap_limit {
            if let Some(reason) = stop() {
                return Ok(Err(reason));
            }
            let remaining_gap = gap_limit.saturating_sub(unused_gap);
            let chunk_len = remaining_gap.min(chunk_size).max(1);
            let chunk_end = index
                .saturating_add(chunk_len)
                .min(cursor.member.end_exclusive);
            let batch = derive_batch(cursor.ordinal, cursor.member, index, chunk_end)?;
            let refs: Vec<&LiquidScript> = batch.iter().collect();
            let histories = self.rpc.histories(&refs)?;
            self.stats.scripts_queried = self
                .stats
                .scripts_queried
                .saturating_add(u64::try_from(refs.len())?);
            for (script, history) in batch.iter().zip(histories) {
                let used = !history.confirmed.is_empty() || history.status.is_some();
                unused_gap = if used {
                    0
                } else {
                    unused_gap.saturating_add(1)
                };
                discovered.confirmed.extend(history.confirmed);
                self.coords.extend(
                    history
                        .coords
                        .into_iter()
                        .map(|header| (header.height, header)),
                );
                discovered.watched.push(script.watched(history.status));
            }
            self.scripts.extend(batch);
            index = chunk_end;
        }
        Ok(Ok(FrontierMember {
            member: cursor.ordinal,
            next_index: index,
            unused_gap,
        }))
    }

    fn query_batch(
        &mut self,
        batch: &[LiquidScript],
        discovered: &mut Discovered,
    ) -> Result<(), LiquidSyncError> {
        let refs: Vec<&LiquidScript> = batch.iter().collect();
        let histories = self.rpc.histories(&refs)?;
        self.stats.scripts_queried = self
            .stats
            .scripts_queried
            .saturating_add(u64::try_from(refs.len())?);
        for (script, history) in batch.iter().zip(histories) {
            discovered.confirmed.extend(history.confirmed);
            self.coords.extend(
                history
                    .coords
                    .into_iter()
                    .map(|header| (header.height, header)),
            );
            discovered.watched.push(script.watched(history.status));
        }
        Ok(())
    }
}

fn derive_batch(
    member_ordinal: u32,
    member: &LiquidDescriptorMember,
    start: u32,
    end_exclusive: u32,
) -> Result<Vec<LiquidScript>, LiquidSyncError> {
    let derived = member.derive_range(start, end_exclusive)?;
    Ok(derived
        .into_iter()
        .map(|(index, script)| LiquidScript {
            member: member_ordinal,
            index,
            script: script.into_bytes(),
        })
        .collect())
}
