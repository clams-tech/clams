#![doc = r" Managed account statements interpreted without rates or external state."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{ConnectionId, EntrySide, JournalId, Timestamp};
use thiserror::Error;

use crate::ManagedActivityKind;
use crate::movement::{self, Charge, Custody, Holding, MovementError, Quantity};
use crate::{AccountRole, ActivityKind, JournalPlan};

#[doc = r" An explicit source statement movement; its direction does not assert P&L."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedKind {
    #[doc = r" A gross deposit, before separately identified fees."]
    Deposit,
    #[doc = r" A withdrawal principal, excluding separately identified fees."]
    Withdrawal,
    #[doc = r" A mining reward credited by the custodian, classified by the source."]
    MiningPayout,
    #[doc = r" Interest credited by the custodian, classified by the source."]
    InterestPayout,
}

impl ManagedKind {
    const fn increases_balance(&self) -> bool {
        !matches!(self, Self::Withdrawal)
    }

    const fn activity(&self) -> ActivityKind {
        match self {
            Self::Deposit => ActivityKind::Managed(ManagedActivityKind::Receive),
            Self::Withdrawal => ActivityKind::Managed(ManagedActivityKind::Send),
            Self::MiningPayout => ActivityKind::Managed(ManagedActivityKind::MiningPayout),
            Self::InterestPayout => ActivityKind::Managed(ManagedActivityKind::InterestPayout),
        }
    }
}

#[doc = r" One complete source-statement event, with immutable source identity and time."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedEvent {
    source_id: JournalId,
    wallet: ConnectionId,
    settled_at: Timestamp,
    kind: ManagedKind,
    principal: Quantity,
    charges: Vec<Charge>,
}

#[doc = r" Result of planning one event in a managed-statement batch."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedPlanOutcome {
    #[doc = r" This source event produced a posting plan."]
    Planned(JournalPlan),
    #[doc = r" An identical event with this stable journal identity occurred earlier in the batch."]
    Duplicate {
        #[doc = r" Stable identity shared by the duplicate observations."]
        journal_id: JournalId,
    },
}

#[doc = r" Invalid managed-statement facts or ambiguous batch input."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum ManagedError {
    #[doc = r" A quantity, source identity, or charge is invalid."]
    #[error(transparent)]
    Movement(#[from] MovementError),
    #[doc = r" This source event cannot charge another wallet or custody location."]
    #[error("managed charges must belong to the statement wallet and managed custody")]
    ForeignCharge,
    #[doc = r" The same source identity was supplied with different immutable facts."]
    #[error("conflicting managed events for wallet {wallet} and source {source_id}")]
    SourceConflict {
        #[doc = r" Wallet-scoped managed statement source."]
        wallet: ConnectionId,
        #[doc = r" Reused source event identity."]
        source_id: JournalId,
    },
}

impl ManagedEvent {
    #[doc = r" Validates a complete event with gross principal and explicit charges."]
    #[doc = r""]
    #[doc = r" Source IDs must include the provider stream when stream IDs overlap."]
    #[doc = r" Fees and rebates remain separate exact movements and can use any asset."]
    #[doc = r" Cross-domain matching is deliberately performed later from exact journal"]
    #[doc = r" and line references; direction alone never turns this event into a transfer."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for zero values, duplicate or excessive charges, foreign"]
    #[doc = r" charge locations, or inconsistent units for one asset."]
    pub fn try_new(
        source_id: JournalId,
        wallet: ConnectionId,
        settled_at: Timestamp,
        kind: ManagedKind,
        principal: Quantity,
        mut charges: Vec<Charge>,
    ) -> Result<Self, ManagedError> {
        movement::positive(principal, "principal")?;
        Self::validate_charges(wallet, &charges)?;
        movement::validate_quantities(
            std::iter::once(principal).chain(charges.iter().map(|charge| charge.holding.quantity)),
        )?;
        movement::canonicalize_charges(&mut charges);
        Ok(Self {
            source_id,
            wallet,
            settled_at,
            kind,
            principal,
            charges,
        })
    }

    fn validate_charges(wallet: ConnectionId, charges: &[Charge]) -> Result<(), ManagedError> {
        movement::validate_charges(charges)?;
        if charges.iter().any(|charge| {
            charge.holding.wallet != wallet || charge.holding.custody != Custody::Managed
        }) {
            return Err(ManagedError::ForeignCharge);
        }
        Ok(())
    }

