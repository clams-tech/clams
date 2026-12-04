#![doc = r" Journals: entry sides, posting roles and postings."]

use crate::{AccountId, Amount, AssetId, ConnectionId, Instrument, JournalId, LineId, Timestamp};

#[doc = r" The accounting side of a posting."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum EntrySide {
    #[doc = r" Increases a debit-balance account or decreases a credit-balance account."]
    Debit,
    #[doc = r" Increases a credit-balance account or decreases a debit-balance account."]
    Credit,
}

impl EntrySide {
    #[doc = r" Returns the stable lowercase label for this side."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Debit => "debit",
            Self::Credit => "credit",
        }
    }
}

#[doc = r" The fee-recognition role of a posting line within a journal."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PostingRole {
    #[doc = r" A line without a dedicated fee-recognition role."]
    #[doc = r""]
    #[doc = r" A general line can contain a gross amount that includes fees. This role does"]
    #[doc = r" not assert that the amount is fee-free or represents principal alone."]
    General,
    #[doc = r" A dedicated fee-recognition line."]
    #[doc = r""]
    #[doc = r" Consumers can use this role to total an explicitly paid fee quantity once."]
    #[doc = r" Capital-gains reporting needs that quantity separately from ordinary spending"]
    #[doc = r" and payment principal when calculating cost basis. Account classification"]
    #[doc = r" alone cannot preserve the distinction, especially after account reassignment."]
    #[doc = r" This role records the fee fact; reporting rules decide its treatment."]
    #[doc = r" Mark the dedicated fee line, not also a gross wallet line that includes it."]
    Fee,
}

impl PostingRole {
    #[doc = r" Returns the stable lowercase label for this posting role."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Fee => "fee",
        }
    }
}

#[doc = r" One exact, asset-denominated accounting line."]
#[doc = r""]
#[doc = r" Journal identity and time belong to the containing [`JournalGroup`]. Instrument"]
#[doc = r" attribution remains on each line so transfers can retain both wallet origins."]
#[doc = r" The caller supplies the posting role explicitly; the ledger does not infer it from"]
#[doc = r" the account, and tax treatment remains outside this crate."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posting {
    line_id: LineId,
    account_id: AccountId,
    instrument: Instrument,
    asset_id: AssetId,
    side: EntrySide,
    amount: Amount,
    role: PostingRole,
}

impl Posting {
    #[doc = r" Creates a posting from already validated identifiers and an exact amount."]
    #[must_use]
    pub const fn new(
        line_id: LineId,
        account_id: AccountId,
        instrument: Instrument,
        asset_id: AssetId,
        side: EntrySide,
        amount: Amount,
        role: PostingRole,
    ) -> Self {
        Self {
            line_id,
            account_id,
            instrument,
            asset_id,
            side,
            amount,
            role,
        }
    }

    #[doc = r" Returns the identifier unique within the containing journal."]
    #[must_use]
    pub const fn line_id(&self) -> &LineId {
        &self.line_id
    }

    #[doc = r" Returns the chart-of-accounts destination for this line."]
    #[must_use]
    pub const fn account_id(&self) -> AccountId {
        self.account_id
    }

    #[doc = r" Returns the instrument this line moves."]
    #[must_use]
    pub const fn instrument(&self) -> Instrument {
        self.instrument
    }

    #[doc = r" Returns the connection that owns this line's instrument."]
    #[must_use]
    pub const fn connection_id(&self) -> ConnectionId {
        self.instrument.connection_id()
    }

    #[doc = r" Returns the asset in which this line is denominated."]
    #[must_use]
    pub const fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    #[doc = r" Returns the accounting side of this line."]
    #[must_use]
    pub const fn side(&self) -> EntrySide {
        self.side
    }

    #[doc = r" Returns the exact nonnegative magnitude of this line."]
    #[must_use]
    pub const fn amount(&self) -> Amount {
        self.amount
    }

    #[doc = r" Returns the caller-supplied fee-recognition role."]
    #[must_use]
    pub const fn role(&self) -> PostingRole {
        self.role
    }
}

#[doc = r" Exact debit and credit totals for one asset in a journal group."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetTotals {
    asset_id: AssetId,
    debits: Amount,
    credits: Amount,
}

impl AssetTotals {
    #[doc = r" Returns the asset represented by these totals."]
    #[must_use]
    pub const fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    #[doc = r" Returns the checked sum of debit lines for the asset."]
    #[must_use]
    pub const fn debits(&self) -> Amount {
        self.debits
    }

