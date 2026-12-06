#![doc = "Amounts, times and lineage used by the native Lightning settlement planner."]
use super::{RowError, fields::Fields};
use crate::{
    EntityStatus, ForwardFact, InvoiceFact, InvoiceSettlementRail, ObservedPaymentPartFact,
    PaymentFact,
};
use clams_ledger::Amount;

pub(super) fn invoice(fields: &Fields<'_>) -> Result<InvoiceFact, RowError> {
    let status = fields.status()?;
    let amount_received = fields.parse::<u64>("amount_msat")?;
    if status == EntityStatus::Complete && amount_received.is_none() {
        return Err(fields.invalid("amount_msat"));
    }
    Ok(InvoiceFact {
        payment_hash: fields.hash()?,
        payment_address: None,
        amount: fields
            .parse("requested_msat")?
            .map(|units| Amount::from_msats(units).into()),
        amount_received: Amount::from_msats(amount_received.unwrap_or(0)).into(),
        created_at: fields.timestamp("created_at")?,
        settled_at: fields.settled_at(status)?,
        status,
        settlement_rail: InvoiceSettlementRail::Lightning,
        description: fields.value("description").map(str::to_owned),
        label: fields.value("label").map(str::to_owned),
        htlcs: Vec::new(),
    })
}

pub(super) fn payment(fields: &Fields<'_>) -> Result<PaymentFact, RowError> {
    let status = fields.status()?;
    let principal = fields.required_parsed::<u64>("amount_msat")?;
    let fee = match status {
        EntityStatus::Complete => fields.required_parsed::<u64>("fee_msat")?,
        EntityStatus::Pending | EntityStatus::Failed => {
            fields.parse::<u64>("fee_msat")?.unwrap_or_default()
        }
        EntityStatus::Unresolved | EntityStatus::Absent => return Err(fields.invalid("status")),
    };
    let gross = principal
        .checked_add(fee)
        .ok_or_else(|| fields.invalid("amount_msat + fee_msat"))?;
    Ok(PaymentFact {
        payment_index: None,
        payment_hash: fields.hash()?,
        payment_address: None,
        group_id: None,
        principal: Amount::from_msats(principal).into(),
        fee: Amount::from_msats(fee).into(),
        gross: Amount::from_msats(gross).into(),
        created_at: fields
            .timestamp("created_at")?
            .ok_or_else(|| fields.invalid("created_at"))?,
        completed_at: fields.settled_at(status)?,
        status,
        preimage: None,
        payment_request: None,
        description: fields.value("description").map(str::to_owned),
        label: fields.value("label").map(str::to_owned),
        attempts: Vec::new(),
    })
}

pub(super) fn payment_part(fields: &Fields<'_>) -> Result<ObservedPaymentPartFact, RowError> {
    let status = fields.status()?;
    let index = fields.required_parsed::<u64>("created_index")?;
    if index == 0 {
        return Err(fields.invalid("created_index"));
    }
    let principal = fields.parse::<u64>("amount_msat")?;
    let amount_sent = fields.required_parsed::<u64>("sent_msat")?;
    if principal.is_some_and(|amount| amount > amount_sent) {
        return Err(fields.invalid("amount_msat"));
    }
    Ok(ObservedPaymentPartFact {
        created_index: index,
        payment_hash: fields.hash()?,
        group_id: fields.required_parsed("group_id")?,
        part_id: fields.required_parsed("part_id")?,
        principal: principal.map(|amount| Amount::from_msats(amount).into()),
        amount_sent: Amount::from_msats(amount_sent).into(),
        created_at: fields
            .timestamp("created_at")?
            .ok_or_else(|| fields.invalid("created_at"))?,
        completed_at: fields.settled_at(status)?,
        status,
        preimage: None,
        description: fields.value("description").map(str::to_owned),
        label: fields.value("label").map(str::to_owned),
    })
}

pub(super) fn forward(fields: &Fields<'_>) -> Result<ForwardFact, RowError> {
    let status = fields.status()?;
    let amount_in = fields.required_parsed::<u64>("incoming_msat")?;
    let amount_out = fields.required_parsed::<u64>("outgoing_msat")?;
    let fee = amount_in
        .checked_sub(amount_out)
        .ok_or_else(|| fields.invalid("outgoing_msat"))?;
    if fields
        .parse::<u64>("fee_msat")?
        .is_some_and(|reported| reported != fee)
    {
        return Err(fields.invalid("fee_msat (must equal incoming_msat minus outgoing_msat)"));
    }
    Ok(ForwardFact {
        incoming_channel: fields.id("incoming_channel")?.as_str().to_owned(),
        outgoing_channel: fields.id("outgoing_channel")?.as_str().to_owned(),
        incoming_htlc_id: fields.parse("incoming_htlc_id")?,
        outgoing_htlc_id: fields.parse("outgoing_htlc_id")?,
        amount_in: Amount::from_msats(amount_in).into(),
        amount_out: Amount::from_msats(amount_out).into(),
        fee: Amount::from_msats(fee).into(),
        received_at: fields.timestamp("created_at")?,
        resolved_at: fields.settled_at(status)?,
        status,
    })
}
