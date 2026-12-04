#![doc = "Values both retained peg legs at the Liquid-time price without changing their source times or quantities."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::JournalOrigin;
use clams_ledger::{Amount, Decimal};
use clams_lots::{JournalInput, fiat_value};
use clams_rates::{CurrencyPair, UtcHour};
use clams_source::liquid_policy::{LiquidPegBinding, LiquidPegEndpoint, LiquidPolicy};
use clams_storage_sqlite::api::{
    PageLimit, StorageError, catalogue::ConnectionSettings, journal::JournalEvent,
};

use super::{BASIS_PRECISION, LotsError, LotsRequest, postings};
use crate::{EngineJournalRead, EngineRead, effective_journal, rates::RateLookup};

#[derive(Default)]
pub(super) struct PegValues {
    prices: BTreeMap<String, BTreeMap<String, Option<Amount>>>,
    costs: BTreeMap<String, Option<Amount>>,
    proceeds: BTreeMap<String, Option<Amount>>,
    fee_prices: BTreeMap<String, Option<Decimal>>,
}

impl PegValues {
    pub(super) fn load(read: &EngineRead<'_>, request: &LotsRequest) -> Result<Self, LotsError> {
        let reader = EngineJournalRead::open_raw(read, request.read_limits)?;
        let mut values = Self::default();
        let mut cursor = None;
        let mut seen = BTreeSet::new();
        loop {
            let page = read.connection_descriptors(cursor.as_ref(), PageLimit::default())?;
            for descriptor in page.items {
                let Some(ConnectionSettings::LiquidDescriptor(_)) = descriptor
                    .configuration
                    .and_then(|record| record.configuration.settings)
                else {
                    continue;
                };
                let Some(genesis) = read.view().liquid_genesis(descriptor.connection.id)? else {
                    continue;
                };
                if let Some(liquid) = read
                    .connection_policy(descriptor.connection.id)?
                    .and_then(|stored| stored.policy.liquid)
                {
                    for binding in &liquid.pegs {
                        if !seen.insert((genesis, binding.liquid_txid.clone(), binding.endpoint)) {
                            continue;
                        }
                        values.binding(read, &reader, request, &genesis, binding, &liquid)?;
                    }
                }
            }
            cursor = page.next;
            if cursor.is_none() {
                break;
            }
        }
        Ok(values)
    }

    fn binding(
        &mut self,
        read: &EngineRead<'_>,
        reader: &EngineJournalRead<'_>,
        request: &LotsRequest,
        network: &elements::BlockHash,
        binding: &LiquidPegBinding,
        policy: &LiquidPolicy,
    ) -> Result<(), LotsError> {
        let origin = JournalOrigin::new(
            format!("liquid:{network}:{}", binding.liquid_txid),
            "liquid-transaction",
        )
        .map_err(StorageError::corrupt_because(
            "invalid retained Liquid peg origin",
        ))?;
        let outpoint: bitcoin::OutPoint =
            binding
                .bitcoin_outpoint
                .parse()
                .map_err(StorageError::corrupt_because(
                    "invalid retained Bitcoin peg outpoint",
                ))?;
        let liquid = find(reader, &origin, None)?;
        let line = clams_journal::bitcoin::output_counterparty_line(outpoint.vout);
        let bitcoin = find(
            reader,
            &crate::projection::bitcoin::journal_origin(
                binding.bitcoin_network,
                &outpoint.txid.to_string(),
            )?,
            Some(&line),
        )?;
        let price = liquid
            .as_ref()
            .zip(bitcoin.as_ref())
            .map(|(event, _)| price_for(read, request, event))
            .transpose()?
            .flatten();
        if let Some(event) = &bitcoin {
            self.bitcoin_values(
                event,
                request,
                &line,
                binding.endpoint,
                price,
                price_for(read, request, event)?,
            )?;
        }
        if let Some(event) = &liquid {
            let values = match binding.endpoint {
                LiquidPegEndpoint::Input(_) => &mut self.costs,
                LiquidPegEndpoint::Output(_) => &mut self.proceeds,
            };
            let amount = bitcoin.as_ref().and_then(|event| {
                event
                    .journal
                    .postings()
                    .iter()
                    .find(|posting| posting.line_id().as_str() == line)
                    .map(clams_ledger::Posting::amount)
            });
            let amount = amount
                .zip(price)
                .map(|(amount, price)| fiat_value(amount, price, BASIS_PRECISION))
                .transpose()?;
            let total = values
                .entry(event.journal.id().as_str().to_owned())
                .or_insert(Some(Amount::zero(BASIS_PRECISION)?));
            *total = total
                .zip(amount)
                .map(|(previous, amount)| previous.checked_add(amount))
                .transpose()?;
            let transaction = crate::connection_policy::liquid_transaction(
                read,
                &network.to_string(),
                &binding.liquid_txid,
            )?;
            if policy.unbound_peg(&binding.liquid_txid, &transaction) {
                values.insert(event.journal.id().as_str().to_owned(), None);
            }
        }
        Ok(())
    }