    #[doc = r" Returns the checked sum of credit lines for the asset."]
    #[must_use]
    pub const fn credits(&self) -> Amount {
        self.credits
    }
}

#[doc = r" A journal whose posting lines balance exactly for every asset."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalGroup {
    id: JournalId,
    timestamp: Timestamp,
    postings: Vec<Posting>,
    totals: Vec<AssetTotals>,
}

impl JournalGroup {
    #[doc = r" Validates and canonicalizes all postings for one journal."]
    #[doc = r""]
    #[doc = r" Lines are stored in ascending [`LineId`] order and totals in ascending"]
    #[doc = r" [`AssetId`] order. Each asset must use one precision and balance independently;"]
    #[doc = r" no exchange-rate or cross-asset balancing exception is applied. Zero amounts"]
    #[doc = r" are valid. Validation requires `O(n log n)` comparisons and `O(n)` auxiliary"]
    #[doc = r" memory; comparison cost also depends on line-ID length. Callers already own"]
    #[doc = r" the materialized lines and must enforce workflow-specific resource limits"]
    #[doc = r" at ingestion before allocating untrusted inputs or constructing a group."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`JournalError`] when the group is empty, line identifiers repeat, an"]
    #[doc = r" asset uses inconsistent precision, an exact total overflows, or any asset's"]
    #[doc = r" debit and credit totals differ."]
    pub fn try_new(
        id: JournalId,
        timestamp: Timestamp,
        mut postings: Vec<Posting>,
    ) -> Result<Self, JournalError> {
        if postings.is_empty() {
            return Err(JournalError::EmptyGroup);
        }

        postings.sort_by(|left, right| left.line_id.cmp(&right.line_id));
        validate_unique_lines(&postings)?;
        let totals = calculate_totals(&postings)?;

        Ok(Self {
            id,
            timestamp,
            postings,
            totals,
        })
    }

    #[doc = r" Returns the opaque identifier shared by all posting lines."]
    #[must_use]
    pub const fn id(&self) -> &JournalId {
        &self.id
    }

    #[doc = r" Returns the explicit journal timestamp."]
    #[must_use]
    pub const fn timestamp(&self) -> Timestamp {
        self.timestamp
    }

    #[doc = r" The same journal with each posting's instrument replaced by `place(instrument)`."]
    #[doc = r""]
    #[doc = r" Instruments take no part in the balancing invariants, so the group stays valid."]
    #[must_use]
    pub fn map_instruments(mut self, place: impl Fn(Instrument) -> Instrument) -> Self {
        for posting in &mut self.postings {
            posting.instrument = place(posting.instrument);
        }
        self
    }

    #[doc = r" Returns posting lines in canonical ascending [`LineId`] order."]
    #[must_use]
    pub fn postings(&self) -> &[Posting] {
        &self.postings
    }

    #[doc = r" Returns checked, balanced totals in ascending [`AssetId`] order."]
    #[must_use]
    pub fn totals(&self) -> &[AssetTotals] {
        &self.totals
    }
}

#[doc = r" Sorts journal groups by timestamp and then by journal identifier."]
#[doc = r""]
#[doc = r" Duplicate journal identifiers are rejected even when their timestamps differ. The input"]
#[doc = r" slice remains unchanged on error. The operation uses `O(n log n)` comparisons"]
#[doc = r" and `O(n)` auxiliary memory to validate duplicate identifiers before sorting;"]
#[doc = r" comparison cost also depends on journal-ID length. Callers own the already-materialized"]
#[doc = r" batch and must enforce workflow-specific resource limits at ingestion."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`JournalError::DuplicateJournal`] for the lowest duplicate journal identifier."]
pub fn sort_groups(groups: &mut [JournalGroup]) -> Result<(), JournalError> {
    let duplicate = {
        let mut ids: Vec<&JournalId> = groups.iter().map(|group| &group.id).collect();
        ids.sort();
        ids.windows(2).find_map(|pair| {
            let first = pair.first()?;
            let second = pair.get(1)?;
            (first == second).then(|| (*first).clone())
        })
    };
    if let Some(id) = duplicate {
        return Err(JournalError::DuplicateJournal(id));
    }

    groups.sort_by(|left, right| {
        left.timestamp
            .cmp(&right.timestamp)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(())
}


mod validation;
use validation::{calculate_totals, validate_unique_lines};

pub use validation::JournalError;
