#![doc = "Projects settled Lightning payments into journals."]

use super::{
    AmpSetId, ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedLightningOptions,
    ArchivedLightningProjection, ConnectionId, CorrelationGroupId, DateTime, ExactAmount,
    ForwardId, InvoiceId, LightningGroupKey, LightningJournalizeOutcome, LightningSkipReason,
    PaymentAddress, PaymentHash, PaymentId, SettledForward, SettledInvoice, SettledPayment,
    SettlementCorrelation, SettlementRail, Timestamp, Utc, journalize_lightning,
};

use crate::connections::archived_record::ArchivedRecord;
use bitcoin::hashes::Hash as _;
use clams_journal::lightning::{InvoiceAmountsMsats, PaymentAmountsMsats};

use super::lightning_lineage::{forward_lineage, invoice_parts, payment_attempts};

pub(super) fn project_payment(
    record: &ArchivedRecord,
    fact: &clams_source::PaymentFact,
    options: &ArchivedLightningOptions,
) -> Result<Vec<LightningJournalizeOutcome>, String> {
    let payment = settled_payment(
        record.source_id.as_str(),
        record.connection_id,
        fact,
        options.network,
    )?
    .with_channel_fundings(&options.channels);
    Ok(journalize_lightning(
        &[payment],
        &[],
        &[],
        options.asset,
        &options.rules,
    ))
}

pub(crate) fn settled_payment(
    source_id: &str,
    connection_id: ConnectionId,
    fact: &clams_source::PaymentFact,
    network: clams_journal::lightning::Network,
) -> Result<SettledPayment, String> {
    settled_group_payment(
        source_id,
        connection_id,
        fact,
        network,
        payment_correlation(fact)?,
        Vec::new(),
    )
}

pub(super) fn settled_root_payment(
    source_id: &str,
    connection_id: ConnectionId,
    fact: &clams_source::PaymentFact,
    network: clams_journal::lightning::Network,
) -> Result<SettledPayment, String> {
    settled_group_payment(
        source_id,
        connection_id,
        fact,
        network,
        base_payment_correlation(fact.payment_hash),
        Vec::new(),
    )
}

pub(crate) fn settled_group_payment(
    source_id: &str,
    connection_id: ConnectionId,
    fact: &clams_source::PaymentFact,
    network: clams_journal::lightning::Network,
    correlation: SettlementCorrelation,
    routing_fees: Vec<clams_journal::lightning::InternalRoutingFee>,
) -> Result<SettledPayment, String> {
    let settled_at = fact
        .completed_at
        .ok_or_else(|| "complete payment has no completion timestamp".to_owned())?;
    let principal = amount_msats(fact.principal)?;
    let fee = amount_msats(fact.fee)?;
    let mut payment = SettledPayment::try_new(
        network,
        PaymentId::new(source_id).map_err(|error| error.to_string())?,
        correlation,
        SettlementRail::Lightning,
        connection_id,
        ledger_timestamp(settled_at)?,
        PaymentAmountsMsats { principal, fee },
    )
    .map_err(|error| error.to_string())?;
    let attempts = payment_attempts(fact)?;
    if !attempts.is_empty() {
        payment = payment
            .try_with_attempt_amounts(attempts)
            .map_err(|error| error.to_string())?;
    }
    payment
        .try_with_internal_routing_fees(routing_fees)
        .map_err(|error| error.to_string())
}

pub(super) fn project_invoice(
    record: &ArchivedRecord,
    fact: &clams_source::InvoiceFact,
    options: &ArchivedLightningOptions,
) -> Result<Vec<LightningJournalizeOutcome>, String> {
    if let clams_source::InvoiceSettlementRail::Onchain { paid_outpoint } = &fact.settlement_rail {
        return project_onchain_invoice_skip(record, fact, paid_outpoint, options);
    }
    let invoice = settled_invoice(
        record.source_id.as_str(),
        record.connection_id,
        fact,
        options.network,
        None,
    )?
    .with_channel_fundings(&options.channels);
    Ok(journalize_lightning(
        &[],
        &[invoice],
        &[],
        options.asset,
        &options.rules,
    ))
}

