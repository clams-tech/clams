#![doc = r" Immutable validated source handoff shared by journal and inventory composition."]
use clams_journal::{
    JournalEnvelope, JournalOrigin, JournalPlan, JournalizeError, apply_account_rules,
    channel::{ChannelClose, ChannelPlanOutcome, ChannelReviewReason, ChannelSkipReason},
    rules::AccountRules,
};
use clams_ledger::AssetId;

#[doc = r" Audit evidence retained with a prepared source."]
pub trait PreparedAudit {
    #[doc = r" Processing bounds applied to the retained source."]
    type Limits;

    #[doc = r" Compares every transaction-local fact and validation outcome, excluding"]
    #[doc = r" account rules and shared global ownership allocations."]
    fn same_source(&self, other: &Self) -> bool;

    #[doc = r" Checks complete retained-source bounds without copying source data."]
    fn within_limits(&self, limits: Self::Limits) -> bool;
}

#[doc = r" Complete checked source, independent of account labels and choices."]
#[doc = r""]
#[doc = r" Private fields prevent callers bypassing protocol, spend, role, fee and"]
#[doc = r" conservation validation. Equality binds every retained transaction-local fact"]
#[doc = r" and validation outcome, including witnesses, confirmations, fee allocations and"]
#[doc = r" calculation evidence. The shared global ownership index is excluded; normalized"]
#[doc = r" transaction-local ownership and its provenance remain bound in the audit."]
#[derive(Debug, Clone)]
pub struct PreparedSource<S, A> {
    subject: S,
    plans: Vec<JournalPlan>,
    origin: JournalOrigin,
    audit: A,
    bitcoin_asset: AssetId,
}

impl<S: PartialEq, A: PreparedAudit> PartialEq for PreparedSource<S, A> {
    fn eq(&self, other: &Self) -> bool {
        self.subject == other.subject
            && self.plans == other.plans
            && self.origin == other.origin
            && self.audit.same_source(&other.audit)
            && self.bitcoin_asset == other.bitcoin_asset
    }
}

impl<S: Eq, A: PreparedAudit> Eq for PreparedSource<S, A> {}

impl<S, A> PreparedSource<S, A> {
    pub(crate) const fn new(
        subject: S,
        plans: Vec<JournalPlan>,
        origin: JournalOrigin,
        audit: A,
        bitcoin_asset: AssetId,
    ) -> Self {
        Self {
            subject,
            plans,
            origin,
            audit,
            bitcoin_asset,
        }
    }

    #[doc = r" Bitcoin asset used for every validated plan."]
    #[must_use]
    pub const fn bitcoin_asset(&self) -> AssetId {
        self.bitcoin_asset
    }

    #[doc = r" Shared channel planner output, before account assignment."]
    #[must_use]
    pub fn plans(&self) -> &[JournalPlan] {
        &self.plans
    }

    #[doc = r" Canonical whole-transaction source identity."]
    #[must_use]
    pub const fn origin(&self) -> &JournalOrigin {
        &self.origin
    }

    #[doc = r" Complete bounded submitted source and validation outcomes."]
    #[must_use]
    pub const fn audit(&self) -> &A {
        &self.audit
    }

    #[doc = r" Applies account choices atomically without reinterpreting source facts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the account-mapping error; no partial journals escape."]
    pub fn journalize(
        &self,
        rules: &AccountRules,
    ) -> Result<Vec<JournalEnvelope>, JournalizeError> {
        self.plans
            .iter()
            .map(|plan| {
                apply_account_rules(plan, rules)
                    .map(|activity| activity.into_envelope(self.origin.clone()))
            })
            .collect()
    }
}

impl<S, A: PreparedAudit> PreparedSource<S, A> {
    #[doc = r" Checks complete retained-source bounds without copying source data."]
    #[doc = r""]
    #[doc = r" Consumers impose their own fixed bounds before retaining this value or"]
    #[doc = r" comparing caller-supplied historical decisions. Derived channels and plans"]
    #[doc = r" are already limited by these complete source facts."]
    #[must_use]
    pub fn within_limits(&self, limits: A::Limits) -> bool {
        self.audit.within_limits(limits)
    }
}

