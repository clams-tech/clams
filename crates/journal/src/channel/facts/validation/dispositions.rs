#![doc = "Role dispositions that align channel facts with transaction inputs and outputs."]
use super::{
    ClaimAccounting, ClaimKind, ConnectionId, InputDisposition, InputRole, LifecycleFactsError,
    OutputDisposition, OutputRole, Ownership, PurposePolicy, SettlementLinkId, input_purpose,
    node_wallet_input_wallet_purpose, node_wallet_output_wallet_purpose, output_purpose,
    validate_claim_accounting,
};
use crate::bitcoin::{InputFact, OutputFact};

#[doc = r" Role claims retained for one transaction input or output, checked against its fact."]
pub(super) trait RoleDisposition {
    type Fact;
    const IS_OUTPUT: bool;
    fn count_error(expected: usize, actual: usize) -> LifecycleFactsError;
    fn alignment_error(&self, fact: &Self::Fact) -> Option<LifecycleFactsError>;
    fn location(fact: &Self::Fact) -> String;
    fn claim(&self) -> Option<(ClaimKind, Option<&SettlementLinkId>, ClaimAccounting)>;
    fn purpose_matches(&self, fact: &Self::Fact, policy: PurposePolicy) -> bool;
    fn ownership_error(&self, fact: &Self::Fact, location: String) -> Option<LifecycleFactsError>;

    fn validate(
        &self,
        fact: &Self::Fact,
        policy: PurposePolicy,
    ) -> Result<(), LifecycleFactsError> {
        if let Some(error) = self.alignment_error(fact) {
            return Err(error);
        }
        let location = Self::location(fact);
        if let Some((kind, settlement_link, accounting)) = self.claim() {
            validate_claim_accounting(
                kind,
                settlement_link,
                accounting,
                Self::IS_OUTPUT,
                &location,
            )?;
        }
        if !self.purpose_matches(fact, policy) {
            return Err(LifecycleFactsError::PurposeMismatch { location });
        }
        self.ownership_error(fact, location).map_or(Ok(()), Err)
    }
}

pub(super) fn validate_dispositions<D: RoleDisposition>(
    facts: &[D::Fact],
    dispositions: &[D],
    policy: PurposePolicy,
) -> Result<(), LifecycleFactsError> {
    if dispositions.len() != facts.len() {
        return Err(D::count_error(facts.len(), dispositions.len()));
    }
    facts
        .iter()
        .zip(dispositions)
        .try_for_each(|(fact, disposition)| disposition.validate(fact, policy))
}

impl RoleDisposition for InputDisposition {
    type Fact = InputFact;
    const IS_OUTPUT: bool = false;

    fn count_error(expected: usize, actual: usize) -> LifecycleFactsError {
        LifecycleFactsError::InputDispositionCount { expected, actual }
    }

    fn alignment_error(&self, fact: &InputFact) -> Option<LifecycleFactsError> {
        (fact.previous_output() != self.previous_output).then_some(
            LifecycleFactsError::InputDispositionMismatch {
                expected: fact.previous_output(),
                actual: self.previous_output,
            },
        )
    }

    fn location(fact: &InputFact) -> String {
        format!("input {}", fact.previous_output())
    }

    fn claim(&self) -> Option<(ClaimKind, Option<&SettlementLinkId>, ClaimAccounting)> {
        match &self.role {
            InputRole::Claim {
                kind,
                settlement_link,
                accounting,
                ..
            } => Some((*kind, settlement_link.as_ref(), *accounting)),
            InputRole::Wallet(_)
            | InputRole::Funding(_)
            | InputRole::Penalty { .. }
            | InputRole::External
            | InputRole::Unknown => None,
        }
    }

    fn purpose_matches(&self, fact: &InputFact, policy: PurposePolicy) -> bool {
        fact.purpose() == input_purpose(&self.role)
            || node_wallet_input_wallet_purpose(
                fact.purpose(),
                fact.amount_sats().is_some(),
                fact.ownership(),
                &self.role,
                policy,
            )
    }

    fn ownership_error(&self, fact: &InputFact, location: String) -> Option<LifecycleFactsError> {
        let (wallet, external) = match &self.role {
            InputRole::Wallet(wallet) => (Some(*wallet), false),
            InputRole::External => (None, true),
            InputRole::Funding(_)
            | InputRole::Claim { .. }
            | InputRole::Penalty { .. }
            | InputRole::Unknown => (None, false),
        };
        ownership_error(wallet, external, fact.ownership(), location)
    }
}

impl RoleDisposition for OutputDisposition {
    type Fact = OutputFact;
    const IS_OUTPUT: bool = true;

    fn count_error(expected: usize, actual: usize) -> LifecycleFactsError {
        LifecycleFactsError::OutputDispositionCount { expected, actual }
    }

    fn alignment_error(&self, fact: &OutputFact) -> Option<LifecycleFactsError> {
        (fact.vout() != self.vout).then_some(LifecycleFactsError::OutputDispositionMismatch {
            expected: fact.vout(),
            actual: self.vout,
        })
    }

    fn location(fact: &OutputFact) -> String {
        format!("output {}", fact.vout())
    }

    fn claim(&self) -> Option<(ClaimKind, Option<&SettlementLinkId>, ClaimAccounting)> {
        match &self.role {
            OutputRole::Claim {
                kind,
                settlement_link,
                accounting,
                ..
            } => Some((*kind, settlement_link.as_ref(), *accounting)),
            OutputRole::Wallet(_)
            | OutputRole::Funding(_)
            | OutputRole::External
            | OutputRole::Unspendable
            | OutputRole::Unknown => None,
        }
    }

    fn purpose_matches(&self, fact: &OutputFact, policy: PurposePolicy) -> bool {
        fact.purpose() == output_purpose(&self.role)
            || node_wallet_output_wallet_purpose(
                fact.purpose(),
                fact.amount_sats(),
                fact.ownership(),
                &self.role,
                policy,
            )
    }

    fn ownership_error(&self, fact: &OutputFact, location: String) -> Option<LifecycleFactsError> {
        let (wallet, external) = match &self.role {
            OutputRole::Wallet(wallet) => (Some(*wallet), false),
            OutputRole::External => (None, true),
            OutputRole::Funding(_)
            | OutputRole::Claim { .. }
            | OutputRole::Unspendable
            | OutputRole::Unknown => (None, false),
        };
        ownership_error(wallet, external, fact.ownership(), location)
    }
}

fn ownership_error(
    role_wallet: Option<ConnectionId>,
    external: bool,
    ownership: Ownership,
    location: String,
) -> Option<LifecycleFactsError> {
    match role_wallet {
        Some(role_wallet) if ownership != Ownership::Owned(role_wallet) => {
            Some(LifecycleFactsError::WalletOwnershipMismatch {
                location,
                role_wallet,
            })
        }
        _ if external && matches!(ownership, Ownership::Owned(_)) => {
            Some(LifecycleFactsError::ExternalOwnershipMismatch { location })
        }
        _ => None,
    }
}
