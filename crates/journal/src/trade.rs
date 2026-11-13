#![doc = r" Exact exchange fills, including fees in either traded asset or a third asset."]

mod managed;
pub use managed::*;

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{ConnectionId, DateTime, EntrySide, JournalId, Utc};
use thiserror::Error;

use crate::movement::{self, Charge, Holding, MovementError};
use crate::{AccountRole, ActivityKind, JournalPlan};

#[doc = r" A complete individual fill, rather than an order-level running aggregate."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeFill {
    execution: TradeExecution,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TradeExecution {
    source_id: JournalId,
    source_wallet: ConnectionId,
    settled_at: DateTime<Utc>,
    sold: Holding,
    bought: Holding,
    charges: Vec<Charge>,
}

#[doc = r" Result of planning one fill in an exchange batch."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradePlanOutcome {
    #[doc = r" This source fill produced a posting plan."]
    Planned(JournalPlan),
    #[doc = r" An identical fill with this stable journal identity occurred earlier in the batch."]
    Duplicate {
        #[doc = r" Stable identity shared by the duplicate observations."]
        journal_id: JournalId,
    },
}

#[doc = r" Invalid exchange-fill facts or ambiguous batch input."]
#[derive(Debug, Error)]
pub enum TradeError {
    #[doc = r" Quantities, source identity, or charges could not be validated."]
    #[error(transparent)]
    Movement(#[from] MovementError),
    #[doc = r" Equal-asset movements are transfers, not exchange fills."]
    #[error("a trade must exchange distinct assets")]
    SameAsset,
    #[doc = r" A fill cannot silently move value through a different connection."]
    #[error("trade legs and charges must belong to the source wallet")]
    ForeignHolding,
    #[doc = r" The same source identity was supplied with different immutable fill facts."]
    #[error("conflicting trade fills for wallet {wallet} and source {source_id}")]
    SourceConflict {
        #[doc = r" Wallet-scoped exchange source."]
        wallet: ConnectionId,
        #[doc = r" Reused source fill identity."]
        source_id: JournalId,
    },
}

impl TradeFill {
    #[doc = r" Validates gross sold and bought amounts plus separately identified charges."]
    #[doc = r""]
    #[doc = r" A source ID must identify a fill, including its provider stream, rather"]
    #[doc = r" than only an order. Prices and valuations are intentionally unnecessary."]
    #[doc = r" Charges can use the sold asset, bought asset, or any third asset."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for zero legs, equal traded assets, foreign holdings,"]
    #[doc = r" duplicate or excessive charges, or inconsistent precision for one asset."]
    pub fn try_new(
        source_id: JournalId,
        source_wallet: ConnectionId,
        settled_at: DateTime<Utc>,
        sold: Holding,
        bought: Holding,
        charges: Vec<Charge>,
    ) -> Result<Self, TradeError> {
        Ok(Self {
            execution: TradeExecution::try_new(
                source_id,
                source_wallet,
                settled_at,
                sold,
                bought,
                charges,
            )?,
        })
    }
}

impl TradeExecution {
    pub(super) fn try_new(
        source_id: JournalId,
        source_wallet: ConnectionId,
        settled_at: DateTime<Utc>,
        sold: Holding,
        bought: Holding,
        mut charges: Vec<Charge>,
    ) -> Result<Self, TradeError> {
        movement::positive(sold.quantity, "sold")?;
        movement::positive(bought.quantity, "bought")?;
        if sold.quantity.asset == bought.quantity.asset {
            return Err(TradeError::SameAsset);
        }
        if sold.wallet != source_wallet
            || bought.wallet != source_wallet
            || charges
                .iter()
                .any(|charge| charge.holding.wallet != source_wallet)
        {
            return Err(TradeError::ForeignHolding);
        }
        movement::validate_charges(&charges)?;
        movement::validate_quantities(
            [sold.quantity, bought.quantity]
                .into_iter()
                .chain(charges.iter().map(|charge| charge.holding.quantity)),
        )?;
        movement::canonicalize_charges(&mut charges);
        Ok(Self {
            source_id,
            source_wallet,
            settled_at,
            sold,
            bought,
            charges,
        })
    }
}

impl TradeFill {
    #[doc = r" Returns the unchanged source fill identity."]
    #[must_use]
    pub const fn source_id(&self) -> &JournalId {
        &self.execution.source_id
    }

