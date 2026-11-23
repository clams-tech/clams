#![doc = "Recovers Lightning activity from effective clearing accounts and existing payment-hash units."]

use crate::{
    JournalReadError, effective_journal::effective_journal_cow, journal_read::LightningUnitPeers,
};
use clams_chart::{AssetAccount, ChartOfAccounts, StandardAccount};
use clams_core::lightning_profitability::prepare_profitability;
use clams_journal::lightning_policy::LightningProfitabilityPolicy;
use clams_journal::{ActivityKind, LightningActivityKind};
use clams_ledger::{AssetId, ConnectionId, JournalGroup};
use clams_reports::lightning_profitability::{ProfitEvent, ProfitScope};
use clams_storage_sqlite::api::journal::JournalEvent;

pub(super) fn prepare(
    event: &JournalEvent,
    journal: &JournalGroup,
    scope: ProfitScope,
    chart: &ChartOfAccounts,
    peers: &LightningUnitPeers<'_>,
    policy: Option<&LightningProfitabilityPolicy>,
) -> Result<Option<ProfitEvent>, JournalReadError> {
    Ok(
        resolve(event, journal, scope.bitcoin_asset, scope.node, peers)?.map(|activity| {
            let fee = policy
                .and_then(|policy| policy.fees.get(activity.as_str()))
                .copied();
            prepare_profitability(journal, activity, scope, chart, fee)
        }),
    )
}

fn resolve(
    event: &JournalEvent,
    journal: &JournalGroup,
    asset: AssetId,
    node: ConnectionId,
    peers: &LightningUnitPeers<'_>,
) -> Result<Option<ActivityKind>, JournalReadError> {
    let direction = match event.origin.canonical_kind() {
        "lightning-forward" => {
            return Ok(Some(ActivityKind::Lightning(
                LightningActivityKind::Forward,
            )));
        }
        "lightning-payment" | "lightning-payment-part" => LightningActivityKind::Send,
        "lightning-invoice" => LightningActivityKind::Receive,
        _ => {
            return Ok(ActivityKind::ALL.into_iter().find(|activity| {
                activity.as_str() == event.kind
                    && matches!(
                        activity,
                        ActivityKind::Lightning(_) | ActivityKind::Channel(_)
                    )
            }));
        }
    };
    let clearing = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    if !journal
        .postings()
        .iter()
        .any(|posting| posting.asset_id() == asset && posting.account_id() == clearing)
    {
        return Ok(Some(ActivityKind::Lightning(direction)));
    }
    let mut other = false;
    let mut same = false;
    for peer_id in peers.unit_ids(journal.id()).into_iter().flatten() {
        if peer_id == journal.id() {
            continue;
        }
        let Some(peer_event) = peers.peer(peer_id) else {
            continue;
        };
        let Some(peer) = effective_journal_cow(peer_event)? else {
            continue;
        };
        for posting in peer
            .postings()
            .iter()
            .filter(|posting| posting.asset_id() == asset && posting.account_id() == clearing)
        {
            same |= posting.connection_id() == node;
            other |= posting.connection_id() != node;
        }
    }
    Ok(Some(ActivityKind::Lightning(if same && !other {
        LightningActivityKind::Rebalance
    } else {
        LightningActivityKind::Transfer
    })))
}
