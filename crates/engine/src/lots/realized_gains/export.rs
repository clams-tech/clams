#![doc = "CSV rendering of realized gains rows."]

use chrono::{DateTime, SecondsFormat, Utc};
use clams_lots::Basis;
use clams_reports::realized_gains::{DisposalLeg, ProceedsValue, SignedGain};

use super::row::RealizedGainsRow;
use super::types::{DisposalRate, RealizedGainsError, RealizedGainsReceipt};

fn time(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

fn known(value: &Basis) -> String {
    match value {
        Basis::Known(amount) => amount.to_string(),
        Basis::Unknown { .. } => String::new(),
    }
}

fn proceeds_text(value: &ProceedsValue) -> String {
    value
        .known()
        .map_or_else(String::new, |amount| amount.to_string())
}

fn proceeds_reference(value: &ProceedsValue) -> String {
    match value {
        ProceedsValue::Known(_) => String::new(),
        ProceedsValue::Unknown { reference } => reference.as_str().to_owned(),
    }
}

fn unknown_reference(value: &Basis) -> String {
    match value {
        Basis::Known(_) => String::new(),
        Basis::Unknown { reference } => reference.as_str().to_owned(),
    }
}

fn gain(value: Option<SignedGain>) -> String {
    match value {
        Some(SignedGain::Gain(amount)) => amount.to_string(),
        Some(SignedGain::Loss(amount)) => format!("-{amount}"),
        None => String::new(),
    }
}

const fn leg(value: DisposalLeg) -> &'static str {
    match value {
        DisposalLeg::Principal => "principal",
        DisposalLeg::Fee => "fee",
    }
}

fn rate_columns(rate: &DisposalRate) -> [String; 5] {
    match rate {
        DisposalRate::Applied { hour, rate } | DisposalRate::Stale { hour, rate, .. } => [
            hour.unix_seconds().to_string(),
            rate.at().unix_seconds().to_string(),
            rate.price().to_string(),
            rate.source().as_str().to_owned(),
            rate.granularity().as_str().to_owned(),
        ],
        DisposalRate::Journal => Default::default(),
        DisposalRate::Missing { hour } => [
            hour.unix_seconds().to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ],
    }
}

pub(super) fn header(fiat: &str) -> Vec<String> {
    [
        "Disposal Event ID",
        "Disposal Time (UTC)",
        "Disposal Evidence",
        "Leg",
        "Acquisition Event ID",
        "Acquisition Time (UTC)",
        "Acquisition Evidence",
        "Quantity (sats)",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain([
        format!("Cost Basis ({fiat})"),
        format!("Proceeds ({fiat})"),
        format!("Realized Gain/Loss ({fiat})"),
    ])
    .chain(
        [
            "Row Status",
            "Disposal Hour (unix seconds)",
            "Rate Hour (unix seconds)",
            "Rate Price (fiat per BTC)",
            "Rate Source",
            "Rate Granularity",
            "Unknown Basis Evidence",
            "Unknown Proceeds Evidence",
            "Cost Method",
            "Settlement",
            "Matched By",
            "Basis Adjustment",
            "Disallowed Loss",
            "Designated At (UTC)",
            "Network",
            "Disposal Lot ID",
            "Acquisition Lot ID",
            "Disposal Journal ID",
            "Acquisition Journal ID",
            "Disposal Note",
            "Acquisition Note",
            "Disposal Connections",
            "Acquisition Connections",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .collect()
}

fn connections_json(
    connections: &[clams_storage_sqlite::api::journal::JournalConnectionMetadata],
) -> String {
    serde_json::Value::Array(
        connections
            .iter()
            .map(|connection| {
                serde_json::json!({
                    "id": connection.id.to_string(), "label": connection.label,
                    "deleted": connection.deleted, "network": connection.network,
                })
            })
            .collect(),
    )
    .to_string()
}

#[doc = r" Acquisition event, time, evidence, lot, journal, note and connections; all empty for a"]
#[doc = r" pooled row and the source columns empty when earlier funding is unknown."]
fn acquisition_columns(row: &RealizedGainsRow) -> [String; 7] {
    let Some(acquisition) = &row.acquisition else {
        return [
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            "null".to_owned(),
        ];
    };
    let source = acquisition.source.as_ref();
    [
        source.map_or_else(String::new, |source| source.event_id().to_string()),
        time(acquisition.at),
        acquisition.evidence.clone(),
        acquisition.lot_id.clone(),
        source.map_or_else(String::new, |source| source.journal_id().to_string()),
        source
            .and_then(|source| source.note().map(str::to_owned))
            .unwrap_or_default(),
        source.map_or_else(
            || "null".to_owned(),
            |source| connections_json(source.connections()),
        ),
    ]
}

pub(super) fn record(row: &RealizedGainsRow, network: &str) -> Vec<String> {
    let [disposal_hour, rate_hour, price, source, granularity] = rate_columns(&row.rate);
    let [
        acquisition_event,
        acquisition_at,
        acquisition_evidence,
        acquisition_lot,
        acquisition_journal,
        acquisition_note,
        acquisition_connections,
    ] = acquisition_columns(row);
    vec![
        row.disposal_source.event_id().to_string(),
        time(row.disposal_at),
        row.disposal_evidence.clone(),
        leg(row.leg).to_owned(),
        acquisition_event,
        acquisition_at,
        acquisition_evidence,
        row.quantity.to_string(),
        known(&row.cost_basis),
        proceeds_text(&row.proceeds),
        gain(row.gain),
        row.status.as_str().to_owned(),
        disposal_hour,
        rate_hour,
        price,
        source,
        granularity,
        unknown_reference(&row.cost_basis),
        proceeds_reference(&row.proceeds),
        row.method.as_str().to_owned(),
        row.settlement.as_str().to_owned(),
        row.matched_by.as_text(),
        row.basis_adjustment
            .map_or_else(String::new, |amount| amount.to_string()),
        row.disallowed_loss
            .map_or_else(String::new, |amount| amount.to_string()),
        row.designated_at.map_or_else(String::new, time),
        network.to_owned(),
        row.disposal_lot_id.clone(),
        acquisition_lot,
        row.disposal_source.journal_id().to_string(),
        acquisition_journal,
        row.disposal_source
            .note()
            .map(str::to_owned)
            .unwrap_or_default(),
        acquisition_note,
        connections_json(row.disposal_source.connections()),
        acquisition_connections,
    ]
}

impl RealizedGainsReceipt {
    #[doc = r" Writes one CSV record per selected acquisition with its rate evidence and row status."]
    #[doc = r""]
    #[doc = r" The file states rows only. Whether the report is complete is `status`, which callers"]
    #[doc = r" must present beside the file, because incomplete rows are marked but still listed."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the CSV writer or underlying I/O failure."]
    pub fn write_csv<W: std::io::Write>(&self, writer: W) -> Result<(), RealizedGainsError> {
        write_receipts(writer, self.fiat.as_str(), std::slice::from_ref(self))
    }
}

pub(super) fn write_receipts(
    writer: impl std::io::Write,
    fiat: &str,
    receipts: &[RealizedGainsReceipt],
) -> Result<(), RealizedGainsError> {
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(writer);
    csv.write_record(header(fiat))?;
    for receipt in receipts {
        for row in receipt.rows() {
            csv.write_record(record(row, &receipt.network))?;
        }
    }
    csv.flush().map_err(csv::Error::from)?;
    Ok(())
}