pub(super) fn project_onchain_invoice_skip(
    record: &ArchivedRecord,
    fact: &clams_source::InvoiceFact,
    paid_outpoint: &clams_source::OnchainOutpointFact,
    options: &ArchivedLightningOptions,
) -> Result<Vec<LightningJournalizeOutcome>, String> {
    if fact.status != clams_source::EntityStatus::Complete
        || fact.settled_at.is_none()
        || amount_msats(fact.amount_received)? == 0
    {
        return Err("on-chain invoice lacks complete positive settlement facts".to_owned());
    }
    let id = InvoiceId::new(record.source_id.as_str()).map_err(|error| error.to_string())?;
    let paid_outpoint = bitcoin::OutPoint::new(
        bitcoin::Txid::from_byte_array(paid_outpoint.txid),
        paid_outpoint.output_index,
    );
    Ok(vec![LightningJournalizeOutcome::Skipped {
        key: LightningGroupKey::InvoiceSource {
            network: options.network,
            wallet: record.connection_id,
            id,
        },
        reason: LightningSkipReason::OnchainSettlement { paid_outpoint },
    }])
}

pub(crate) fn settled_invoice(
    source_id: &str,
    connection_id: ConnectionId,
    fact: &clams_source::InvoiceFact,
    network: clams_journal::lightning::Network,
    group_id: Option<&CorrelationGroupId>,
) -> Result<SettledInvoice, String> {
    let mut correlation = invoice_correlation(fact)?;
    if let Some(group_id) = group_id {
        correlation = correlation.with_group_id(group_id.clone());
    }
    settled_group_invoice(source_id, connection_id, fact, network, correlation)
}

pub(crate) fn settled_group_invoice(
    source_id: &str,
    connection_id: ConnectionId,
    fact: &clams_source::InvoiceFact,
    network: clams_journal::lightning::Network,
    correlation: SettlementCorrelation,
) -> Result<SettledInvoice, String> {
    let settled_at = fact
        .settled_at
        .ok_or_else(|| "complete invoice has no settlement timestamp".to_owned())?;
    let received = amount_msats(fact.amount_received)?;
    let mut invoice = SettledInvoice::try_new(
        network,
        InvoiceId::new(source_id).map_err(|error| error.to_string())?,
        correlation,
        match &fact.settlement_rail {
            clams_source::InvoiceSettlementRail::Lightning => SettlementRail::Lightning,
            clams_source::InvoiceSettlementRail::Onchain { paid_outpoint } => {
                SettlementRail::Onchain(bitcoin::OutPoint::new(
                    bitcoin::Txid::from_byte_array(paid_outpoint.txid),
                    paid_outpoint.output_index,
                ))
            }
        },
        connection_id,
        ledger_timestamp(settled_at)?,
        InvoiceAmountsMsats {
            requested: fact.amount.map(amount_msats).transpose()?,
            gross: received,
            net: received,
            liquidity_fee: 0,
        },
    )
    .map_err(|error| error.to_string())?;
    let parts = invoice_parts(fact)?;
    if !parts.is_empty() {
        invoice = invoice
            .try_with_htlc_parts(parts)
            .map_err(|error| error.to_string())?;
    }
    Ok(invoice)
}

pub(super) fn payment_correlation(
    fact: &clams_source::PaymentFact,
) -> Result<SettlementCorrelation, String> {
    let mut correlation = base_payment_correlation(fact.payment_hash);
    if let Some(group_id) = fact.group_id {
        correlation = correlation.with_group_id(
            CorrelationGroupId::new(&group_id.to_string()).map_err(|error| error.to_string())?,
        );
    }
    Ok(correlation)
}

fn base_payment_correlation(hash: [u8; 32]) -> SettlementCorrelation {
    SettlementCorrelation::payment_hash(PaymentHash::from_byte_array(hash))
}

pub(crate) fn payment_hash_correlation_key(hash: [u8; 32]) -> String {
    base_payment_correlation(hash).to_string()
}

#[doc = r" The AMP sets the HTLCs of an invoice name."]
pub(crate) enum AmpSets {
    #[doc = r" No HTLC names a set: the invoice settles under its payment hash."]
    None,
    #[doc = r" Every named HTLC belongs to this one set."]
    One([u8; 32]),
    #[doc = r" The HTLCs name several sets, which no correlation can express."]
    Many,
}

