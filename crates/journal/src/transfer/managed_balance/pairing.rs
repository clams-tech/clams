#![doc = "Plans a batch of managed-balance activities, pairing transfer sides that share a link key."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{AssetId, ConnectionId, Decimal, Instrument};

use super::legs::{resolve, unclassified};
use super::plan::{Placed, journal_id, plan};
use super::{
    BalanceEffect, ManagedBalanceActivity, ManagedBalanceError, ManagedBalanceIssue,
    ManagedBalanceOutcome, ManagedBalancePosting,
};

#[doc = r" Whether an activity owns its journal, with its proven counterpart, or is paired into another's."]
#[derive(Clone, Copy)]
enum Role<'a> {
    Owns(Option<Placed<'a>>),
    PairedInto(&'a ManagedBalanceActivity),
}

type Resolved = Result<Vec<Instrument>, Vec<ManagedBalanceIssue>>;

#[derive(Clone, Copy)]
struct Member<'a> {
    index: usize,
    side: Placed<'a>,
    effect: BalanceEffect,
}

#[doc = r" Plans every activity of a batch, in input order."]
#[doc = r""]
#[doc = r" `known` holds the deposit and credit account instruments the book's connections"]
#[doc = r" reported. Two activities pair when their clearing legs share a link key, asset and"]
#[doc = r" amount and move in opposite directions; the side whose clearing increases owns the"]
#[doc = r" journal and the other side reports [`ManagedBalancePosting::PairedInto`]. An activity"]
#[doc = r" whose clearing pairs with nothing, or with more than one activity or one moving the same"]
#[doc = r" way, posts alone with its clearing leg and raises the matching issue."]
#[doc = r""]
#[doc = r" The result for an activity depends only on it, `known`, and the activities sharing its"]
#[doc = r" link key, never on input order: an incremental build plans the changed activities with"]
#[doc = r" every activity sharing their link keys and gets what a full build gets for them."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`ManagedBalanceError::DuplicateActivity`] when one connection's event"]
#[doc = r" identifier appears twice, or an identifier error for a journal identity."]
pub fn plan_managed_balance_activities(
    activities: &[ManagedBalanceActivity],
    known: &BTreeSet<Instrument>,
) -> Result<Vec<ManagedBalanceOutcome>, ManagedBalanceError> {
    reject_duplicates(activities)?;
    let resolved = activities
        .iter()
        .map(|activity| resolve(activity, known))
        .collect::<Result<Vec<_>, _>>()?;
    let (roles, transfer_issues) = pair(activities, &resolved);
    activities
        .iter()
        .zip(&resolved)
        .zip(roles.into_iter().zip(transfer_issues))
        .map(|((activity, placement), (role, transfer_issue))| {
            let mut issues = unclassified(activity);
            let posting = match (placement, role) {
                (Err(account_issues), _) => {
                    issues.extend(account_issues.iter().cloned());
                    ManagedBalancePosting::Unposted
                }
                (Ok(_), Role::PairedInto(owner)) => {
                    ManagedBalancePosting::PairedInto(journal_id(owner)?)
                }
                (Ok(instruments), Role::Owns(counterpart)) => ManagedBalancePosting::Journal(plan(
                    Placed {
                        activity,
                        instruments,
                    },
                    counterpart,
                )?),
            };
            issues.extend(transfer_issue);
            issues.sort();
            Ok(ManagedBalanceOutcome { posting, issues })
        })
        .collect()
}

fn reject_duplicates(activities: &[ManagedBalanceActivity]) -> Result<(), ManagedBalanceError> {
    let mut seen = BTreeSet::<(ConnectionId, &str)>::new();
    for activity in activities {
        if !seen.insert((activity.connection(), activity.source_event_id())) {
            return Err(ManagedBalanceError::DuplicateActivity {
                connection: activity.connection(),
                source_event_id: activity.source_event_id().to_owned(),
            });
        }
    }
    Ok(())
}

#[doc = r" Each activity's transfer role and transfer issue, grouping the postable activities"]
#[doc = r" by clearing link key, asset and amount."]
fn pair<'a>(
    activities: &'a [ManagedBalanceActivity],
    resolved: &'a [Resolved],
) -> (Vec<Role<'a>>, Vec<Option<ManagedBalanceIssue>>) {
    let mut groups = BTreeMap::<(&str, AssetId, Decimal), Vec<Member<'a>>>::new();
    for (index, (activity, placement)) in activities.iter().zip(resolved).enumerate() {
        if let (Some((leg, link_key)), Ok(instruments)) = (activity.clearing(), placement) {
            groups
                .entry((link_key, activity.asset(), leg.amount.value()))
                .or_default()
                .push(Member {
                    index,
                    side: Placed {
                        activity,
                        instruments,
                    },
                    effect: leg.effect,
                });
        }
    }
    let mut roles = vec![Role::Owns(None); activities.len()];
    let mut issues = vec![None; activities.len()];
    for ((link_key, _, _), members) in groups {
        let (issue, assigned) = group_roles(link_key, &members);
        for (member, role) in members.iter().zip(assigned) {
            if let Some(slot) = roles.get_mut(member.index) {
                *slot = role;
            }
            if let Some(slot) = issues.get_mut(member.index) {
                slot.clone_from(&issue);
            }
        }
    }
    (roles, issues)
}

#[doc = r" The issue of one link group and the role of each of its members."]
fn group_roles<'a>(
    link_key: &str,
    members: &[Member<'a>],
) -> (Option<ManagedBalanceIssue>, Vec<Role<'a>>) {
    let alone = vec![Role::Owns(None); members.len()];
    match members {
        [first, second] if first.effect != second.effect => {
            let roles = if first.effect == BalanceEffect::Increase {
                vec![
                    Role::Owns(Some(second.side)),
                    Role::PairedInto(first.side.activity),
                ]
            } else {
                vec![
                    Role::PairedInto(second.side.activity),
                    Role::Owns(Some(first.side)),
                ]
            };
            (None, roles)
        }
        [_, _] => (
            Some(ManagedBalanceIssue::TransferDirectionConflict {
                link_key: link_key.to_owned(),
            }),
            alone,
        ),
        [_] => (
            Some(ManagedBalanceIssue::TransferUnmatched {
                link_key: link_key.to_owned(),
            }),
            alone,
        ),
        [] | [_, _, _, ..] => (
            Some(ManagedBalanceIssue::TransferAmbiguous {
                link_key: link_key.to_owned(),
                activities: members.len(),
            }),
            alone,
        ),
    }
}
