#![doc = "Classifies every leaf CLI command's effect, book access, network usage and secret arguments."]

#[doc = "Primary state effect of executing a leaf command."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommandEffect {
    #[doc = "Reads local state or prints static information without mutating book, plugins or files."]
    ReadOnly,
    #[doc = "Creates or modifies persisted book state under the selected data root."]
    MutatesBook,
    #[doc = "Installs, updates, removes or stores licenses for machine-level plugins."]
    MutatesPlugins,
    #[doc = "Writes exported artifacts, reports or backups to an explicit destination file or directory."]
    WritesFile,
}

impl CommandEffect {
    #[doc = "Stable JSON string representation of this command effect."]
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::MutatesBook => "mutates_book",
            Self::MutatesPlugins => "mutates_plugins",
            Self::WritesFile => "writes_file",
        }
    }
}

#[doc = "Whether a leaf command opens, creates or ignores a Clams book."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BookAccess {
    #[doc = "Does not open or create a book."]
    None,
    #[doc = "Inspects the selected book when present and succeeds when none exists."]
    Optional,
    #[doc = "Creates a new book at the target root or destination."]
    Creates,
    #[doc = "Requires an existing initialized book and fails if missing."]
    Required,
}

impl BookAccess {
    #[doc = "Stable JSON string representation of this book access level."]
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Optional => "optional",
            Self::Creates => "creates",
            Self::Required => "required",
        }
    }
}

#[doc = "Whether a leaf command contacts remote services over the network."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NetworkAccess {
    #[doc = "Never performs network I/O."]
    Offline,
    #[doc = "Contacts remote providers, registries or license servers."]
    Network,
    #[doc = "Runs offline unless specific options or installed state request network I/O."]
    Conditional,
}

impl NetworkAccess {
    #[doc = "Stable JSON string representation of this network profile."]
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Network => "network",
            Self::Conditional => "conditional",
        }
    }
}

#[doc = "Declared effect, book access and network profile of one leaf command."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CommandSafety {
    pub effect: CommandEffect,
    pub book: BookAccess,
    pub network: NetworkAccess,
}

impl CommandSafety {
    const fn new(effect: CommandEffect, book: BookAccess, network: NetworkAccess) -> Self {
        Self {
            effect,
            book,
            network,
        }
    }
}

