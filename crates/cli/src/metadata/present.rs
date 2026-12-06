#![doc = "Structured JSON and human presentation for saved event metadata records."]

use std::fmt::Write as _;

use clams_engine::EngineRead;
use clams_engine::api::event_metadata::{
    EventBtcFiatOverride, EventCustody, EventMetadata, EventMetadataEntry, EventTaxTreatment,
};
use clams_ledger::AccountId;
use serde_json::{Map, Value, json};

use crate::{storage::CliResult, table};

#[doc = "JSON object representation of one event metadata record."]
pub(crate) fn metadata_json(metadata: &EventMetadata) -> Map<String, Value> {
    Map::from_iter([
        ("event_id".to_owned(), json!(metadata.event_id.as_str())),
        ("revision".to_owned(), json!(metadata.revision.0)),
        ("tags".to_owned(), json!(metadata.tags)),
        ("note".to_owned(), json!(metadata.note)),
        ("excluded".to_owned(), json!(metadata.excluded)),
        (
            "btc_fiat_override".to_owned(),
            rate_override_json(metadata.btc_fiat_override.as_ref()),
        ),
        (
            "tax_treatment".to_owned(),
            tax_treatment_json(metadata.tax_treatment.as_ref()),
        ),
        (
            "custody".to_owned(),
            custody_json(metadata.custody.as_ref()),
        ),
        (
            "account_adjustments".to_owned(),
            json!(
                metadata
                    .account_adjustments
                    .iter()
                    .map(|adjustment| json!({
                        "journal_id": adjustment.journal_id.as_str(),
                        "line_id": adjustment.line_id.as_str(),
                        "account_id": adjustment.account_id.to_string(),
                        "changed_at": adjustment.changed_at.to_rfc3339(),
                    }))
                    .collect::<Vec<_>>()
            ),
        ),
    ])
}

#[doc = "Summary context loaded from an entry's attached journal for `metadata list`."]
#[derive(Default)]
pub(super) struct EntryContext {
    pub(super) timestamp: Option<String>,
    pub(super) time_display: String,
    pub(super) connections: Vec<String>,
    pub(super) amount_display: String,
    pub(super) net_amounts: Vec<Value>,
}

#[doc = "JSON representation of one listed metadata entry with attachment status, journal IDs and context."]
pub(super) fn entry_json(entry: &EventMetadataEntry, context: &EntryContext) -> Value {
    let mut map = metadata_json(&entry.metadata);
    map.insert("status".to_owned(), json!(entry.status.as_str()));
    map.insert("timestamp".to_owned(), json!(context.timestamp));
    map.insert("connections".to_owned(), json!(context.connections));
    map.insert("net_amounts".to_owned(), json!(context.net_amounts));
    map.insert(
        "journal_ids".to_owned(),
        json!(
            entry
                .journal_ids
                .iter()
                .map(clams_ledger::JournalId::as_str)
                .collect::<Vec<_>>()
        ),
    );
    Value::Object(map)
}

#[doc = "Compact list of populated metadata field names for table output."]
pub(super) fn fields_label(metadata: &EventMetadata) -> String {
    let mut names = Vec::new();
    if metadata.note.is_some() {
        names.push("note".to_owned());
    }
    if !metadata.tags.is_empty() {
        names.push(format!("tag({})", metadata.tags.len()));
    }
    if metadata.excluded {
        names.push("excluded".to_owned());
    }
    if metadata.btc_fiat_override.is_some() {
        names.push("rate".to_owned());
    }
    if metadata.tax_treatment.is_some() {
        names.push("treatment".to_owned());
    }
    if metadata.custody.is_some() {
        names.push("custody".to_owned());
    }
    if !metadata.account_adjustments.is_empty() {
        names.push(format!("account({})", metadata.account_adjustments.len()));
    }
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(", ")
    }
}

#[doc = "Single-line human summary covering every populated metadata field."]
pub(super) fn summary_text(metadata: &EventMetadata) -> String {
    let mut parts = Vec::new();
    if metadata.excluded {
        parts.push("excluded".to_owned());
    }
    if !metadata.tags.is_empty() {
        parts.push(format!("[{}]", metadata.tags.join(", ")));
    }
    if let Some(rate) = &metadata.btc_fiat_override {
        parts.push(format!("{} {}", rate.pair, rate.rate));
    }
    if let Some(treatment) = &metadata.tax_treatment {
        parts.push(tax_treatment_short(treatment));
    }
    if let Some(custody) = &metadata.custody {
        parts.push(format!(
            "third-party custody (fee: {})",
            custody.fee_payer.as_str()
        ));
    }
    if !metadata.account_adjustments.is_empty() {
        parts.push(format!(
            "{} account remap(s)",
            metadata.account_adjustments.len()
        ));
    }
    if let Some(note) = &metadata.note {
        parts.push(format!("\"{note}\""));
    }
    if parts.is_empty() {
        "none".to_owned()
    } else {
        parts.join(" · ")
    }
}