    #[doc = r" Returns the unchanged source event identifier."]
    #[must_use]
    pub const fn source_id(&self) -> &JournalId {
        &self.source_id
    }

    #[doc = r" Returns the statement wallet."]
    #[must_use]
    pub const fn wallet(&self) -> ConnectionId {
        self.wallet
    }

    #[doc = r" Returns the statement settlement timestamp."]
    #[must_use]
    pub const fn settled_at(&self) -> Timestamp {
        self.settled_at
    }

    #[doc = r" Returns the exact gross principal."]
    #[must_use]
    pub const fn principal(&self) -> Quantity {
        self.principal
    }

    #[doc = r" Returns separately identified fees and rebates."]
    #[must_use]
    pub fn charges(&self) -> &[Charge] {
        &self.charges
    }

    #[doc = r" Returns the explicit statement movement kind."]
    #[must_use]
    pub const fn kind(&self) -> &ManagedKind {
        &self.kind
    }
}

#[doc = r" Plans a source movement exactly once at its source timestamp."]
#[doc = r""]
#[doc = r" This function never creates another wallet's principal movement. A later,"]
#[doc = r" exact cross-domain match reclassifies the counterparty lines of both source"]
#[doc = r" plans while retaining each plan's identity and timestamp."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns an error if a derived ledger identifier is invalid."]
pub fn plan_managed_event(event: &ManagedEvent) -> Result<JournalPlan, ManagedError> {
    let activity = event.kind.activity();
    let mut postings =
        Vec::with_capacity(2_usize.saturating_add(event.charges.len().saturating_mul(2)));
    let (asset_side, counterparty_side) = if event.kind.increases_balance() {
        (EntrySide::Debit, EntrySide::Credit)
    } else {
        (EntrySide::Credit, EntrySide::Debit)
    };
    let holding = Holding {
        wallet: event.wallet,
        custody: Custody::Managed,
        quantity: event.principal,
    };
    postings.extend([
        movement::intent(
            "principal:asset",
            holding,
            asset_side,
            AccountRole::Managed(crate::ManagedHolding::Custody),
            activity,
        )?,
        movement::intent(
            "principal:counterparty",
            holding,
            counterparty_side,
            AccountRole::Counterparty,
            activity,
        )?,
    ]);
    movement::append_charges(&mut postings, &event.charges, activity)?;
    Ok(JournalPlan::new(
        movement::source_journal_id("managed", event.wallet, &event.source_id)?,
        event.settled_at,
        activity,
        postings,
    )
    .with_event_kind(match event.kind() {
        ManagedKind::Deposit => crate::PlanEventKind::Deposit,
        ManagedKind::Withdrawal => crate::PlanEventKind::Withdrawal,
        ManagedKind::MiningPayout | ManagedKind::InterestPayout => {
            crate::PlanEventKind::Activity(activity)
        }
    }))
}

#[doc = r" Plans a batch without allowing one duplicate or conflict to discard other events."]
#[doc = r""]
#[doc = r" Results remain in input order. Identical duplicate facts are explicit and"]
#[doc = r" idempotent; different facts sharing `(wallet, source_id)` are conflicts."]
#[must_use]
pub fn plan_managed_events(
    events: &[ManagedEvent],
) -> Vec<Result<ManagedPlanOutcome, ManagedError>> {
    let mut canonical = BTreeMap::<(ConnectionId, JournalId), &ManagedEvent>::new();
    let mut conflicts = BTreeSet::new();
    for event in events {
        let key = (event.wallet, event.source_id.clone());
        if canonical
            .get(&key)
            .is_some_and(|previous| *previous != event)
        {
            conflicts.insert(key);
        } else {
            canonical.entry(key).or_insert(event);
        }
    }

    let mut observed = BTreeSet::new();
    events
        .iter()
        .map(|event| {
            let key = (event.wallet, event.source_id.clone());
            if conflicts.contains(&key) {
                return Err(ManagedError::SourceConflict {
                    wallet: event.wallet,
                    source_id: event.source_id.clone(),
                });
            }
            if !observed.insert(key) {
                return movement::source_journal_id("managed", event.wallet, &event.source_id)
                    .map(|journal_id| ManagedPlanOutcome::Duplicate { journal_id })
                    .map_err(ManagedError::from);
            }
            plan_managed_event(event).map(ManagedPlanOutcome::Planned)
        })
        .collect()
}