impl<A> PreparedSource<ChannelClose, A> {
    #[doc = r" Complete validated close facts, roles, ownership and fee allocations."]
    #[must_use]
    pub const fn close(&self) -> &ChannelClose {
        &self.subject
    }
}

#[doc = r" Preparation result; account rules are not consulted at this boundary."]
#[derive(Debug)]
pub enum Preparation<P, R, F> {
    #[doc = r" Every channel and transaction-wide conservation check succeeded."]
    Prepared(Box<P>),
    #[doc = r" No owned accounting activity exists."]
    Skipped(ChannelSkipReason),
    #[doc = r" Bounded evidence requires review; no prepared value is returned."]
    NeedsReview(R),
    #[doc = r" Invalid evidence; no prepared value is returned."]
    Failed(F),
}

#[doc = r" Retained transaction-local audit plus the atomic disposition."]
#[derive(Debug)]
pub struct AuditedOutcome<A, D> {
    #[doc = r" Bounded submitted source and validation outcomes, including on rejection."]
    pub audit: A,
    #[doc = r" Complete preparation, posting, skip, review or failure."]
    pub disposition: D,
}

#[doc = r" Final accounting result built from a preparation; reviews and failures hold no journals."]
pub trait Disposition<R, F> {
    #[doc = r" Complete journals, ready to publish atomically."]
    fn posted(journals: Vec<JournalEnvelope>) -> Self;
    #[doc = r" The planner established no owned accounting activity."]
    fn skipped(reason: ChannelSkipReason) -> Self;
    #[doc = r" Evidence requires review."]
    fn needs_review(reason: R) -> Self;
    #[doc = r" Invalid evidence or account configuration."]
    fn failed(error: F) -> Self;
}

impl<S, A, R, F> Preparation<PreparedSource<S, A>, R, F> {
    #[doc = r" Applies account rules to a prepared source; every other outcome carries over."]
    pub(crate) fn into_disposition<D>(self, rules: &AccountRules) -> D
    where
        D: Disposition<R, F>,
        F: From<JournalizeError>,
    {
        match self {
            Self::Prepared(value) => match value.journalize(rules) {
                Ok(journals) => D::posted(journals),
                Err(error) => D::failed(error.into()),
            },
            Self::Skipped(reason) => D::skipped(reason),
            Self::NeedsReview(reason) => D::needs_review(reason),
            Self::Failed(error) => D::failed(error),
        }
    }
}

impl<S, A, R: From<ChannelReviewReason>, F> Preparation<PreparedSource<S, A>, R, F> {
    #[doc = r" Maps the shared channel planner outcome; `prepare` builds the source from its plans."]
    pub(crate) fn from_plan(
        outcome: ChannelPlanOutcome,
        prepare: impl FnOnce(Vec<JournalPlan>) -> Result<PreparedSource<S, A>, F>,
    ) -> Result<Self, F> {
        match outcome {
            ChannelPlanOutcome::NeedsReview(reason) => Ok(Self::NeedsReview(reason.into())),
            ChannelPlanOutcome::Skipped(reason) => Ok(Self::Skipped(reason)),
            ChannelPlanOutcome::Planned(plans) => Ok(Self::Prepared(Box::new(prepare(plans)?))),
        }
    }
}

impl<A, P, R, F> AuditedOutcome<A, Preparation<P, R, F>> {
    #[doc = r" Runs one preparation against a fresh audit; a failure keeps the audit it produced."]
    pub(crate) fn prepare(
        mut audit: A,
        run: impl FnOnce(&mut A) -> Result<Preparation<P, R, F>, F>,
    ) -> Self {
        let disposition = run(&mut audit).unwrap_or_else(Preparation::Failed);
        Self { audit, disposition }
    }
}

impl<S, A, R, F> AuditedOutcome<A, Preparation<PreparedSource<S, A>, R, F>> {
    #[doc = r" Applies account rules to the prepared source, keeping the audit unchanged."]
    pub(crate) fn finish<D>(self, rules: &AccountRules) -> AuditedOutcome<A, D>
    where
        D: Disposition<R, F>,
        F: From<JournalizeError>,
    {
        AuditedOutcome {
            audit: self.audit,
            disposition: self.disposition.into_disposition(rules),
        }
    }
}