#[doc = "Human-readable detail view for one event's full metadata, journals and account remaps."]
pub(super) fn detail_text(read: &EngineRead<'_>, entry: &EventMetadataEntry) -> CliResult<String> {
    let metadata = &entry.metadata;
    let journals = if entry.journal_ids.is_empty() {
        "none".to_owned()
    } else {
        entry
            .journal_ids
            .iter()
            .map(clams_ledger::JournalId::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut text = table::fields(&[
        vec!["Event".to_owned(), metadata.event_id.to_string()],
        vec!["Status".to_owned(), entry.status.as_str().to_owned()],
        vec!["Journals".to_owned(), journals],
        vec!["Revision".to_owned(), metadata.revision.0.to_string()],
        vec![
            "Excluded".to_owned(),
            if metadata.excluded { "yes" } else { "no" }.to_owned(),
        ],
        vec![
            "Note".to_owned(),
            metadata.note.clone().unwrap_or_else(|| "none".to_owned()),
        ],
        vec![
            "Tags".to_owned(),
            if metadata.tags.is_empty() {
                "none".to_owned()
            } else {
                metadata.tags.join(", ")
            },
        ],
        vec![
            "Rate override".to_owned(),
            metadata.btc_fiat_override.as_ref().map_or_else(
                || "none".to_owned(),
                |value| format!("{} {}", value.pair, value.rate),
            ),
        ],
        vec![
            "Tax treatment".to_owned(),
            tax_treatment_text(metadata.tax_treatment.as_ref()),
        ],
        vec![
            "Custody".to_owned(),
            custody_text(read, metadata.custody.as_ref())?,
        ],
    ]);
    if !metadata.account_adjustments.is_empty() {
        let mut rows = Vec::with_capacity(metadata.account_adjustments.len());
        for adjustment in &metadata.account_adjustments {
            rows.push(vec![
                adjustment.journal_id.to_string(),
                adjustment.line_id.to_string(),
                account_label(read, adjustment.account_id)?,
                crate::display::utc(adjustment.changed_at),
            ]);
        }
        write!(
            text,
            "\n\nAccount remaps\n{}",
            table::render(&["Journal", "Line", "Account", "Changed"], &rows)
        )?;
    }
    Ok(text)
}

#[doc = "Human-readable description of an optional tax treatment override."]
pub(crate) fn tax_treatment_text(value: Option<&EventTaxTreatment>) -> String {
    match value {
        None => "none".to_owned(),
        Some(EventTaxTreatment::NonRealization) => "non-realization".to_owned(),
        Some(EventTaxTreatment::WriteOff) => "write-off".to_owned(),
        Some(EventTaxTreatment::CarryoverBasis {
            basis,
            pair,
            acquired_at,
            loss_basis,
        }) => match loss_basis {
            Some(loss) => format!(
                "carryover-basis ({pair} basis {basis}, loss-basis {loss}, acquired {})",
                crate::display::utc(*acquired_at)
            ),
            None => format!(
                "carryover-basis ({pair} basis {basis}, acquired {})",
                crate::display::utc(*acquired_at)
            ),
        },
        Some(_) => "unknown".to_owned(),
    }
}

fn tax_treatment_short(value: &EventTaxTreatment) -> String {
    match value {
        EventTaxTreatment::NonRealization => "non-realization".to_owned(),
        EventTaxTreatment::WriteOff => "write-off".to_owned(),
        EventTaxTreatment::CarryoverBasis { basis, pair, .. } => {
            format!("carryover-basis {pair} {basis}")
        }
        _ => "unknown".to_owned(),
    }
}

fn account_label(read: &EngineRead<'_>, id: AccountId) -> CliResult<String> {
    Ok(read
        .account(id)?
        .map_or_else(|| id.to_string(), |record| record.definition.label))
}

fn tax_treatment_json(value: Option<&EventTaxTreatment>) -> Value {
    match value {
        None => Value::Null,
        Some(EventTaxTreatment::NonRealization) => json!({"kind": "non_realization"}),
        Some(EventTaxTreatment::WriteOff) => json!({"kind": "write_off"}),
        Some(EventTaxTreatment::CarryoverBasis {
            basis,
            pair,
            acquired_at,
            loss_basis,
        }) => json!({
            "kind": "carryover_basis",
            "basis": basis.to_string(),
            "pair": pair,
            "acquired_at": acquired_at.to_rfc3339(),
            "loss_basis": loss_basis.map(|amount| amount.to_string()),
        }),
        Some(_) => json!({"kind": "unknown"}),
    }
}

fn rate_override_json(value: Option<&EventBtcFiatOverride>) -> Value {
    value.map_or(
        Value::Null,
        |value| json!({"pair": value.pair, "rate": value.rate.to_string()}),
    )
}

fn custody_json(value: Option<&EventCustody>) -> Value {
    value.map_or(Value::Null, |custody| {
        json!({
            "asset_account": custody.asset_account.to_string(),
            "liability_account": custody.liability_account.to_string(),
            "fee_payer": custody.fee_payer.as_str(),
        })
    })
}

#[doc = "Human-readable description of an optional event-level third-party custody classification."]
pub(crate) fn custody_text(
    read: &EngineRead<'_>,
    value: Option<&EventCustody>,
) -> CliResult<String> {
    let Some(custody) = value else {
        return Ok("none".to_owned());
    };
    Ok(format!(
        "third-party ({} / {}, fee: {})",
        account_label(read, custody.asset_account)?,
        account_label(read, custody.liability_account)?,
        custody.fee_payer.as_str()
    ))
}
