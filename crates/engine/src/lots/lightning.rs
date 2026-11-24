#![doc = "Combines effective Lightning transfer journals at the payment-hash unit's last member."]

use clams_chart::{AssetAccount, StandardAccount};
use clams_ledger::{Amount, AssetId, EntrySide, JournalGroup};
use clams_lots::JournalInput;
use clams_storage_sqlite::api::journal::JournalEvent;

use super::{LotsError, LotsRequest, manual::ManualTransfers, network::NetworkSelection};
use crate::{
    EngineJournalRead, effective_journal::effective_journal_cow, journal_read::LightningUnitPeers,
};

pub(super) fn clearing(journal: &JournalGroup, asset: AssetId) -> bool {
    journal.postings().iter().any(|posting| {
        posting.asset_id() == asset
            && posting.account_id()
                == StandardAccount::Asset(AssetAccount::InternalTransferClearing).id()
    })
}

pub(super) fn input(
    reader: &EngineJournalRead<'_>,
    peers_cache: Option<&LightningUnitPeers<'_>>,
    event: &JournalEvent,
    request: &LotsRequest,
    network: &NetworkSelection,
    manual: &ManualTransfers,
) -> Result<Option<(JournalInput, bool)>, LotsError> {
    let Some(journal) = effective_journal_cow(event)? else {
        return Ok(None);
    };
    if !network.contains(&journal)? {
        return Ok(None);
    }
    let Some((mut input, mut unknown)) =
        manual.input_for(event, &journal, request, &network.assets)?
    else {
        return Ok(None);
    };
    if !clearing(&journal, request.bitcoin_asset) {
        return Ok(Some((input, unknown)));
    }
    let fallback_peers;
    let members = if let Some(cache) = peers_cache {
        match cache.unit_ids(event.journal.id()) {
            Some(peer_ids) if peer_ids.len() >= 2 => collect_members(
                peer_ids.iter().filter_map(|id| cache.peer(id)),
                request,
                network,
            )?,
            Some(_) | None => return Ok(Some((input, unknown))),
        }
    } else {
        fallback_peers = reader.lightning_unit(event.journal.id())?;
        if fallback_peers.len() < 2 {
            return Ok(Some((input, unknown)));
        }
        collect_members(fallback_peers.iter(), request, network)?
    };
    input.price_override = None;
    input.settled = None;
    input.proceeds = None;
    input.fiat_fee = None;
    input.treatment = clams_lots::DisposalTreatment::Taxable;
    input.carryover = None;
    if members.len() < 2 || !balanced(&members, request.bitcoin_asset)? {
        return Ok(Some((input, true)));
    }
    if members
        .last()
        .is_some_and(|(last, _)| last.id() != journal.id())
    {
        return Ok(None);
    }
    input.postings.clear();
    for (member_journal, member_event) in members {
        if let Some((member, missing)) =
            manual.input_for(member_event, &member_journal, request, &network.assets)?
        {
            unknown |= missing;
            input.postings.extend(member.postings);
        }
    }
    Ok(Some((input, unknown)))
}

fn collect_members<'a>(
    peers: impl IntoIterator<Item = &'a JournalEvent>,
    request: &LotsRequest,
    network: &NetworkSelection,
) -> Result<Vec<(std::borrow::Cow<'a, JournalGroup>, &'a JournalEvent)>, LotsError> {
    let mut members = Vec::new();
    for peer in peers {
        if request
            .as_of
            .is_some_and(|cutoff| peer.journal.timestamp() > cutoff)
        {
            continue;
        }
        let Some(journal) = effective_journal_cow(peer)? else {
            continue;
        };
        if network.contains(&journal)? && clearing(&journal, request.bitcoin_asset) {
            members.push((journal, peer));
        }
    }
    Ok(members)
}

fn balanced(
    members: &[(std::borrow::Cow<'_, JournalGroup>, &JournalEvent)],
    asset: AssetId,
) -> Result<bool, LotsError> {
    let mut debits = Amount::zero(3)?;
    let mut credits = Amount::zero(3)?;
    let clearing_id = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    for (journal, _) in members {
        for posting in journal
            .postings()
            .iter()
            .filter(|posting| posting.asset_id() == asset && posting.account_id() == clearing_id)
        {
            match posting.side() {
                EntrySide::Debit => debits = debits.checked_add(posting.amount())?,
                EntrySide::Credit => credits = credits.checked_add(posting.amount())?,
            }
        }
    }
    Ok(debits == credits)
}
