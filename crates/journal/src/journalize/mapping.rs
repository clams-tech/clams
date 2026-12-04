#![doc = "Mapping of planned postings to accounts into journalized activities."]
use super::{
    AccountDecision, AccountRole, AccountRules, ActivityKind, AssetId, ConnectionId, Error,
    JournalError, JournalGroup, JournalId, JournalPlan, LightningGroupKey, LightningPlanError,
    LightningReconcileOutcome, LightningReviewReason, LightningSkipReason, LineId,
    ObservedPaymentPart, PlanError, PlanOutcome, Posting, PostingRole, ResolvedBitcoinTransaction,
    ResolvedLightningActivity, ReviewReason, RulesError, SettledForward, SettledInvoice,
    SettledPayment, SkipReason, plan_bitcoin_transaction, plan_lightning_activity,
    plan_observed_payment_part, reconcile_lightning,
};

#[doc = r" The account decision and its context for one stable journal line."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostingMapping {
    #[doc = r" The line this decision explains."]
    pub line_id: LineId,
    #[doc = r" The interpreted activity used to select rules."]
    pub activity: ActivityKind,
    #[doc = r" The wallet used to select wallet-specific rules."]
    pub wallet: ConnectionId,
    #[doc = r" The account role requested by the interpreted posting."]
    pub role: AccountRole,
    #[doc = r" The selected account and the specificity that supplied it."]
    pub decision: AccountDecision,
}
#[doc = r" A balanced journal and the account decisions that explain its postings."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalizedActivity {
    pub(super) activity: ActivityKind,
    pub(super) event_kind: crate::JournalKind,
    pub(super) journal: JournalGroup,
    pub(super) mappings: Vec<PostingMapping>,
}
impl JournalizedActivity {
    #[doc = r" Returns the interpreted activity."]
    #[must_use]
    pub const fn activity(&self) -> ActivityKind {
        self.activity
    }

    #[doc = r" Returns the validated accounting journal."]
    #[must_use]
    pub const fn journal(&self) -> &JournalGroup {
        &self.journal
    }

    #[doc = r" Returns account decisions in the same stable line-ID order as the journal."]
    #[must_use]
    pub fn mappings(&self) -> &[PostingMapping] {
        &self.mappings
    }

    #[doc = r" Takes the journal with its interpreted immutable activity classification."]
    #[must_use]
    pub fn into_envelope(self, origin: crate::JournalOrigin) -> crate::JournalEnvelope {
        crate::JournalEnvelope::new(self.journal, self.event_kind, origin)
    }