    fn bitcoin_values(
        &mut self,
        event: &JournalEvent,
        request: &LotsRequest,
        line: &str,
        endpoint: LiquidPegEndpoint,
        price: Option<Decimal>,
        ordinary_price: Option<Decimal>,
    ) -> Result<(), LotsError> {
        let fee_price = self
            .fee_prices
            .entry(event.journal.id().as_str().to_owned())
            .or_insert(price);
        if *fee_price != price {
            *fee_price = None;
        }
        let entries = self
            .prices
            .entry(event.journal.id().as_str().to_owned())
            .or_default();
        for posting in event.journal.postings() {
            if posting.asset_id() == request.bitcoin_asset
                && !request.owned_accounts.contains(&posting.account_id())
                && posting.role() != clams_ledger::PostingRole::Fee
            {
                let value = ordinary_price
                    .map(|price| fiat_value(posting.amount(), price, BASIS_PRECISION))
                    .transpose()?;
                entries
                    .entry(posting.line_id().as_str().to_owned())
                    .or_insert(value);
            }
        }
        if let Some(posting) = event
            .journal
            .postings()
            .iter()
            .find(|posting| posting.line_id().as_str() == line)
        {
            entries.insert(
                line.to_owned(),
                price
                    .map(|price| fiat_value(posting.amount(), price, BASIS_PRECISION))
                    .transpose()?,
            );
            let total = event
                .journal
                .postings()
                .iter()
                .filter(|other| other.side() == posting.side())
                .filter_map(|other| entries.get(other.line_id().as_str()))
                .try_fold(Some(Amount::zero(BASIS_PRECISION)?), |total, value| {
                    total
                        .zip(*value)
                        .map(|(total, value)| total.checked_add(value))
                        .transpose()
                })?;
            match endpoint {
                LiquidPegEndpoint::Input(_) => &mut self.proceeds,
                LiquidPegEndpoint::Output(_) => &mut self.costs,
            }
            .insert(event.journal.id().as_str().to_owned(), total);
        }
        Ok(())
    }

    pub(super) fn apply(&self, event: &JournalEvent, input: &mut JournalInput) -> bool {
        let mut unknown = event.kind
            == clams_journal::ActivityKind::Liquid(clams_journal::LiquidActivityKind::Peg).as_str()
            && !self.costs.contains_key(&input.id)
            && !self.proceeds.contains_key(&input.id);
        if unknown {
            input.price_override = None;
            input.settled = None;
            input.proceeds = None;
            input.fiat_fee = None;
            input.treatment = clams_lots::DisposalTreatment::Taxable;
            input.carryover = None;
        }
        if input.fee_price.is_none() {
            input.fee_price = self.fee_prices.get(&input.id).copied().flatten();
        }
        for (values, field) in [
            (&self.costs, &mut input.settled),
            (&self.proceeds, &mut input.proceeds),
        ] {
            if let Some(value) = values.get(&input.id) {
                input.price_override = None;
                input.fiat_fee = None;
                *field = *value;
                unknown |= value.is_none();
            }
        }
        unknown
    }
}

fn find(
    reader: &EngineJournalRead<'_>,
    origin: &JournalOrigin,
    line: Option<&str>,
) -> Result<Option<JournalEvent>, LotsError> {
    for mut event in reader.journals_by_origin(origin)? {
        let Some(journal) = effective_journal(&event)? else {
            continue;
        };
        if line.is_none_or(|line| {
            journal
                .postings()
                .iter()
                .any(|posting| posting.line_id().as_str() == line)
        }) {
            event.journal = journal;
            return Ok(Some(event));
        }
    }
    Ok(None)
}

fn price_for(
    read: &EngineRead<'_>,
    request: &LotsRequest,
    liquid: &JournalEvent,
) -> Result<Option<Decimal>, LotsError> {
    let pair = CurrencyPair::btc_to(request.fiat.clone());
    if let Some(rate) = postings::matching_rate(&liquid.metadata, &pair) {
        return Ok(Some(rate.rate));
    }
    let hour = UtcHour::floor_unix_seconds(liquid.journal.timestamp().timestamp())
        .map_err(crate::rates::RatesError::from)?;
    Ok(match read.exchange_rate(&pair, hour)? {
        RateLookup::Found(rate) => Some(super::rate_price(&rate).map_err(LotsError::from)?),
        RateLookup::Missing | RateLookup::Stale { .. } => None,
    })
}
