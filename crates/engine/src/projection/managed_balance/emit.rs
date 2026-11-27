#![doc = r" Turns one planned managed-balance outcome into its journal and its review issue."]

use crate::projection::issue_detail::ManagedBalanceReview;
use crate::projection::{ProjectionError, PushJournal};
use bitcoin::hex::DisplayHex as _;
use clams_journal::artifact::UnitIssue;
use clams_journal::plugin::PluginId;
use clams_journal::rules::AccountRules;
use clams_journal::transfer::managed_balance::{
    ManagedAccountKind, ManagedBalanceActivity, ManagedBalanceIssue, ManagedBalanceJournal,
    ManagedBalanceOutcome, ManagedBalancePosting,
};
use clams_journal::{JournalOrigin, apply_account_rules};
use clams_storage_sqlite::{
    ISSUE_CODE_MANAGED_BALANCE_REVIEW, UNIT_KIND_MANAGED_BALANCE, managed_balance_unit,
};

#[doc = r" The canonical kind of a managed-balance journal's origin."]
const ORIGIN_KIND: &str = "managed-balance";

fn kind_text(kind: ManagedAccountKind) -> &'static str {
    match kind {
        ManagedAccountKind::Deposit => "deposit",
        ManagedAccountKind::Credit => "credit",
    }
}

fn reason(issue: &ManagedBalanceIssue) -> String {
    match issue {
        ManagedBalanceIssue::UnclassifiedLeg { leg, source_kind } => match source_kind {
            Some(kind) => format!(
                "leg {leg} ({kind}) is unclassified and posted to the unknown-counterparty account; set the connection policy or override the line"
            ),
            None => format!(
                "leg {leg} is unclassified and posted to the unknown-counterparty account; set the connection policy or override the line"
            ),
        },
        ManagedBalanceIssue::UnknownAccount { provider_key, kind } => format!(
            "leg names {} account {provider_key}, which the connection has not reported; sync the connection again",
            kind_text(*kind)
        ),
        ManagedBalanceIssue::AccountKindConflict { provider_key } => format!(
            "account {provider_key} is reported as both a deposit and a credit account; the activity is not journaled until the provider reports one kind"
        ),
        ManagedBalanceIssue::TransferUnmatched { link_key } => format!(
            "transfer {link_key} has no matching side in another account; it stays in transfer clearing until the other side syncs"
        ),
        ManagedBalanceIssue::TransferAmbiguous {
            link_key,
            activities,
        } => format!(
            "transfer {link_key} is carried by {activities} activities with the same amount; each stays in transfer clearing"
        ),
        ManagedBalanceIssue::TransferDirectionConflict { link_key } => format!(
            "both sides of transfer {link_key} move the same way; each stays in transfer clearing"
        ),
    }
}

fn journal(
    rules: &AccountRules,
    plugin_id: &PluginId,
    activity: &ManagedBalanceActivity,
    planned: &ManagedBalanceJournal,
    sorter: &mut PushJournal<'_>,
) -> Result<Option<String>, ProjectionError> {
    let journalized = match apply_account_rules(planned.plan(), rules) {
        Ok(journalized) => journalized,
        Err(error) => {
            return Ok(Some(format!(
                "the account rules cannot post this activity: {error}; fix the connection policy or chart"
            )));
        }
    };
    let entity = format!(
        "{ORIGIN_KIND}:{plugin_id}:{}",
        activity.source_event_id().as_bytes().to_lower_hex_string()
    );
    let origin = JournalOrigin::new(entity, ORIGIN_KIND).map_err(
        ProjectionError::invalid_because("invalid managed-balance journal origin"),
    )?;
    sorter(
        journalized.into_envelope(origin),
        Some((UNIT_KIND_MANAGED_BALANCE, managed_balance_unit(activity))),
    )?;
    Ok(None)
}

#[doc = r" Places `activity`'s journal when it owns one, and its review issue when it raised any unknown."]
pub(super) fn outcome(
    rules: &AccountRules,
    plugin_id: &PluginId,
    activity: &ManagedBalanceActivity,
    outcome: &ManagedBalanceOutcome,
    sorter: &mut PushJournal<'_>,
    issues: &mut Vec<UnitIssue>,
) -> Result<(), ProjectionError> {
    let mut reasons = outcome.issues.iter().map(reason).collect::<Vec<_>>();
    if let ManagedBalancePosting::Journal(planned) = &outcome.posting {
        reasons.extend(journal(rules, plugin_id, activity, planned, sorter)?);
    }
    if reasons.is_empty() {
        return Ok(());
    }
    let provider_id = activity.source_event_id().to_owned();
    issues.push(UnitIssue {
        issue_key: format!(
            "{ISSUE_CODE_MANAGED_BALANCE_REVIEW}:{UNIT_KIND_MANAGED_BALANCE}:{}:{}",
            activity.connection(),
            provider_id.as_bytes().to_lower_hex_string()
        ),
        event_id: None,
        code: ISSUE_CODE_MANAGED_BALANCE_REVIEW,
        unit_kind: UNIT_KIND_MANAGED_BALANCE,
        unit_key: managed_balance_unit(activity),
        connection_id: Some(activity.connection()),
        detail: crate::projection::issue_detail::encode(&ManagedBalanceReview {
            provider_id,
            reasons,
        })?,
    });
    Ok(())
}