    #[doc = r" Takes ownership of the validated journal, discarding its mapping trace."]
    #[must_use]
    pub fn into_journal(self) -> JournalGroup {
        self.journal
    }
}
#[doc = r" Whether resolved transaction facts produced a journal or require other handling."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalizeOutcome {
    #[doc = r" A journal was generated and validated, with an account decision trace."]
    Posted(JournalizedActivity),
    #[doc = r" No journal is needed for a stated reason."]
    Skipped(SkipReason),
    #[doc = r" Facts are insufficient or the transaction needs an unsupported allocation."]
    NeedsReview(ReviewReason),
}
#[doc = r" A failure to interpret facts, resolve configured accounts, or validate postings."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum JournalizeError {
    #[doc = r" A transaction could not be represented as a posting plan."]
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[doc = r" A resolved Lightning activity could not be represented as a posting plan."]
    #[error(transparent)]
    LightningPlan(#[from] LightningPlanError),
    #[doc = r" An account assignment could not be resolved."]
    #[error(transparent)]
    Rules(#[from] RulesError),
    #[doc = r" Generated postings did not satisfy the ledger's invariants."]
    #[error(transparent)]
    Ledger(#[from] JournalError),
}
#[doc = r" Assigns accounts to an interpreted plan and validates its journal."]
#[doc = r""]
#[doc = r" Rules affect only account IDs. Amounts, sides, connection attribution, fee"]
#[doc = r" identity, assets, and journal/line IDs come exclusively from the plan. Each"]
#[doc = r" asset must balance independently. This function does not load configuration"]
#[doc = r" or read external state."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a typed error for an unknown configured wallet, an invalid account"]
#[doc = r" role, or a failure of the generated postings to satisfy ledger invariants."]
pub fn apply_account_rules(
    plan: &JournalPlan,
    rules: &AccountRules,
) -> Result<JournalizedActivity, JournalizeError> {
    let mut postings = Vec::with_capacity(plan.postings().len());
    let mut mappings = Vec::with_capacity(plan.postings().len());
    for intent in plan.postings() {
        let decision = rules.resolve_for(
            plan.id(),
            intent.line_id(),
            intent.activity(),
            intent.connection_id(),
            intent.account_role(),
        )?;
        let role = if intent.account_role().is_fee() {
            PostingRole::Fee
        } else {
            PostingRole::General
        };
        postings.push(Posting::new(
            intent.line_id().clone(),
            decision.account_id,
            intent.instrument(),
            intent.asset_id(),
            intent.side(),
            intent.amount(),
            role,
        ));
        mappings.push(PostingMapping {
            line_id: intent.line_id().clone(),
            activity: intent.activity(),
            wallet: intent.connection_id(),
            role: intent.account_role(),
            decision,
        });
    }

    let journal = JournalGroup::try_new(plan.id().clone(), plan.timestamp(), postings)?;
    Ok(JournalizedActivity {
        activity: plan.activity(),
        event_kind: plan.event_kind().clone(),
        journal,
        mappings,
    })
}
#[doc = r" Interprets a reconciled Bitcoin transaction and applies account rules."]
#[doc = r""]
#[doc = r" Skips and review reasons remain explicit outcomes; they never become silent"]
#[doc = r" omissions or balancing entries. The caller owns persistence, report completeness,"]
#[doc = r" and any decision to act on those outcomes."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a typed interpretation, account-mapping, or ledger-validation error."]
pub fn journalize_bitcoin_transaction(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
    rules: &AccountRules,
) -> Result<JournalizeOutcome, JournalizeError> {
    match plan_bitcoin_transaction(transaction, asset)? {
        PlanOutcome::Planned(plan) => {
            apply_account_rules(&plan, rules).map(JournalizeOutcome::Posted)
        }
        PlanOutcome::Skipped(reason) => Ok(JournalizeOutcome::Skipped(reason)),
        PlanOutcome::NeedsReview(reason) => Ok(JournalizeOutcome::NeedsReview(reason)),
    }
}
#[doc = r" Plans one reconciled Lightning activity, assigns accounts, and validates it."]
#[doc = r""]
#[doc = r" The caller associates `asset` with Bitcoin in satoshis; millisatoshi facts"]
#[doc = r" are represented exactly as fractional satoshis. Reconcile all owned payment"]
#[doc = r" and invoice observations together before calling this function. Each source"]
#[doc = r" event retains its own journal identity and settlement timestamp, and proven"]
#[doc = r" internal flows use transfer clearing."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a typed planning, account-mapping, or ledger-validation error."]
pub fn journalize_lightning_activity(
    activity: &ResolvedLightningActivity,
    asset: AssetId,
    rules: &AccountRules,
) -> Result<JournalizedActivity, JournalizeError> {
    let plan = plan_lightning_activity(activity, asset)?;
    apply_account_rules(&plan, rules)
}
#[doc = r" Plans and maps one independently observed outgoing Lightning payment part."]
#[doc = r""]
#[doc = r" This standalone path does not enter whole-payment reconciliation. Its"]
#[doc = r" principal remains externally classified, while the caller-proven custody"]
#[doc = r" location and ordinary `LightningSend` rules determine the asset and account"]
#[doc = r" assignments."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a typed planning, account-mapping, or ledger-validation error."]
pub fn journalize_observed_payment_part(
    part: &ObservedPaymentPart,
    asset: AssetId,
    rules: &AccountRules,
) -> Result<JournalizedActivity, JournalizeError> {
    let plan = plan_observed_payment_part(part, asset)?;
    apply_account_rules(&plan, rules)
}
#[doc = r" One independent result from Lightning reconciliation and account mapping."]
#[derive(Debug)]
pub enum LightningJournalizeOutcome {
    #[doc = r" A source event produced a validated journal."]
    Posted {
        #[doc = r" Correlation or source group."]
        key: LightningGroupKey,
        #[doc = r" Independently identified source journal."]
        activity: JournalizedActivity,
    },
    #[doc = r" Insufficient or contradictory evidence; unrelated groups still proceed."]
    NeedsReview {
        #[doc = r" Correlation or source group."]
        key: LightningGroupKey,
        #[doc = r" Explanation requiring caller attention."]
        reason: LightningReviewReason,
    },
    #[doc = r" A source belongs to another settlement rail."]
    Skipped {
        #[doc = r" Correlation or source group."]
        key: LightningGroupKey,
        #[doc = r" Explicit skip evidence."]
        reason: LightningSkipReason,
    },
    #[doc = r" One source could not be planned or mapped; unrelated groups still proceed."]
    Failed {
        #[doc = r" Correlation or source group."]
        key: LightningGroupKey,
        #[doc = r" Exact source event whose plan or mapping failed."]
        journal_id: JournalId,
        #[doc = r" Typed planning or mapping failure."]
        error: JournalizeError,
    },
}
#[doc = r" Reconciles settled facts and retains every posted, review, skip, or error outcome."]
#[doc = r""]
#[doc = r" Source event IDs and settlement times survive later counterpart discovery."]
#[doc = r" Callers must account for every non-posted outcome before declaring a report"]
#[doc = r" complete; this function never treats a partial import as a complete snapshot."]
#[must_use]
pub fn journalize_lightning(
    payments: &[SettledPayment],
    invoices: &[SettledInvoice],
    forwards: &[SettledForward],
    asset: AssetId,
    rules: &AccountRules,
) -> Vec<LightningJournalizeOutcome> {
    let mut outcomes = Vec::new();
    for resolved in reconcile_lightning(payments, invoices, forwards) {
        match resolved {
            LightningReconcileOutcome::Resolved { key, activities } => {
                for activity in activities {
                    outcomes.push(
                        match journalize_lightning_activity(&activity, asset, rules) {
                            Ok(activity) => LightningJournalizeOutcome::Posted {
                                key: key.clone(),
                                activity,
                            },
                            Err(error) => LightningJournalizeOutcome::Failed {
                                key: key.clone(),
                                journal_id: activity.journal_id().clone(),
                                error,
                            },
                        },
                    );
                }
            }
            LightningReconcileOutcome::NeedsReview { key, reason } => {
                outcomes.push(LightningJournalizeOutcome::NeedsReview { key, reason });
            }
            LightningReconcileOutcome::Skipped { key, reason } => {
                outcomes.push(LightningJournalizeOutcome::Skipped { key, reason });
            }
        }
    }
    outcomes
}
