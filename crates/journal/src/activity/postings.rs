#![doc = "Account roles and posting intents that plans emit before account assignment."]
use super::{
    AccountRole, ActivityKind, Amount, AssetId, ConnectionId, DateTime, EntrySide, Instrument,
    JournalId, LineId, Utc,
};

impl AccountRole {
    #[doc = r" Whether this role recognizes an incurred fee, exactly once."]
    #[must_use]
    pub const fn is_fee(self) -> bool {
        matches!(self, Self::Fee | Self::LiquidityFee | Self::OnChainFee)
    }
}
#[doc = r" A posting whose amount, side, ownership, and role have been established."]
#[doc = r""]
#[doc = r" Only this crate's activity interpreters construct intents. Configurable rules"]
#[doc = r" can assign accounts but cannot alter these facts or their stable line identity."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostingIntent {
    pub(super) line_id: LineId,
    pub(super) instrument: Instrument,
    pub(super) asset_id: AssetId,
    pub(super) side: EntrySide,
    pub(super) amount: Amount,
    pub(super) account_role: AccountRole,
    pub(super) activity: ActivityKind,
}
impl PostingIntent {
    pub(crate) const fn new(
        line_id: LineId,
        instrument: Instrument,
        asset_id: AssetId,
        side: EntrySide,
        amount: Amount,
        account_role: AccountRole,
        activity: ActivityKind,
    ) -> Self {
        Self {
            line_id,
            instrument,
            asset_id,
            side,
            amount,
            account_role,
            activity,
        }
    }

    #[doc = r" Returns this posting's economic component, used to select account rules."]
    #[must_use]
    pub const fn activity(&self) -> ActivityKind {
        self.activity
    }

    #[doc = r" Returns the identity of this logical line within its journal."]
    #[must_use]
    pub const fn line_id(&self) -> &LineId {
        &self.line_id
    }

    #[doc = r" Returns the instrument this line moves."]
    #[must_use]
    pub const fn instrument(&self) -> Instrument {
        self.instrument
    }

    #[doc = r" Returns the wallet attributed to this line: the owner of its instrument."]
    #[must_use]
    pub const fn connection_id(&self) -> ConnectionId {
        self.instrument.connection_id()
    }

    #[doc = r" Returns the asset whose exact quantity this posting records."]
    #[must_use]
    pub const fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    #[doc = r" Returns the accounting side established by the activity interpreter."]
    #[must_use]
    pub const fn side(&self) -> EntrySide {
        self.side
    }

    #[doc = r" Returns the exact quantity established by the activity interpreter."]
    #[must_use]
    pub const fn amount(&self) -> Amount {
        self.amount
    }

    #[doc = r" Returns the role used to select an account."]
    #[must_use]
    pub const fn account_role(&self) -> AccountRole {
        self.account_role
    }

    pub(crate) fn logical_bytes(&self) -> usize {
        self.line_id.as_str().len().saturating_add(64)
    }
}
#[doc = r" An interpreted activity ready for account assignment and ledger validation."]
#[doc = r""]
#[doc = r" A plan contains no account choices. It can be reapplied to different rule"]
#[doc = r" configurations without fetching wallet data or changing its economic facts."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalPlan {
    pub(super) id: JournalId,
    pub(super) timestamp: DateTime<Utc>,
    pub(super) activity: ActivityKind,
    pub(super) event_kind: crate::JournalKind,
    pub(super) postings: Vec<PostingIntent>,
}
impl JournalPlan {
    pub(crate) fn new(
        id: JournalId,
        timestamp: DateTime<Utc>,
        activity: ActivityKind,
        mut postings: Vec<PostingIntent>,
    ) -> Self {
        postings.sort_by(|left, right| left.line_id.cmp(&right.line_id));
        Self {
            id,
            timestamp,
            activity,
            event_kind: crate::JournalKind::from_plan_kind(crate::PlanEventKind::Activity(
                activity,
            )),
            postings,
        }
    }

    pub(crate) fn with_event_kind(mut self, kind: crate::PlanEventKind) -> Self {
        self.event_kind = crate::JournalKind::from_plan_kind(kind);
        self
    }

    #[doc = r" Returns the explicit immutable source event classification."]
    #[must_use]
    pub const fn event_kind(&self) -> &crate::JournalKind {
        &self.event_kind
    }

    #[doc = r" Returns the identity of the underlying economic transaction."]
    #[must_use]
    pub const fn id(&self) -> &JournalId {
        &self.id
    }

    #[doc = r" Returns the explicit timestamp supplied by the transaction facts."]
    #[must_use]
    pub const fn timestamp(&self) -> DateTime<Utc> {
        self.timestamp
    }

    #[doc = r" Returns a descriptive summary of the journal's activity."]
    #[doc = r""]
    #[doc = r" Mixed journals may contain multiple posting activities. Account rules use"]
    #[doc = r" each [`PostingIntent::activity`], independently of this summary."]
    #[must_use]
    pub const fn activity(&self) -> ActivityKind {
        self.activity
    }

    #[doc = r" Returns intents in stable line-ID order."]
    #[must_use]
    pub fn postings(&self) -> &[PostingIntent] {
        &self.postings
    }

    pub(crate) const fn logical_header_bytes(id: &str, event_kind: &str) -> usize {
        id.len().saturating_add(event_kind.len()).saturating_add(16)
    }

    #[doc = r" Returns the bounded logical bytes used by collection preparation."]
    #[must_use]
    pub fn logical_bytes(&self) -> usize {
        let header = Self::logical_header_bytes(self.id.as_str(), self.event_kind.as_str());
        self.postings.iter().fold(header, |total, posting| {
            total.saturating_add(posting.logical_bytes())
        })
    }
}
