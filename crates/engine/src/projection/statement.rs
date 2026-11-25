#![doc = r" Plans each current statement event into its journal or review issue straight from the statement tables."]

mod compose;
mod model;
mod policy;

use super::{CancellationToken, DirectJournals, ProjectionError, process::JournalSourceCoverage};
use bitcoin::hex::DisplayHex as _;
use clams_journal::artifact::UnitIssue;
use clams_journal::decisions::txid_link_key;
use clams_journal::statement::{StatementDisposition, StatementEventRecord};
use clams_journal::transfer::TransferEndpoint;
use clams_storage_sqlite::api::PageLimit;
use clams_storage_sqlite::{ISSUE_CODE_STATEMENT_REVIEW, UNIT_KIND_STATEMENT_EVENT};
use compose::Composition;
use model::Policy;
use std::collections::BTreeMap;

#[doc = " An imported statement is its source's full answer, so any current statement event makes the"]
#[doc = " source complete for what it covers; review events still count as issues that keep the root"]
#[doc = " partial. No events means no eligible statement input."]
pub(super) const fn history_coverage(event_count: u64) -> JournalSourceCoverage {
    if event_count == 0 {
        JournalSourceCoverage::None
    } else {
        JournalSourceCoverage::Complete
    }
}

struct Archives<'a, 'r> {
    read: &'a crate::EngineRead<'r>,
    loaded: BTreeMap<String, Composition>,
}

impl Archives<'_, '_> {
    fn get(&mut self, id: &str) -> Result<&Composition, ProjectionError> {
        if !self.loaded.contains_key(id) {
            let record = self
                .read
                .view()
                .statement_archive(id)
                .map_err(ProjectionError::SourceStorage)?
                .ok_or(ProjectionError::InvalidRequest(
                    "statement event names a missing archive; re-import the statement",
                ))?;
            let policy = policy::load(&record.archive.source, &record.archive.policy_binding)?;
            let (chart, user) =
                crate::connection_policy::accounts::chart_and_rules(self.read, policy.wallet())?;
            let composition = Composition::new(policy, &chart, user)?;
            self.loaded.insert(id.to_owned(), composition);
        }
        self.loaded.get(id).ok_or(ProjectionError::InvalidRequest(
            "statement archive cache lost an entry",
        ))
    }
}

#[doc = r" Plans the current statement events: all of them, or only those named by `only`. Journals go to"]
#[doc = r" `direct`, review events to `issues`."]
pub(super) fn plan(
    read: &crate::EngineRead<'_>,
    direct: &mut DirectJournals<'_>,
    issues: &mut Vec<UnitIssue>,
    only: Option<&[String]>,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    let mut archives = Archives {
        read,
        loaded: BTreeMap::new(),
    };
    if let Some(ids) = only {
        for id in ids {
            if cancellation.is_cancelled() {
                return Err(ProjectionError::Cancelled { artifact: None });
            }
            if let Some(event) = read
                .view()
                .statement_event(id)
                .map_err(ProjectionError::SourceStorage)?
            {
                plan_event(&mut archives, &event, direct, issues)?;
            }
        }
        return Ok(());
    }
    let mut cursor = None;
    loop {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        let page = read
            .view()
            .statement_events(cursor.as_ref(), PageLimit::default())
            .map_err(ProjectionError::SourceStorage)?;
        for event in page.items {
            plan_event(&mut archives, &event, direct, issues)?;
        }
        cursor = page.next;
        if cursor.is_none() {
            return Ok(());
        }
    }
}

fn plan_event(
    archives: &mut Archives<'_, '_>,
    event: &StatementEventRecord,
    direct: &mut DirectJournals<'_>,
    issues: &mut Vec<UnitIssue>,
) -> Result<(), ProjectionError> {
    if let Some(reason) = review_reason(event)? {
        issues.push(UnitIssue {
            event_id: archives
                .read
                .annotation_event_id(&event.event.id)
                .map_err(ProjectionError::SourceStorage)?
                .map(|id| id.to_string()),
            issue_key: format!(
                "{ISSUE_CODE_STATEMENT_REVIEW}:{UNIT_KIND_STATEMENT_EVENT}:{}",
                event.event.id.as_bytes().to_lower_hex_string()
            ),
            code: ISSUE_CODE_STATEMENT_REVIEW,
            unit_kind: UNIT_KIND_STATEMENT_EVENT,
            unit_key: event.event.id.clone().into_bytes(),
            connection_id: None,
            detail: serde_json::to_vec(&reason)?,
        });
    } else if !matches!(
        event.event.disposition,
        StatementDisposition::Onchain(_) | StatementDisposition::LiquidChain(_)
    ) && let Some(journal) = archives.get(&event.event.archive_id)?.plan(&event.event)?
    {
        let link_key = statement_txid_link_key(&event.event.disposition);
        direct.push_linked(journal, None, link_key)?;
    }
    Ok(())
}

fn statement_txid_link_key(disposition: &StatementDisposition) -> Option<Vec<u8>> {
    if let StatementDisposition::Endpoint(TransferEndpoint::Managed(endpoint)) = disposition {
        return endpoint
            .txid()
            .map(|txid| txid_link_key(&endpoint.facts().network, txid));
    }
    None
}

fn review_reason(event: &StatementEventRecord) -> Result<Option<String>, ProjectionError> {
    match &event.event.disposition {
        StatementDisposition::Review { reason } => Ok(Some(reason.clone())),
        StatementDisposition::Unavailable { .. } => Err(ProjectionError::InvalidRequest(
            "a statement event is unavailable; re-import the statement file to restore it",
        )),
        StatementDisposition::Endpoint(_)
        | StatementDisposition::Trade(_)
        | StatementDisposition::Movement(_)
        | StatementDisposition::Onchain(_)
        | StatementDisposition::LiquidChain(_) => Ok(None),
    }
}

#[doc = r" Returns the source network retained by a supported statement policy."]
pub(crate) fn policy_network(
    source: &str,
    binding: &str,
) -> Result<Option<String>, ProjectionError> {
    if source == crate::onchain_csv::SOURCE {
        let binding: crate::onchain_csv::Policy = serde_json::from_str(binding)?;
        return Ok(Some(binding.context.network.to_string()));
    }
    Ok(policy::optional(source, binding)?.map(|policy| policy.network()))
}
