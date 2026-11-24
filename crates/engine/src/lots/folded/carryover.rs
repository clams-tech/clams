#![doc = "Allocates event-level carryover basis pro rata across sibling acquisition journals of one source event."]

use std::collections::{BTreeSet, HashMap};

use clams_ledger::{AccountId, Amount, AssetId, EntrySide, JournalGroup, JournalId};
use clams_lots::CarryoverBasis;
use clams_storage_sqlite::api::journal::JournalEvent;

use crate::EngineJournalRead;
use crate::effective_journal::effective_journal_cow;
use crate::lots::{LotsError, LotsRequest};

pub(super) fn resolve_share(
    reader: &EngineJournalRead<'_>,
    event: &JournalEvent,
    total: CarryoverBasis,
    request: &LotsRequest,
    assets: &BTreeSet<AssetId>,
    cache: &mut HashMap<JournalId, CarryoverBasis>,
) -> Result<Option<CarryoverBasis>, LotsError> {
    if let Some(share) = cache.remove(event.journal.id()) {
        return Ok(Some(share));
    }
    let siblings = reader.journals_by_origin(&event.origin)?;
    if siblings.len() <= 1 {
        return Ok(Some(total));
    }
    let mut acquisitions = Vec::new();
    for sibling in &siblings {
        let Some(journal) = effective_journal_cow(sibling)? else {
            continue;
        };
        let qty = net_acquired_msats(&journal, assets, &request.owned_accounts)?;
        if qty > 0 {
            acquisitions.push((
                sibling.journal.timestamp(),
                sibling.journal.id().clone(),
                qty,
            ));
        }
    }
    if acquisitions.len() <= 1 {
        return Ok(Some(total));
    }
    acquisitions.sort_by(|left, right| (&left.0, &left.1).cmp(&(&right.0, &right.1)));
    let total_msats = acquisitions
        .iter()
        .try_fold(0_u64, |sum, (_, _, qty)| sum.checked_add(*qty))
        .ok_or(clams_lots::LotError::InvalidQuantity)?;
    let mut qty_left = Amount::from_msats(total_msats);
    let mut basis_left = total.basis;
    let mut loss_left = total.loss_basis;
    for (_, id, qty) in acquisitions {
        let qty_amount = Amount::from_msats(qty);
        let (basis_share, basis_rest) =
            basis_left.split_proportional_floor(qty_amount, qty_left)?;
        basis_left = basis_rest;
        let loss_share = match loss_left {
            Some(rem) => {
                let (share, rest) = rem.split_proportional_floor(qty_amount, qty_left)?;
                loss_left = Some(rest);
                Some(share)
            }
            None => None,
        };
        qty_left = qty_left.checked_sub(qty_amount)?;
        cache.insert(
            id,
            CarryoverBasis {
                basis: basis_share,
                acquired_at: total.acquired_at,
                loss_basis: loss_share,
            },
        );
    }
    Ok(cache.remove(event.journal.id()))
}

fn net_acquired_msats(
    journal: &JournalGroup,
    assets: &BTreeSet<AssetId>,
    owned: &BTreeSet<AccountId>,
) -> Result<u64, LotsError> {
    let mut net = 0_i128;
    for posting in journal.postings() {
        if !assets.contains(&posting.asset_id()) || !owned.contains(&posting.account_id()) {
            continue;
        }
        let mantissa = posting.amount().value().mantissa();
        net = match posting.side() {
            EntrySide::Debit => net
                .checked_add(mantissa)
                .ok_or(clams_lots::LotError::InvalidQuantity)?,
            EntrySide::Credit => net
                .checked_sub(mantissa)
                .ok_or(clams_lots::LotError::InvalidQuantity)?,
        };
    }
    if net <= 0 {
        return Ok(0);
    }
    u64::try_from(net).or(Err(clams_lots::LotError::InvalidQuantity.into()))
}
