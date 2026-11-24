#![doc = "CSV rendering of realized gains rows."]

use std::collections::HashMap;
use std::fmt::Write as _;

use chrono::{DateTime, SecondsFormat, Utc};
use clams_ledger::ConnectionId;
use clams_lots::Basis;
use clams_reports::realized_gains::{DisposalLeg, ProceedsValue, SignedGain};
use clams_storage_sqlite::api::journal::JournalConnectionMetadata;

use super::row::RealizedGainsRow;
use super::types::{DisposalRate, RealizedGainsError, RealizedGainsReceipt};

type ConnectionsCache = HashMap<Vec<ConnectionId>, String>;

const fn leg(value: DisposalLeg) -> &'static str {
    match value {
        DisposalLeg::Principal => "principal",
        DisposalLeg::Fee => "fee",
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
            "Gross Proceeds",
            "Selling Expense",
            "Holding Period Start (UTC)",
            "Treatment",
            "Grandfathered",
            "Activity Kind",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .collect()
}

fn connections_json_cached(
    cache: &mut ConnectionsCache,
    connections: &[JournalConnectionMetadata],
) -> String {
    let key: Vec<ConnectionId> = connections.iter().map(|connection| connection.id).collect();
    if let Some(cached) = cache.get(&key) {
        return cached.clone();
    }
    let rendered = serde_json::Value::Array(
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
    .to_string();
    cache.insert(key, rendered.clone());
    rendered
}

fn write_fmt<W: std::io::Write>(
    csv: &mut csv::Writer<W>,
    buf: &mut String,
    value: impl std::fmt::Display,
) -> Result<(), csv::Error> {
    buf.clear();
    write!(buf, "{value}").map_err(|error| csv::Error::from(std::io::Error::other(error)))?;
    csv.write_field(buf.as_str())
}

fn write_time<W: std::io::Write>(
    csv: &mut csv::Writer<W>,
    buf: &mut String,
    value: DateTime<Utc>,
) -> Result<(), csv::Error> {
    buf.clear();
    write!(
        buf,
        "{}",
        value.to_rfc3339_opts(SecondsFormat::AutoSi, true)
    )
    .map_err(|error| csv::Error::from(std::io::Error::other(error)))?;
    csv.write_field(buf.as_str())
}

pub(super) fn write_row<W: std::io::Write>(
    csv: &mut csv::Writer<W>,
    buf: &mut String,
    cache: &mut ConnectionsCache,
    row: &RealizedGainsRow,
    network: &str,
) -> Result<(), csv::Error> {
    csv.write_field(row.disposal_source.event_id().as_str())?;
    write_time(csv, buf, row.disposal_at)?;
    csv.write_field(&row.disposal_evidence)?;
    csv.write_field(leg(row.leg))?;
    write_acquisition_prefix(csv, buf, row)?;
    write_fmt(csv, buf, row.quantity)?;
    write_values(csv, buf, row)?;
    csv.write_field(row.status.as_str())?;
    write_rate_fields(csv, buf, &row.rate)?;
    write_row_suffix(csv, buf, cache, row, network)?;
    csv.write_record(std::iter::empty::<&[u8]>())
}

fn write_values<W: std::io::Write>(
    csv: &mut csv::Writer<W>,
    buf: &mut String,
    row: &RealizedGainsRow,
) -> Result<(), csv::Error> {
    match &row.cost_basis {
        Basis::Known(amount) => write_fmt(csv, buf, amount)?,
        Basis::Unknown { .. } => csv.write_field("")?,
    }
    match row.proceeds.known() {
        Some(amount) => write_fmt(csv, buf, amount)?,
        None => csv.write_field("")?,
    }
    match row.gain {
        Some(SignedGain::Gain(amount)) => write_fmt(csv, buf, amount),
        Some(SignedGain::Loss(amount)) => {
            buf.clear();
            write!(buf, "-{amount}")
                .map_err(|error| csv::Error::from(std::io::Error::other(error)))?;
            csv.write_field(buf.as_str())
        }
        None => csv.write_field(""),
    }
}

fn write_acquisition_prefix<W: std::io::Write>(
    csv: &mut csv::Writer<W>,
    buf: &mut String,
    row: &RealizedGainsRow,
) -> Result<(), csv::Error> {
    let Some(acquisition) = &row.acquisition else {
        csv.write_field("")?;
        csv.write_field("")?;
        return csv.write_field("");
    };
    csv.write_field(
        acquisition
            .source
            .as_ref()
            .map_or("", |source| source.event_id().as_str()),
    )?;
    write_time(csv, buf, acquisition.at)?;
    csv.write_field(&acquisition.evidence)
}

fn write_rate_fields<W: std::io::Write>(
    csv: &mut csv::Writer<W>,
    buf: &mut String,
    rate: &DisposalRate,
) -> Result<(), csv::Error> {
    match rate {
        DisposalRate::Applied { hour, rate } | DisposalRate::Stale { hour, rate, .. } => {
            write_fmt(csv, buf, hour.unix_seconds())?;
            write_fmt(csv, buf, rate.at().unix_seconds())?;
            write_fmt(csv, buf, rate.price())?;
            csv.write_field(rate.source().as_str())?;
            csv.write_field(rate.granularity().as_str())
        }
        DisposalRate::Journal => {
            for _ in 0..5 {
                csv.write_field("")?;
            }
            Ok(())
        }
        DisposalRate::Missing { hour } => {
            write_fmt(csv, buf, hour.unix_seconds())?;
            for _ in 0..4 {
                csv.write_field("")?;
            }
            Ok(())
        }
    }
}

fn write_row_suffix<W: std::io::Write>(
    csv: &mut csv::Writer<W>,
    buf: &mut String,
    cache: &mut ConnectionsCache,
    row: &RealizedGainsRow,
    network: &str,
) -> Result<(), csv::Error> {
    csv.write_field(match &row.cost_basis {
        Basis::Known(_) => "",
        Basis::Unknown { reference } => reference.as_str(),
    })?;
    csv.write_field(match &row.proceeds {
        ProceedsValue::Known(_) => "",
        ProceedsValue::Unknown { reference } => reference.as_str(),
    })?;
    csv.write_field(row.method.as_str())?;
    csv.write_field(row.settlement.as_str())?;
    csv.write_field(row.matched_by.as_text())?;
    match row.basis_adjustment {
        Some(amount) => write_fmt(csv, buf, amount)?,
        None => csv.write_field("")?,
    }
    match row.disallowed_loss {
        Some(amount) => write_fmt(csv, buf, amount)?,
        None => csv.write_field("")?,
    }
    match row.designated_at {
        Some(at) => write_time(csv, buf, at)?,
        None => csv.write_field("")?,
    }
    csv.write_field(network)?;
    csv.write_field(&row.disposal_lot_id)?;
    let acq = row.acquisition.as_ref();
    let acq_src = acq.and_then(|value| value.source.as_ref());
    csv.write_field(acq.map_or("", |value| value.lot_id.as_str()))?;
    csv.write_field(row.disposal_source.journal_id().as_str())?;
    csv.write_field(acq_src.map_or("", |source| source.journal_id().as_str()))?;
    csv.write_field(row.disposal_source.note().unwrap_or(""))?;
    csv.write_field(acq_src.and_then(|source| source.note()).unwrap_or(""))?;
    let disp_conns = connections_json_cached(cache, row.disposal_source.connections());
    csv.write_field(&disp_conns)?;
    if let Some(source) = acq_src {
        let acq_conns = connections_json_cached(cache, source.connections());
        csv.write_field(&acq_conns)?;
    } else {
        csv.write_field("null")?;
    }
    match row.gross_proceeds.known() {
        Some(amount) => write_fmt(csv, buf, amount)?,
        None => csv.write_field("")?,
    }
    match row.selling_expense {
        Some(amount) => write_fmt(csv, buf, amount)?,
        None => csv.write_field("")?,
    }
    match acq.and_then(|value| value.holding_period_start) {
        Some(at) => write_time(csv, buf, at)?,
        None => csv.write_field("")?,
    }
    csv.write_field(treatment_str(row.treatment))?;
    csv.write_field(if row.grandfathered { "true" } else { "false" })?;
    csv.write_field(row.disposal_source.activity_kind())
}

const fn treatment_str(treatment: clams_lots::DisposalTreatment) -> &'static str {
    match treatment {
        clams_lots::DisposalTreatment::Taxable => "taxable",
        clams_lots::DisposalTreatment::NonRealization => "non_realization",
        clams_lots::DisposalTreatment::WriteOff => "write_off",
    }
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
    let buffered = std::io::BufWriter::with_capacity(64 * 1024, writer);
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(buffered);
    csv.write_record(header(fiat))?;
    let mut buf = String::with_capacity(64);
    let mut cache = ConnectionsCache::new();
    for receipt in receipts {
        for row in receipt.rows() {
            write_row(&mut csv, &mut buf, &mut cache, row, &receipt.network)?;
        }
    }
    csv.flush().map_err(csv::Error::from)?;
    Ok(())
}