pub(super) const GROUPS: &[(CommandSafety, &[&str])] = &[
    (
        CommandSafety::new(
            CommandEffect::ReadOnly,
            BookAccess::None,
            NetworkAccess::Offline,
        ),
        &[
            "config",
            "completions",
            "spec",
            "plugin list",
            "plugin get",
            "plugin license status",
            "logs path",
            "logs show",
        ],
    ),
    (
        CommandSafety::new(
            CommandEffect::ReadOnly,
            BookAccess::Optional,
            NetworkAccess::Offline,
        ),
        &["status"],
    ),
    (
        CommandSafety::new(
            CommandEffect::ReadOnly,
            BookAccess::Required,
            NetworkAccess::Offline,
        ),
        &[
            "balances",
            "settings get",
            "connection records list",
            "connection records get",
            "connection list",
            "connection get",
            "connection policy get",
            "connection imports list",
            "journals transfer list",
            "journals transfer suggest",
            "journals list",
            "journals get",
            "journals issues list",
            "journals issues get",
            "onchain list",
            "onchain get",
            "rates list",
            "rates range",
            "rates get",
            "asset list",
            "asset get",
            "chart list",
            "chart get",
            "metadata list",
            "metadata get",
            "metadata tag list",
            "designation list",
            "designation cutover list",
        ],
    ),
    (
        CommandSafety::new(
            CommandEffect::MutatesBook,
            BookAccess::Creates,
            NetworkAccess::Offline,
        ),
        &["setup", "restore"],
    ),
    (
        CommandSafety::new(
            CommandEffect::MutatesBook,
            BookAccess::Required,
            NetworkAccess::Offline,
        ),
        &[
            "settings set",
            "settings clear",
            "connection update",
            "connection add core-ln",
            "connection add lnd",
            "connection add phoenixd",
            "connection add nwc",
            "connection add xpub",
            "connection add descriptor",
            "connection add address",
            "connection add liquid-descriptor",
            "connection add phoenix",
            "connection add custom",
            "connection add river",
            "connection policy set",
            "connection imports delete",
            "journals transfer link",
            "journals transfer delete",
            "journals process",
            "journals issues resolve",
            "onchain delete",
            "asset add",
            "asset update",
            "asset delete",
            "chart add",
            "chart update",
            "chart retire",
            "chart unretire",
            "metadata set",
            "metadata clear",
            "metadata prune",
            "metadata account set",
            "metadata account clear",
            "metadata account remap",
            "metadata custody set",
            "metadata custody clear",
            "metadata tag rename",
            "metadata tag delete",
            "metadata bip329 import",
            "designation set",
            "designation delete",
            "designation cutover set",
            "designation cutover delete",
        ],
    ),
    (
        CommandSafety::new(
            CommandEffect::MutatesBook,
            BookAccess::Required,
            NetworkAccess::Conditional,
        ),
        &[
            "connection add plugin",
            "connection authorize",
            "connection deauthorize",
            "connection delete",
            "connection import",
            "onchain add",
            "onchain update",
        ],
    ),
    (
        CommandSafety::new(
            CommandEffect::MutatesBook,
            BookAccess::Required,
            NetworkAccess::Network,
        ),
        &["connection sync", "rates sync"],
    ),
    (
        CommandSafety::new(
            CommandEffect::MutatesPlugins,
            BookAccess::None,
            NetworkAccess::Conditional,
        ),
        &["plugin install"],
    ),
    (
        CommandSafety::new(
            CommandEffect::MutatesPlugins,
            BookAccess::None,
            NetworkAccess::Network,
        ),
        &[
            "plugin update",
            "plugin license fetch",
            "plugin license login",
        ],
    ),
    (
        CommandSafety::new(
            CommandEffect::MutatesPlugins,
            BookAccess::Optional,
            NetworkAccess::Offline,
        ),
        &["plugin delete"],
    ),
    (
        CommandSafety::new(
            CommandEffect::WritesFile,
            BookAccess::Required,
            NetworkAccess::Offline,
        ),
        &[
            "backup",
            "report lightning-pnl",
            "report balance-history",
            "report portfolio-history",
            "report balance-sheet",
            "report income-statement",
            "report flows",
            "report journal-entries",
            "report holdings",
            "report realized-gains",
            "report export",
            "metadata bip329 export",
        ],
    ),
    (
        CommandSafety::new(
            CommandEffect::WritesFile,
            BookAccess::None,
            NetworkAccess::Offline,
        ),
        &["logs export"],
    ),
    (
        CommandSafety::new(
            CommandEffect::WritesFile,
            BookAccess::None,
            NetworkAccess::Network,
        ),
        &["update"],
    ),
];

const SECRET_LONG_FLAGS: &[&str] = &[
    "change-descriptor-file",
    "cookie",
    "credential-file",
    "descriptor-file",
    "key-file",
    "key-stdin",
    "lnc-pairing-file",
    "macaroon-file",
    "onchain-cookie",
    "pairing-file",
    "password-file",
    "rune-file",
    "xpub-file",
];

const SECRET_CONFIG_PATHS: &[&[&str]] = &[
    &["connection", "add", "xpub"],
    &["connection", "add", "descriptor"],
    &["connection", "add", "liquid-descriptor"],
    &["connection", "update"],
];

#[doc = "Returns the safety metadata for a leaf command path, or `None` when unclassified."]
pub(super) fn for_path(path: &[&str]) -> Option<CommandSafety> {
    GROUPS
        .iter()
        .find(|(_, paths)| {
            paths
                .iter()
                .any(|entry| entry.split(' ').eq(path.iter().copied()))
        })
        .map(|(safety, _)| *safety)
}

#[doc = "Whether the named long flag on `path` carries credentials, xpubs or wallet descriptors."]
pub(super) fn is_secret_arg(path: &[&str], arg_long: Option<&str>) -> bool {
    let Some(long) = arg_long else {
        return false;
    };
    SECRET_LONG_FLAGS.contains(&long) || (long == "config" && SECRET_CONFIG_PATHS.contains(&path))
}