    #[doc = r" Returns the exchange connection that supplied this fill."]
    #[must_use]
    pub const fn source_wallet(&self) -> ConnectionId {
        self.execution.source_wallet
    }

    #[doc = r" Returns the source settlement timestamp."]
    #[must_use]
    pub const fn settled_at(&self) -> DateTime<Utc> {
        self.execution.settled_at
    }

    #[doc = r" Returns the exact gross sold holding."]
    #[must_use]
    pub const fn sold(&self) -> Holding {
        self.execution.sold
    }

    #[doc = r" Returns the exact gross bought holding."]
    #[must_use]
    pub const fn bought(&self) -> Holding {
        self.execution.bought
    }

    #[doc = r" Returns separately identified fees and rebates."]
    #[must_use]
    pub fn charges(&self) -> &[Charge] {
        &self.execution.charges
    }
}

#[doc = r" Plans independently balanced asset legs without inventing exchange rates."]
#[doc = r""]
#[doc = r" Trading counterlegs preserve the actual asset quantities. A future valuation"]
#[doc = r" layer can use these facts; amounts of different assets never cancel here."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns an error if derived posting or journal identities are invalid."]
pub fn plan_trade_fill(fill: &TradeFill) -> Result<JournalPlan, TradeError> {
    plan_execution(&fill.execution)
}

fn plan_execution(fill: &TradeExecution) -> Result<JournalPlan, TradeError> {
    let mut postings =
        Vec::with_capacity(4_usize.saturating_add(fill.charges.len().saturating_mul(2)));
    postings.extend([
        movement::intent(
            "sold:asset",
            fill.sold,
            EntrySide::Credit,
            fill.sold.custody.account_role(),
            ActivityKind::Trade,
        )?,
        movement::intent(
            "sold:clearing",
            fill.sold,
            EntrySide::Debit,
            AccountRole::TradeClearing,
            ActivityKind::Trade,
        )?,
        movement::intent(
            "bought:asset",
            fill.bought,
            EntrySide::Debit,
            fill.bought.custody.account_role(),
            ActivityKind::Trade,
        )?,
        movement::intent(
            "bought:clearing",
            fill.bought,
            EntrySide::Credit,
            AccountRole::TradeClearing,
            ActivityKind::Trade,
        )?,
    ]);
    movement::append_charges(&mut postings, &fill.charges, ActivityKind::Trade)?;
    Ok(JournalPlan::new(
        movement::source_journal_id("trade", fill.source_wallet, &fill.source_id)?,
        fill.settled_at,
        ActivityKind::Trade,
        postings,
    ))
}

#[doc = r" Plans a batch without allowing one duplicate or conflict to discard other fills."]
#[doc = r""]
#[doc = r" Results remain in input order. Identical duplicate facts are explicit and"]
#[doc = r" idempotent; different facts sharing `(wallet, source_id)` are conflicts."]
#[must_use]
pub fn plan_trade_fills(fills: &[TradeFill]) -> Vec<Result<TradePlanOutcome, TradeError>> {
    let mut canonical = BTreeMap::<(ConnectionId, JournalId), &TradeFill>::new();
    let mut conflicts = BTreeSet::new();
    for fill in fills {
        let key = (
            fill.execution.source_wallet,
            fill.execution.source_id.clone(),
        );
        if canonical
            .get(&key)
            .is_some_and(|previous| *previous != fill)
        {
            conflicts.insert(key);
        } else {
            canonical.entry(key).or_insert(fill);
        }
    }

    let mut observed = BTreeSet::new();
    fills
        .iter()
        .map(|fill| {
            let key = (
                fill.execution.source_wallet,
                fill.execution.source_id.clone(),
            );
            if conflicts.contains(&key) {
                return Err(TradeError::SourceConflict {
                    wallet: fill.execution.source_wallet,
                    source_id: fill.execution.source_id.clone(),
                });
            }
            if !observed.insert(key) {
                return movement::source_journal_id(
                    "trade",
                    fill.execution.source_wallet,
                    &fill.execution.source_id,
                )
                .map(|journal_id| TradePlanOutcome::Duplicate { journal_id })
                .map_err(TradeError::from);
            }
            plan_trade_fill(fill).map(TradePlanOutcome::Planned)
        })
        .collect()
}
