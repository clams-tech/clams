#![doc = "Exact pairing of direct multi-connection transfers and correlated clearing legs."]

use std::collections::BTreeMap;

use clams_ledger::{Amount, AssetId, ConnectionId, Decimal, EntrySide};

use super::{
    ClearingGroup, ClearingLeg, DirectTransferPosting, FlowError, InternalTransferFlow, NetTotals,
    TransferMechanism, UnmatchedClearingFlow,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct InternalKey {
    from: ConnectionId,
    to: ConnectionId,
    asset_id: AssetId,
    mechanism: TransferMechanism,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct UnmatchedKey {
    connection_id: ConnectionId,
    asset_id: AssetId,
    is_credit: bool,
    mechanism: TransferMechanism,
}

pub(super) fn pair_internal_flows(
    clearing_legs: &[ClearingLeg],
    direct_postings: &[DirectTransferPosting],
) -> Result<(Vec<InternalTransferFlow>, Vec<UnmatchedClearingFlow>), FlowError> {
    let mut internal_acc = BTreeMap::<InternalKey, (u64, Decimal, u8)>::new();
    let mut unmatched_acc = BTreeMap::<UnmatchedKey, (u64, Decimal, u8)>::new();
    fold_direct_transfers(direct_postings, &mut internal_acc, &mut unmatched_acc)?;
    fold_clearing_legs(clearing_legs, &mut internal_acc, &mut unmatched_acc)?;
    let internal = collect_internal(internal_acc)?;
    let unmatched = collect_unmatched(unmatched_acc)?;
    Ok((internal, unmatched))
}

fn collect_internal(
    acc: BTreeMap<InternalKey, (u64, Decimal, u8)>,
) -> Result<Vec<InternalTransferFlow>, FlowError> {
    let mut rows = acc
        .into_iter()
        .map(|(key, (count, sum, precision))| {
            Ok(InternalTransferFlow {
                from_connection_id: key.from,
                to_connection_id: key.to,
                asset_id: key.asset_id,
                mechanism: key.mechanism,
                count,
                amount: Amount::new(sum, precision)?,
            })
        })
        .collect::<Result<Vec<_>, FlowError>>()?;
    rows.sort_by(|left, right| {
        right
            .amount
            .value()
            .cmp(&left.amount.value())
            .then_with(|| left.from_connection_id.cmp(&right.from_connection_id))
            .then_with(|| left.to_connection_id.cmp(&right.to_connection_id))
            .then_with(|| left.asset_id.cmp(&right.asset_id))
            .then_with(|| left.mechanism.cmp(&right.mechanism))
    });
    Ok(rows)
}

fn collect_unmatched(
    acc: BTreeMap<UnmatchedKey, (u64, Decimal, u8)>,
) -> Result<Vec<UnmatchedClearingFlow>, FlowError> {
    let mut rows = acc
        .into_iter()
        .map(|(key, (count, sum, precision))| {
            Ok(UnmatchedClearingFlow {
                connection_id: key.connection_id,
                asset_id: key.asset_id,
                side: if key.is_credit {
                    EntrySide::Credit
                } else {
                    EntrySide::Debit
                },
                mechanism: key.mechanism,
                count,
                amount: Amount::new(sum, precision)?,
            })
        })
        .collect::<Result<Vec<_>, FlowError>>()?;
    rows.sort_by(|left, right| {
        right
            .amount
            .value()
            .cmp(&left.amount.value())
            .then_with(|| left.connection_id.cmp(&right.connection_id))
            .then_with(|| left.asset_id.cmp(&right.asset_id))
            .then_with(|| left.mechanism.cmp(&right.mechanism))
    });
    Ok(rows)
}

fn fold_direct_transfers(
    postings: &[DirectTransferPosting],
    internal: &mut BTreeMap<InternalKey, (u64, Decimal, u8)>,
    unmatched: &mut BTreeMap<UnmatchedKey, (u64, Decimal, u8)>,
) -> Result<(), FlowError> {
    let mut grouped = BTreeMap::<(i64, AssetId), BTreeMap<ConnectionId, NetTotals>>::new();
    for item in postings {
        let entry = grouped
            .entry((item.journal_key, item.asset_id))
            .or_default()
            .entry(item.connection_id)
            .or_default();
        entry.precision = entry.precision.max(item.amount.precision());
        match item.side {
            EntrySide::Debit => {
                entry.debit = entry
                    .debit
                    .checked_add(item.amount.value())
                    .ok_or(FlowError::Overflow)?;
            }
            EntrySide::Credit => {
                entry.credit = entry
                    .credit
                    .checked_add(item.amount.value())
                    .ok_or(FlowError::Overflow)?;
            }
        }
    }
    for ((_, asset_id), by_conn) in grouped {
        pair_direct_group(asset_id, by_conn, internal, unmatched)?;
    }
    Ok(())
}

fn pair_direct_group(
    asset_id: AssetId,
    by_conn: BTreeMap<ConnectionId, NetTotals>,
    internal: &mut BTreeMap<InternalKey, (u64, Decimal, u8)>,
    unmatched: &mut BTreeMap<UnmatchedKey, (u64, Decimal, u8)>,
) -> Result<(), FlowError> {
    let (senders, receivers) = split_direct_sides(by_conn)?;
    if senders.is_empty() || receivers.is_empty() {
        return Ok(());
    }
    if try_pair_direct_one_to_many(asset_id, &senders, &receivers, internal)? {
        return Ok(());
    }
    record_unmatched_direct(asset_id, &senders, &receivers, unmatched)
}

type SideEntry = (ConnectionId, Decimal, u8);

fn split_direct_sides(
    by_conn: BTreeMap<ConnectionId, NetTotals>,
) -> Result<(Vec<SideEntry>, Vec<SideEntry>), FlowError> {
    let mut senders = Vec::new();
    let mut receivers = Vec::new();
    for (conn, net) in by_conn {
        if net.credit > net.debit {
            let amount = net
                .credit
                .checked_sub(net.debit)
                .ok_or(FlowError::Overflow)?;
            senders.push((conn, amount, net.precision));
        } else if net.debit > net.credit {
            let amount = net
                .debit
                .checked_sub(net.credit)
                .ok_or(FlowError::Overflow)?;
            receivers.push((conn, amount, net.precision));
        }
    }
    Ok((senders, receivers))
}

fn try_pair_direct_one_to_many(
    asset_id: AssetId,
    senders: &[SideEntry],
    receivers: &[SideEntry],
    internal: &mut BTreeMap<InternalKey, (u64, Decimal, u8)>,
) -> Result<bool, FlowError> {
    if let [(sender, sent, s_prec)] = senders {
        let recv_total = sum_decimals(receivers.iter().map(|(_, value, _)| *value))?;
        if recv_total <= *sent {
            for &(receiver, received, r_prec) in receivers {
                let key = InternalKey {
                    from: *sender,
                    to: receiver,
                    asset_id,
                    mechanism: TransferMechanism::Onchain,
                };
                add_internal(internal, key, received, (*s_prec).max(r_prec))?;
            }
            return Ok(true);
        }
    }
    if let [(receiver, received, r_prec)] = receivers {
        let send_total = sum_decimals(senders.iter().map(|(_, value, _)| *value))?;
        if send_total <= *received {
            for &(sender, sent, s_prec) in senders {
                let key = InternalKey {
                    from: sender,
                    to: *receiver,
                    asset_id,
                    mechanism: TransferMechanism::Onchain,
                };
                add_internal(internal, key, sent, s_prec.max(*r_prec))?;
            }
            return Ok(true);
        }
    }
    Ok(false)
}

fn record_unmatched_direct(
    asset_id: AssetId,
    senders: &[SideEntry],
    receivers: &[SideEntry],
    unmatched: &mut BTreeMap<UnmatchedKey, (u64, Decimal, u8)>,
) -> Result<(), FlowError> {
    for &(conn, amount, precision) in senders {
        let key = UnmatchedKey {
            connection_id: conn,
            asset_id,
            is_credit: false,
            mechanism: TransferMechanism::Onchain,
        };
        add_unmatched(unmatched, key, amount, precision)?;
    }
    for &(conn, amount, precision) in receivers {
        let key = UnmatchedKey {
            connection_id: conn,
            asset_id,
            is_credit: true,
            mechanism: TransferMechanism::Onchain,
        };
        add_unmatched(unmatched, key, amount, precision)?;
    }
    Ok(())
}

fn fold_clearing_legs(
    legs: &[ClearingLeg],
    internal: &mut BTreeMap<InternalKey, (u64, Decimal, u8)>,
    unmatched: &mut BTreeMap<UnmatchedKey, (u64, Decimal, u8)>,
) -> Result<(), FlowError> {
    let mut grouped = BTreeMap::<(&ClearingGroup, AssetId), Vec<&ClearingLeg>>::new();
    for leg in legs {
        grouped
            .entry((&leg.group, leg.asset_id))
            .or_default()
            .push(leg);
    }
    for ((group, asset_id), members) in grouped {
        pair_clearing_group(group.mechanism(), asset_id, &members, internal, unmatched)?;
    }
    Ok(())
}

fn pair_clearing_group(
    mechanism: TransferMechanism,
    asset_id: AssetId,
    members: &[&ClearingLeg],
    internal: &mut BTreeMap<InternalKey, (u64, Decimal, u8)>,
    unmatched: &mut BTreeMap<UnmatchedKey, (u64, Decimal, u8)>,
) -> Result<(), FlowError> {
    let mut departures = BTreeMap::<ConnectionId, (Decimal, u8)>::new();
    let mut arrivals = BTreeMap::<ConnectionId, (Decimal, u8)>::new();
    for leg in members {
        let target = match leg.side {
            EntrySide::Debit => &mut departures,
            EntrySide::Credit => &mut arrivals,
        };
        let entry = target
            .entry(leg.connection_id)
            .or_insert((Decimal::ZERO, 0));
        entry.0 = entry
            .0
            .checked_add(leg.amount.value())
            .ok_or(FlowError::Overflow)?;
        entry.1 = entry.1.max(leg.amount.precision());
    }
    let dep_sum = sum_decimals(departures.values().map(|(v, _)| *v))?;
    let arr_sum = sum_decimals(arrivals.values().map(|(v, _)| *v))?;
    let amounts_match = match mechanism {
        TransferMechanism::UserLink => dep_sum >= arr_sum && departures.len() == 1,
        TransferMechanism::Lightning | TransferMechanism::Linked | TransferMechanism::Onchain => {
            dep_sum == arr_sum && (departures.len() == 1 || arrivals.len() == 1)
        }
    };
    let paired = amounts_match && !departures.is_empty() && !arrivals.is_empty();
    if paired {
        return emit_paired_clearing(mechanism, asset_id, &departures, &arrivals, internal);
    }
    for leg in members {
        let key = UnmatchedKey {
            connection_id: leg.connection_id,
            asset_id,
            is_credit: matches!(leg.side, EntrySide::Credit),
            mechanism,
        };
        add_unmatched(unmatched, key, leg.amount.value(), leg.amount.precision())?;
    }
    Ok(())
}

fn emit_paired_clearing(
    mechanism: TransferMechanism,
    asset_id: AssetId,
    departures: &BTreeMap<ConnectionId, (Decimal, u8)>,
    arrivals: &BTreeMap<ConnectionId, (Decimal, u8)>,
    internal: &mut BTreeMap<InternalKey, (u64, Decimal, u8)>,
) -> Result<(), FlowError> {
    if let Some((&from, &(_, from_prec))) = departures.iter().next()
        && departures.len() == 1
    {
        for (&to, &(amount, to_prec)) in arrivals {
            let key = InternalKey {
                from,
                to,
                asset_id,
                mechanism,
            };
            add_internal(internal, key, amount, from_prec.max(to_prec))?;
        }
        return Ok(());
    }
    if let Some((&to, &(_, to_prec))) = arrivals.iter().next()
        && arrivals.len() == 1
    {
        for (&from, &(amount, from_prec)) in departures {
            let key = InternalKey {
                from,
                to,
                asset_id,
                mechanism,
            };
            add_internal(internal, key, amount, from_prec.max(to_prec))?;
        }
    }
    Ok(())
}

fn sum_decimals(values: impl Iterator<Item = Decimal>) -> Result<Decimal, FlowError> {
    let mut total = Decimal::ZERO;
    for value in values {
        total = total.checked_add(value).ok_or(FlowError::Overflow)?;
    }
    Ok(total)
}

fn add_internal(
    acc: &mut BTreeMap<InternalKey, (u64, Decimal, u8)>,
    key: InternalKey,
    amount: Decimal,
    precision: u8,
) -> Result<(), FlowError> {
    let entry = acc.entry(key).or_insert((0, Decimal::ZERO, 0));
    entry.0 = entry.0.checked_add(1).ok_or(FlowError::Overflow)?;
    entry.1 = entry.1.checked_add(amount).ok_or(FlowError::Overflow)?;
    entry.2 = entry.2.max(precision);
    Ok(())
}

fn add_unmatched(
    acc: &mut BTreeMap<UnmatchedKey, (u64, Decimal, u8)>,
    key: UnmatchedKey,
    amount: Decimal,
    precision: u8,
) -> Result<(), FlowError> {
    let entry = acc.entry(key).or_insert((0, Decimal::ZERO, 0));
    entry.0 = entry.0.checked_add(1).ok_or(FlowError::Overflow)?;
    entry.1 = entry.1.checked_add(amount).ok_or(FlowError::Overflow)?;
    entry.2 = entry.2.max(precision);
    Ok(())
}
