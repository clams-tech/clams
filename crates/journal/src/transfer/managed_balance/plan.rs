#![doc = "Journal plans of managed-balance activities: one activity's legs, or both sides of a proven transfer."]

use clams_ledger::{Instrument, JournalId, LineId};

use super::legs::{activity_and_role, summary};
use super::{ManagedBalanceActivity, ManagedBalanceError, ManagedBalanceJournal, ManagedLegTarget};
use crate::movement::source_journal_id;
use crate::{ActivityKind, JournalPlan, ManagedActivityKind, PostingIntent};

const OWN_LINE: &str = "leg:";
const COUNTERPART_LINE: &str = "pair:leg:";

#[doc = r" An activity with the instrument each of its legs posts on."]
#[derive(Clone, Copy)]
pub(super) struct Placed<'a> {
    pub(super) activity: &'a ManagedBalanceActivity,
    pub(super) instruments: &'a [Instrument],
}

#[doc = r" The stable journal identity an activity owns."]
pub(super) fn journal_id(
    activity: &ManagedBalanceActivity,
) -> Result<JournalId, ManagedBalanceError> {
    Ok(source_journal_id(
        "managed-balance",
        activity.connection(),
        &JournalId::new(activity.source_event_id())?,
    )?)
}

#[doc = r" Plans `owner`'s journal at its time; with a `counterpart`, both sides of the proven"]
#[doc = r" transfer post in it without their clearing legs, the counterpart's lines prefixed apart."]
pub(super) fn plan(
    owner: Placed<'_>,
    counterpart: Option<Placed<'_>>,
) -> Result<ManagedBalanceJournal, ManagedBalanceError> {
    let paired = counterpart.is_some();
    let lines = std::iter::once((OWN_LINE, owner))
        .chain(counterpart.map(|side| (COUNTERPART_LINE, side)))
        .flat_map(|(prefix, side)| {
            side.activity
                .legs()
                .iter()
                .zip(side.instruments)
                .map(move |(leg, instrument)| (prefix, leg, *instrument))
        })
        .filter(|(_, leg, _)| {
            !(paired && matches!(leg.target, ManagedLegTarget::TransferClearing { .. }))
        })
        .collect::<Vec<_>>();
    let summary = if paired {
        ActivityKind::Managed(ManagedActivityKind::Transfer)
    } else {
        summary(lines.iter().map(|(_, leg, _)| *leg))
    };
    let mut postings = Vec::with_capacity(lines.len());
    let mut categories = Vec::new();
    for (prefix, leg, instrument) in lines {
        let line = LineId::new(&format!("{prefix}{}", leg.id))?;
        let (activity, role) = activity_and_role(leg, summary);
        if let Some(category) = leg.target.category() {
            categories.push((line.clone(), category.to_owned()));
        }
        postings.push(PostingIntent::new(
            line,
            instrument,
            owner.activity.asset(),
            leg.side(),
            leg.amount,
            role,
            activity,
        ));
    }
    categories.sort();
    Ok(ManagedBalanceJournal {
        plan: JournalPlan::new(
            journal_id(owner.activity)?,
            owner.activity.occurred_at(),
            summary,
            postings,
        ),
        categories,
    })
}
