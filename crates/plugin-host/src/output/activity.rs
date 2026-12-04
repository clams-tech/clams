#![doc = r" Validates a plugin's managed-balance activities and trades from WIT payloads."]

use clams_journal::trade::{
    ManagedTrade, ManagedTradeInput, TradeCharge, TradeChargeKind, TradeGranularity, TradeQuantity,
};
use clams_journal::transfer::managed_balance::{
    BalanceEffect, ManagedAccountKind, ManagedBalanceActivity, ManagedBalanceActivityInput,
    ManagedBalanceLeg, ManagedLegTarget,
};
use clams_ledger::{Amount, EntrySide, MAX_INSTRUMENT_KEY_BYTES, Timestamp};

use super::{Outcome, Validation};
use crate::error::plugin_text;
use crate::wit;

const MAX_NETWORK_BYTES: usize = 64;

impl Validation<'_> {
    fn quantity(&self, value: wit::Quantity) -> Result<TradeQuantity, String> {
        let asset = self.asset(&value.asset)?;
        Ok(TradeQuantity {
            asset_id: asset.id.to_string(),
            amount: value.amount,
            precision: asset.precision,
        })
    }

    pub(super) fn trade(&self, provider_id: &str, trade: wit::Trade) -> Result<Outcome, String> {
        let settled_at = Timestamp::from_timestamp_millis(trade.settled_at_millis)
            .ok_or_else(|| "settled-at-millis is outside the supported time range".to_owned())?;
        let network =
            self.optional_identifier(trade.network, "trade network", MAX_NETWORK_BYTES)?;
        let managed_account = self.optional_identifier(
            trade.managed_account,
            "trade managed-account",
            MAX_INSTRUMENT_KEY_BYTES,
        )?;
        let sold = self.quantity(trade.sold)?;
        let bought = self.quantity(trade.bought)?;
        let mut charges = Vec::with_capacity(trade.charges.len());
        for charge in trade.charges {
            charges.push(TradeCharge {
                id: charge.id,
                quantity: self.quantity(charge.quantity)?,
                kind: if charge.rebate {
                    TradeChargeKind::Rebate
                } else {
                    TradeChargeKind::Fee
                },
            });
        }
        let trade = ManagedTrade::try_from(ManagedTradeInput {
            source_id: provider_id.to_owned(),
            wallet_id: self.connection.to_string(),
            revision: 1,
            settled_at: settled_at.to_rfc3339(),
            granularity: TradeGranularity::IndividualFill,
            sold,
            bought,
            charges,
        })
        .map_err(|error| error.to_string())?;
        Ok(Outcome::Trade {
            trade,
            network,
            managed_account,
        })
    }

    pub(super) fn activity(
        &self,
        provider_id: &str,
        activity: wit::Activity,
    ) -> Result<(ManagedBalanceActivity, Timestamp), String> {
        let asset = self.asset(&activity.asset)?;
        let occurred_at = Timestamp::from_timestamp_millis(activity.occurred_at_millis)
            .ok_or_else(|| "occurred-at-millis is outside the supported time range".to_owned())?;
        let whole_second = Timestamp::from_timestamp(occurred_at.timestamp(), 0)
            .ok_or_else(|| "occurred-at-millis is outside the supported time range".to_owned())?;
        let legs = activity
            .legs
            .into_iter()
            .map(|leg| self::leg(leg, asset.precision, self.secrets))
            .collect::<Result<Vec<_>, _>>()?;
        let input = ManagedBalanceActivityInput {
            connection: self.connection,
            source_event_id: provider_id.to_owned(),
            occurred_at: whole_second,
            asset: asset.id,
            description: activity.description,
            legs,
        };
        let validated = ManagedBalanceActivity::try_new(input, asset.precision)
            .map_err(|error| error.to_string())?;
        Ok((validated, occurred_at))
    }
}

fn leg(leg: wit::Leg, precision: u8, secrets: &[&[u8]]) -> Result<ManagedBalanceLeg, String> {
    let amount = Amount::parse(&leg.amount, precision).map_err(|error| {
        format!(
            "leg {} amount {}: {error}",
            plugin_text(&leg.id, secrets),
            plugin_text(&leg.amount, secrets)
        )
    })?;
    Ok(ManagedBalanceLeg {
        id: leg.id,
        target: target(leg.target),
        effect: map_pair(
            &leg.effect,
            [
                (wit::Effect::Increase, BalanceEffect::Increase),
                (wit::Effect::Decrease, BalanceEffect::Decrease),
            ],
            match leg.effect {
                wit::Effect::Increase => BalanceEffect::Increase,
                wit::Effect::Decrease => BalanceEffect::Decrease,
            },
        ),
        amount,
        instrument_ref: leg.instrument_ref,
    })
}

fn target(target: wit::Target) -> ManagedLegTarget {
    match target {
        wit::Target::ManagedAccount(account) => ManagedLegTarget::ManagedAccount {
            provider_key: account.provider_key,
            kind: account_kind(account.kind),
        },
        wit::Target::Income(category) => ManagedLegTarget::Income { category },
        wit::Target::Expense(category) => ManagedLegTarget::Expense { category },
        wit::Target::Fee(category) => ManagedLegTarget::Fee { category },
        wit::Target::TransferClearing(link_key) => ManagedLegTarget::TransferClearing { link_key },
        wit::Target::Unclassified(unclassified) => ManagedLegTarget::Unclassified {
            source_kind: unclassified.source_kind,
            increases_on: map_pair(
                &unclassified.increases_on,
                [
                    (wit::Side::Debit, EntrySide::Debit),
                    (wit::Side::Credit, EntrySide::Credit),
                ],
                match unclassified.increases_on {
                    wit::Side::Debit => EntrySide::Debit,
                    wit::Side::Credit => EntrySide::Credit,
                },
            ),
        },
    }
}

pub(super) fn account_kind(kind: wit::AccountKind) -> ManagedAccountKind {
    map_pair(
        &kind,
        [
            (wit::AccountKind::Deposit, ManagedAccountKind::Deposit),
            (wit::AccountKind::Credit, ManagedAccountKind::Credit),
        ],
        match kind {
            wit::AccountKind::Deposit => ManagedAccountKind::Deposit,
            wit::AccountKind::Credit => ManagedAccountKind::Credit,
        },
    )
}

pub(super) fn map_pair<W: Eq, T>(value: &W, pairs: [(W, T); 2], fallback: T) -> T {
    pairs
        .into_iter()
        .find_map(|(wit, out)| if &wit == value { Some(out) } else { None })
        .unwrap_or(fallback)
}
