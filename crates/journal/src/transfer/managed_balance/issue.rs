#![doc = "What planning one managed-balance activity produces: its journal or owner, and the accounting unknowns it raises."]

use clams_ledger::{JournalId, LineId};

use super::ManagedAccountKind;
use crate::JournalPlan;

#[doc = r" An accounting unknown the accountant must resolve for one activity."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManagedBalanceIssue {
    #[doc = r" A leg the connector could not classify posted as an unknown counterparty."]
    UnclassifiedLeg {
        #[doc = r" The leg's identifier."]
        leg: String,
        #[doc = r" The source's own kind for the leg, when it reports one."]
        source_kind: Option<String>,
    },
    #[doc = r" A managed-account leg names an account the connection has not reported."]
    UnknownAccount {
        #[doc = r" The provider's account identifier."]
        provider_key: String,
        #[doc = r" The kind the leg names."]
        kind: ManagedAccountKind,
    },
    #[doc = r" A provider account is known as a deposit and a credit account, or as the other kind."]
    AccountKindConflict {
        #[doc = r" The provider's account identifier."]
        provider_key: String,
    },
    #[doc = r" No other activity carries this transfer's link key, asset and amount."]
    TransferUnmatched {
        #[doc = r" The link key."]
        link_key: String,
    },
    #[doc = r" More than two activities carry this transfer's link key, asset and amount."]
    TransferAmbiguous {
        #[doc = r" The link key."]
        link_key: String,
        #[doc = r" How many activities carry it."]
        activities: usize,
    },
    #[doc = r" Both activities with this link key move their clearing in the same direction."]
    TransferDirectionConflict {
        #[doc = r" The link key."]
        link_key: String,
    },
}

#[doc = r" A planned managed-balance journal and the source category of each of its lines."]
#[doc = r""]
#[doc = r" Categories do not choose accounts: income, expenses and fees map through the"]
#[doc = r" managed rules, and a line override or connection policy retargets them."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedBalanceJournal {
    pub(super) plan: JournalPlan,
    pub(super) categories: Vec<(LineId, String)>,
}

impl ManagedBalanceJournal {
    #[doc = r" Returns the account-independent journal plan."]
    #[must_use]
    pub const fn plan(&self) -> &JournalPlan {
        &self.plan
    }

    #[doc = r" Returns the source category of each categorized line, in line order."]
    #[must_use]
    pub fn categories(&self) -> &[(LineId, String)] {
        &self.categories
    }
}

#[doc = r" Where one activity's legs are journaled."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedBalancePosting {
    #[doc = r" The activity owns this journal: its own legs, and its transfer counterpart's when paired."]
    Journal(ManagedBalanceJournal),
    #[doc = r" A proven transfer counterpart owns the journal with this identity."]
    PairedInto(JournalId),
    #[doc = r" The activity cannot be journaled until its account issue is resolved."]
    Unposted,
}

#[doc = r" The result of planning one activity of a batch."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedBalanceOutcome {
    #[doc = r" Where the activity's legs are journaled."]
    pub posting: ManagedBalancePosting,
    #[doc = r" The accounting unknowns the activity raises, in a stable order."]
    pub issues: Vec<ManagedBalanceIssue>,
}
