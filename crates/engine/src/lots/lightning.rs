#![doc = "Combines effective Lightning transfer journals at the payment-hash unit's last member."]

use clams_chart::{AssetAccount, StandardAccount};
use clams_ledger::{Amount, AssetId, EntrySide, JournalGroup};
use clams_lots::JournalInput;
use clams_storage_sqlite::api::journal::JournalEvent;

use super::{LotsError, LotsRequest, manual::ManualTransfers, network::NetworkSelection};
use crate::{EngineJournalRead, effective_journal};

pub(super) fn clearing(journal: &JournalGroup, asset: AssetId) -> bool {
    journal.postings().iter().any(|posting| {
        posting.asset_id() == asset
            && posting.account_id()
                == StandardAccount::Asset(AssetAccount::InternalTransferClearing).id()
    })
}

pub(super) fn input(
    reader: &EngineJournalRead<'_>,
    event: &JournalEvent,
    request: &LotsRequest,
    network: &NetworkSelection,
    manual: &ManualTransfers,
) -> Result<Option<(JournalInput, bool)>, LotsError> {
    let Some(journal) = effective_journal(event)? else {
        return Ok(None);
    };
    if !network.contains(&journal)? {
        return Ok(None);
    }
    let Some((mut input, mut unknown)) = manual.input(event, request, &network.assets)? else {
        return Ok(None);
    };
    if !clearing(&journal, request.bitcoin_asset) {
        return Ok(Some((input, unknown)));
    }
    let peers = reader.lightning_unit(event.journal.id())?;
    if peers.len() < 2 {
        return Ok(Some((input, unknown)));
    }
    let members = members(peers, request, network)?;
    input.price_override = None;
    input.settled = None;
    input.proceeds = None;
    if members.len() < 2 || !balanced(&members, request.bitcoin_asset)? {
        return Ok(Some((input, true)));
    }
    if members
        .last()
        .is_some_and(|last| last.journal.id() != journal.id())
    {
        return Ok(None);
    }
    input.postings.clear();
    for event in members {
        if let Some((member, missing)) = manual.input(&event, request, &network.assets)? {
            unknown |= missing;
            input.postings.extend(member.postings);
        }
    }
    Ok(Some((input, unknown)))
}

fn members(
    peers: Vec<JournalEvent>,
    request: &LotsRequest,
    network: &NetworkSelection,
) -> Result<Vec<JournalEvent>, LotsError> {
    let mut members = Vec::new();
    for mut peer in peers {
        if request
            .as_of
            .is_some_and(|cutoff| peer.journal.timestamp() > cutoff)
        {
            continue;
        }
        if let Some(journal) = effective_journal(&peer)?
            && network.contains(&journal)?
            && clearing(&journal, request.bitcoin_asset)
        {
            peer.journal = journal;
            members.push(peer);
        }
    }
    Ok(members)
}

fn balanced(members: &[JournalEvent], asset: AssetId) -> Result<bool, LotsError> {
    let mut debits = Amount::zero(3)?;
    let mut credits = Amount::zero(3)?;
    for member in members {
        for posting in member.journal.postings().iter().filter(|posting| {
            posting.asset_id() == asset
                && posting.account_id()
                    == StandardAccount::Asset(AssetAccount::InternalTransferClearing).id()
        }) {
            match posting.side() {
                EntrySide::Debit => debits = debits.checked_add(posting.amount())?,
                EntrySide::Credit => credits = credits.checked_add(posting.amount())?,
            }
        }
    }
    Ok(debits == credits)
}
