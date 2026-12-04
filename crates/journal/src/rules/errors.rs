#![doc = "Errors for invalid account rule configuration."]
use super::{AccountRole, ActivityKind, ConnectionId, Error, JournalId, LineId};

#[doc = r" A failure to construct or resolve account rules."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum RulesError {
    #[doc = r" Too many wallets were supplied."]
    #[error("account rules contain {actual} wallets; maximum is {maximum}")]
    TooManyWallets {
        #[doc = r" Actual wallet count."]
        actual: usize,
        #[doc = r" Maximum accepted wallet count."]
        maximum: usize,
    },
    #[doc = r" Too many rules were supplied."]
    #[error("account rules contain {actual} rules; maximum is {maximum}")]
    TooManyRules {
        #[doc = r" Actual rule count."]
        actual: usize,
        #[doc = r" Maximum accepted rule count."]
        maximum: usize,
    },
    #[doc = r" Too many wallet-wide mappings were supplied."]
    #[error("account rules contain {actual} wallet mappings; maximum is {maximum}")]
    TooManyWalletRules {
        #[doc = r" Actual wallet mapping count."]
        actual: usize,
        #[doc = r" Maximum accepted wallet mapping count."]
        maximum: usize,
    },
    #[doc = r" Too many stable journal or line overrides were supplied."]
    #[error("account rules contain {actual} journal overrides; maximum is {maximum}")]
    TooManyOverrides {
        #[doc = r" Actual override count."]
        actual: usize,
        #[doc = r" Maximum accepted override count."]
        maximum: usize,
    },
    #[doc = r" A wallet occurs more than once while materializing defaults."]
    #[error("duplicate wallet account mapping for {wallet}")]
    DuplicateWallet {
        #[doc = r" Duplicated wallet identifier."]
        wallet: ConnectionId,
    },
    #[doc = r" A known wallet occurs more than once."]
    #[error("duplicate known wallet {wallet}")]
    DuplicateKnownWallet {
        #[doc = r" Duplicated wallet identifier."]
        wallet: ConnectionId,
    },
    #[doc = r" More than one rule has the same activity and wallet selector."]
    #[error("duplicate {activity} account rule for wallet selector {}", selector_label(.wallet.as_ref()))]
    DuplicateRule {
        #[doc = r" Duplicated activity selector."]
        activity: ActivityKind,
        #[doc = r" Duplicated wallet selector; `None` denotes a global rule."]
        wallet: Option<ConnectionId>,
    },
    #[doc = r" More than one wallet-wide record has the same wallet selector."]
    #[error("duplicate wallet-wide account rule for {wallet}")]
    DuplicateWalletRule {
        #[doc = r" Duplicated wallet selector."]
        wallet: ConnectionId,
    },
    #[doc = r" Combined wallet-wide records both supply the same role."]
    #[error("duplicate {} wallet-wide mapping for {wallet}", .role.as_str())]
    DuplicateWalletRole {
        #[doc = r" Duplicated wallet selector."]
        wallet: ConnectionId,
        #[doc = r" Duplicated account role."]
        role: AccountRole,
    },
    #[doc = r" More than one override has the same journal and optional line selector."]
    #[error("duplicate account override for journal {journal_id} and line {}", selector_label(.line_id.as_ref()))]
    DuplicateOverride {
        #[doc = r" Duplicated journal selector."]
        journal_id: JournalId,
        #[doc = r" Duplicated optional line selector."]
        line_id: Option<LineId>,
    },
    #[doc = r" A wallet-specific rule references an unknown wallet."]
    #[error("{activity} account rule references unknown wallet {wallet}")]
    RuleForUnknownWallet {
        #[doc = r" Activity selected by the invalid rule."]
        activity: ActivityKind,
        #[doc = r" Unconfigured wallet identifier."]
        wallet: ConnectionId,
    },
    #[doc = r" A wallet-wide mapping references an unknown wallet."]
    #[error("wallet-wide account rule references unknown wallet {wallet}")]
    WalletRuleForUnknownWallet {
        #[doc = r" Unconfigured wallet identifier."]
        wallet: ConnectionId,
    },
    #[doc = r" A rule does not supply any account field."]
    #[error("{activity} account rule for wallet selector {} has no mappings", selector_label(.wallet.as_ref()))]
    EmptyRule {
        #[doc = r" Activity selected by the empty rule."]
        activity: ActivityKind,
        #[doc = r" Wallet selector; `None` denotes a global rule."]
        wallet: Option<ConnectionId>,
    },
    #[doc = r" A wallet-wide record does not supply any account field."]
    #[error("wallet-wide account rule for {wallet} has no mappings")]
    EmptyWalletRule {
        #[doc = r" Wallet selected by the empty record."]
        wallet: ConnectionId,
    },
    #[doc = r" A journal or line override does not supply any account field."]
    #[error("account override for journal {journal_id} and line {} has no mappings", selector_label(.line_id.as_ref()))]
    EmptyOverride {
        #[doc = r" Journal selected by the empty override."]
        journal_id: JournalId,
        #[doc = r" Optional line selected by the empty override."]
        line_id: Option<LineId>,
    },
    #[doc = r" A generated wallet mapping omits the domain asset role it requires."]
    #[error("wallet {wallet} has no account for required role {}", .role.as_str())]
    MissingWalletAccount {
        #[doc = r" Wallet lacking the required mapping."]
        wallet: ConnectionId,
        #[doc = r" Required domain role."]
        role: AccountRole,
    },
    #[doc = r" An activity without an external counterparty configured that role."]
    #[error("counterparty account is not applicable to {activity} activity")]
    CounterpartyNotApplicable {
        #[doc = r" Activity for which the counterparty role is invalid."]
        activity: ActivityKind,
    },
    #[doc = r" An activity other than a Lightning receipt configured an overpayment mapping."]
    #[error("overpayment account is not applicable to {activity} activity")]
    OverpaymentNotApplicable {
        #[doc = r" Activity for which the overpayment role is invalid."]
        activity: ActivityKind,
    },
    #[doc = r" An account role was requested or configured for an incompatible activity."]
    #[error("{} account is not applicable to {activity} activity", .role.as_str())]
    RoleNotApplicable {
        #[doc = r" Activity for which the role is invalid."]
        activity: ActivityKind,
        #[doc = r" Inapplicable role."]
        role: AccountRole,
    },
    #[doc = r" Resolution requested a wallet outside the known ownership scope."]
    #[error("unknown wallet {wallet}")]
    UnknownWallet {
        #[doc = r" Unknown wallet identifier."]
        wallet: ConnectionId,
    },
    #[doc = r" Neither configuration layer supplies a required account role."]
    #[error("no {} account mapping for {activity} activity and wallet {wallet}", .role.as_str())]
    MissingMapping {
        #[doc = r" Activity being resolved."]
        activity: ActivityKind,
        #[doc = r" Wallet being resolved."]
        wallet: ConnectionId,
        #[doc = r" Posting role being resolved."]
        role: AccountRole,
    },
}

fn selector_label<T: std::fmt::Display>(selector: Option<&T>) -> String {
    selector.map_or_else(|| "any".to_owned(), ToString::to_string)
}
