#![doc = "Presents retained transfer decisions, resolved eligibility and mutation receipts."]

use std::fmt::Write as _;

use clams_engine::api::{
    Page,
    transfer_links::{ResolvedTransferLink, TransferLink, TransferLinkCursor},
};
use clams_journal::decisions::TransferLinkStatus;
use serde_json::{Value, json};

use crate::{
    storage::{CliResult, Output, output, record_output},
    table,
    write_status::WriteStatus,
};

pub(super) fn list(page: &Page<ResolvedTransferLink, TransferLinkCursor>) -> CliResult<Output> {
    let links = &page.items;
    let rows = links
        .iter()
        .map(|decision| {
            let link = &decision.link;
            vec![
                eligibility_text(decision.status),
                link.from.journal_id.to_string(),
                link.from.line_id.to_string(),
                link.to.journal_id.to_string(),
                link.to.line_id.to_string(),
                link.id.to_string(),
            ]
        })
        .collect::<Vec<_>>();
    let mut message = table::listing(
        &[
            "Eligibility",
            "From journal",
            "From line",
            "To journal",
            "To line",
            "Link",
        ],
        &rows,
        "No transfer links are saved.",
    );
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    if let Some(cursor) = next.as_deref() {
        crate::presentation::push_continuation(&mut message, cursor);
    }
    output(
        message,
        json!({"schema":"clams.journals-transfer-list.v1", "items":links.iter().map(|decision| decision_json(&decision.link, Some(decision.status))).collect::<Vec<_>>(), "next": next}),
    )
}

#[doc = r" Reports a transfer `link` or `delete` result under the `clams.journals-transfer-ACTION.v1` schema."]
pub(super) fn mutation(
    action: &str,
    status: WriteStatus,
    link: Option<&TransferLink>,
    eligibility: Option<TransferLinkStatus>,
) -> CliResult<Output> {
    let mut message = format!("Transfer {action}: {}.", status.as_str());
    if let WriteStatus::DryRun { would_change } = status {
        write!(
            message,
            " Would change: {would_change}. Nothing was written."
        )?;
    }
    if let Some(link) = link {
        write!(
            message,
            "\nLink: {}\nFrom journal: {}\nFrom line: {}\nTo journal: {}\nTo line: {}\nAsserted: {}",
            link.id,
            link.from.journal_id,
            link.from.line_id,
            link.to.journal_id,
            link.to.line_id,
            link.asserted_at.to_rfc3339()
        )?;
        let text =
            eligibility.map_or_else(|| "Not evaluated for deletion".to_owned(), eligibility_text);
        write!(message, "\nEligibility: {text}")?;
    } else {
        message.push_str(" No retained assertion.");
    }
    let decision = link.map(|link| decision_json(link, eligibility));
    let journals_need_reprocessing = matches!(status, WriteStatus::Applied);
    let next_command = journals_need_reprocessing.then_some("clams journals process");
    record_output(
        message,
        status.with(json!({
            "schema": format!("clams.journals-transfer-{action}.v1"),
            "decision": decision,
            "journals_need_reprocessing": journals_need_reprocessing,
            "next_command": next_command,
        })),
    )
}

fn decision_json(link: &TransferLink, status: Option<TransferLinkStatus>) -> Value {
    json!({"id":link.id.to_string(),
        "from":{"journal_id":link.from.journal_id.as_str(),"line_id":link.from.line_id.as_str()},
        "to":{"journal_id":link.to.journal_id.as_str(),"line_id":link.to.line_id.as_str()},
        "asserted_at":link.asserted_at.to_rfc3339(),
        "eligibility":status.map_or(Value::Null, eligibility_json)})
}

fn eligibility_json(status: TransferLinkStatus) -> Value {
    match status {
        TransferLinkStatus::Active(terms) => {
            json!({
                "status": "active",
                "asset_id": terms.asset.to_string(),
                "arrival_asset_id": terms.arrival_asset.to_string(),
                "principal": terms.principal.to_string(),
                "fee": terms.fee.to_string(),
                "precision": terms.principal.precision(),
                "clearing_account_id": terms.clearing_account.to_string(),
            })
        }
        TransferLinkStatus::Inactive(reason) => {
            json!({"status":"inactive","reason":reason,"message":reason.to_string()})
        }
    }
}

fn eligibility_text(status: TransferLinkStatus) -> String {
    match status {
        TransferLinkStatus::Active(_) => "Active".to_owned(),
        TransferLinkStatus::Inactive(reason) => format!("Inactive: {reason}"),
    }
}
