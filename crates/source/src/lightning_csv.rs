#![doc = "Maps Lightning node CSV rows to exact settlement and channel evidence."]

mod fields;
mod movement;
mod settlement;

use crate::csv_mapping::CsvRow;
use crate::{Cause, DecodedFact, SourceProtocol, SourceRecordId, SourceVersion};
use bitcoin::{OutPoint, Txid};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[doc = "Error locating invalid Lightning evidence in a mapped CSV row."]
#[derive(Debug, Error)]
#[error("Lightning CSV data row {row} has invalid or missing {field}: {cause}")]
pub struct RowError {
    row: u64,
    field: &'static str,
    #[source]
    cause: Cause,
}

#[doc = "One mapped Lightning settlement or channel record."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "record")]
pub enum Record {
    #[doc = "Native accounting settlement with the source's stable identity."]
    Settlement(Box<Settlement>),
    #[doc = "Current channel evidence indexed by its funding outpoint."]
    Channel(Channel),
}

#[doc = "A source-identified invoice, payment or forward."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    #[doc = "Source record identity."]
    pub id: SourceRecordId,
    #[doc = "Typed settlement facts."]
    pub fact: DecodedFact,
}

#[doc = "Channel facts that a CSV can establish without a funding or closing transaction body."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Channel {
    #[doc = "The source identifier used in settlement rows."]
    pub channel_id: SourceRecordId,
    #[doc = "The funding transaction and its exact output index."]
    pub funding: OutPoint,
    #[doc = "Channel state and any available closing transaction."]
    pub state: ChannelState,
    #[doc = "The channel's reported capacity in satoshis."]
    pub capacity_sat: Option<u64>,
    #[doc = "The reported opening height."]
    pub opened_height: Option<u32>,
    #[doc = "The reported closing height."]
    pub closed_height: Option<u32>,
}

#[doc = "State reported by a channel export."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelState {
    #[doc = "The channel is open."]
    Open,
    #[doc = "The channel is closed and may name the closing transaction."]
    Closed(Option<Txid>),
}

#[doc = "The source identity of interpreted Lightning CSV records."]
#[must_use]
pub fn source_version() -> SourceVersion {
    SourceVersion {
        protocol: SourceProtocol::LightningCsv,
        api: "mapped-lightning-csv".into(),
        record: 1,
    }
}

#[doc = "Decodes a bound CSV row into the declared Lightning dataset."]
#[doc = "# Errors"]
#[doc = "Returns the failing row and field for incomplete, ambiguous or invalid source data."]
pub fn decode_row(row: CsvRow<'_>) -> Result<Record, RowError> {
    let fields = fields::Fields(row);
    if !fields.0.has_expected_field_count() {
        return Err(fields.invalid("CSV field count"));
    }
    let kind = fields.required("kind")?;
    if kind == "channel" {
        return channel(&fields).map(Record::Channel);
    }
    let fact = match kind {
        "invoice" => DecodedFact::Invoice(settlement::invoice(&fields)?),
        "payment" => DecodedFact::Payment(settlement::payment(&fields)?),
        "payment_part" => DecodedFact::PaymentPart(settlement::payment_part(&fields)?),
        "forward" => DecodedFact::Forward(settlement::forward(&fields)?),
        "channel_movement" => DecodedFact::NativeMovement(movement::movement(
            &fields,
            crate::movements::MovementKind::Channel,
        )?),
        "chain_movement" => DecodedFact::NativeMovement(movement::movement(
            &fields,
            crate::movements::MovementKind::Chain,
        )?),
        _ => return Err(fields.invalid("kind")),
    };
    Ok(Record::Settlement(Box::new(Settlement {
        id: fields.id("id")?,
        fact,
    })))
}

fn channel(fields: &fields::Fields<'_>) -> Result<Channel, RowError> {
    let closed_height = fields.parse("closed_height")?;
    let closing = fields.parse("closing_txid")?;
    let state = match fields.required("status")? {
        "open" if closing.is_none() && closed_height.is_none() => ChannelState::Open,
        "closed" => ChannelState::Closed(closing),
        _ => return Err(fields.invalid("status")),
    };
    Ok(Channel {
        channel_id: fields.id("id")?,
        funding: OutPoint::new(
            fields.required_parsed("funding_txid")?,
            fields.required_parsed("funding_vout")?,
        ),
        state,
        capacity_sat: fields.parse("capacity_sat")?,
        opened_height: fields.parse("opened_height")?,
        closed_height,
    })
}