impl AmpSets {
    #[doc = r" The sets named by the HTLCs of `fact`."]
    pub(crate) fn of(fact: &clams_source::InvoiceFact) -> Self {
        let sets = fact
            .htlcs
            .iter()
            .filter_map(|htlc| htlc.amp_set_id)
            .collect::<std::collections::BTreeSet<_>>();
        let mut sets = sets.into_iter();
        match (sets.next(), sets.next()) {
            (None, _) => Self::None,
            (Some(set), None) => Self::One(set),
            (Some(_), Some(_)) => Self::Many,
        }
    }
}

#[doc = r" The correlation of an invoice paid by one AMP set."]
pub(crate) fn amp_correlation(
    set_id: [u8; 32],
    payment_address: Option<[u8; 32]>,
) -> SettlementCorrelation {
    match payment_address {
        Some(address) => SettlementCorrelation::amp_with_payment_address(
            AmpSetId::from_bytes(set_id),
            PaymentAddress::from_bytes(address),
        ),
        None => SettlementCorrelation::amp(AmpSetId::from_bytes(set_id)),
    }
}

pub(crate) fn invoice_correlation(
    fact: &clams_source::InvoiceFact,
) -> Result<SettlementCorrelation, String> {
    match AmpSets::of(fact) {
        AmpSets::None => Ok(SettlementCorrelation::payment_hash(
            PaymentHash::from_byte_array(fact.payment_hash),
        )),
        AmpSets::One(set_id) => Ok(amp_correlation(set_id, fact.payment_address)),
        AmpSets::Many => Err("invoice contains more than one AMP set identity".to_owned()),
    }
}

pub(super) fn project_forward(
    record: &ArchivedRecord,
    fact: &clams_source::ForwardFact,
    options: &ArchivedLightningOptions,
) -> Result<Vec<LightningJournalizeOutcome>, String> {
    let forward =
        settled_forward(record, fact, options.network)?.with_channel_fundings(&options.channels);

    if record.source_version == clams_source::lnd_rest::source_version()
        && forward.earned_fee_msats() == 0
        && forward.incoming_htlc().is_none()
        && forward.outgoing_htlc().is_none()
    {
        return Ok(Vec::new());
    }
    Ok(journalize_lightning(
        &[],
        &[],
        &[forward],
        options.asset,
        &options.rules,
    ))
}

pub(crate) fn settled_forward(
    record: &ArchivedRecord,
    fact: &clams_source::ForwardFact,
    network: clams_journal::lightning::Network,
) -> Result<SettledForward, String> {
    let amount_in = amount_msats(fact.amount_in)?;
    let amount_out = amount_msats(fact.amount_out)?;
    let settled_at = fact
        .resolved_at
        .ok_or_else(|| "complete forward lacks native settlement time".to_owned())?;
    let forward = SettledForward::try_new(
        network,
        ForwardId::new(record.source_id.as_str()).map_err(|error| error.to_string())?,
        record.connection_id,
        ledger_timestamp(settled_at)?,
        amount_in,
        amount_out,
    )
    .map_err(|error| error.to_string())?;
    Ok(match forward_lineage(fact)? {
        Some((incoming, outgoing)) => forward.with_htlc_lineage(incoming, outgoing),
        None => forward,
    })
}

pub(super) fn ledger_timestamp(timestamp: Timestamp) -> Result<DateTime<Utc>, String> {
    DateTime::from_timestamp(timestamp.seconds(), timestamp.nanoseconds())
        .ok_or_else(|| "source timestamp is outside the ledger range".to_owned())
}

pub(super) fn amount_msats(amount: ExactAmount) -> Result<u64, String> {
    let amount = amount.into_amount();
    if amount.precision() != 3 {
        return Err(format!(
            "Lightning amount precision {} is not millisatoshi precision 3",
            amount.precision()
        ));
    }
    u64::try_from(amount.value().mantissa()).map_err(|source_error| {
        format!("Lightning amount does not fit in u64 millisatoshis: {source_error}")
    })
}

pub(super) fn observation_label(record: &ArchivedRecord) -> String {
    format!(
        "{}:{}:{}",
        record.connection_id,
        record.dataset.as_str(),
        record.source_id
    )
}

mod outcomes;
pub(super) use outcomes::collect_lightning_outcomes;
