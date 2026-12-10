#![doc = "Descriptions and examples for concise and full root command help."]

pub(crate) const ABOUT: &str =
    "Local accounting for Bitcoin and Lightning wallets. Docs: https://github.com/clams-tech/clams";

pub(crate) const SHORT_AFTER_HELP: &str = "\
Examples:
  clams status
  clams setup
  clams onchain add --kind electrum --label \"Bitcoin source\" --url tcp://127.0.0.1:50301
  clams report balance-sheet

Run `clams --help` for full workflow notes, global options, environment variables and exit codes.
Use `clams config COMMAND` for input fields and `clams spec COMMAND` for machine-readable flags.
Documentation: https://github.com/clams-tech/clams
Issues: https://github.com/clams-tech/clams/issues";

pub(crate) const LONG_AFTER_HELP: &str = "\
Examples:
  clams status
  clams setup
  clams chart get \"Assets\"
  clams onchain add --help
  clams report balance-sheet --help

Verbs:
  add            create a new record
  update         change supplied fields of an existing record
  delete         remove a record
  clear          reset a setting or remove event metadata
  prune          remove orphaned metadata whose source event is gone
  retire         keep an account identity and stop using it
  unretire       return a retired account to use

Workflow notes:
  `status` summarizes book readiness, connections, journals, metadata, rates and the next command without writing.
  `setup` creates and prepares a book; `restore` creates one from a backup. Every other book command needs an existing book. New books include Bitcoin and the standard chart.
  `asset add` generates an asset UUID; `asset update` edits an existing asset; `asset delete` removes one nothing uses. A Liquid connection's first sync registers its network's L-BTC.
  `chart update` edits labels and descriptions; parent accounts cannot change. `chart retire` keeps the account identity and postings; `chart unretire` returns a retired custom subaccount.
  `metadata list/get/set/clear/prune` manages user metadata on source events (notes, tags, exclusion, manual rates, tax treatments and account remaps); copy `event_id` from `journals list` or `journals get`.
  `metadata account set/clear` remaps one journal posting line; `metadata custody set/clear` classifies a source event as third-party custody; `metadata tag list/rename/delete` manages tags across every event; `metadata bip329 import/export` transfers on-chain transaction notes as BIP-329 JSONL.
  `connection policy set` replaces a connection's whole policy; an empty `{}` file clears it.

Discovery:
  `clams help COMMAND` explains a command. Use `clams config COMMAND` for input fields and onboarding steps, `clams config guide` for optional book customizations, or `clams spec COMMAND` for machine-readable flags and help. Add `-h` for concise help or `--help` for full details.
  Issues: https://github.com/clams-tech/clams/issues

Global options work before or after nested commands. --version and -V work at every depth.

Book selection:
  --root DIR overrides CLAMS_ROOT, then CLAMS_HOME/data, then $HOME/.clams/data ($USERPROFILE/.clams/data on Windows),
  then ./.clams/data.
  restore rejects --root and takes <BACKUP_FILE> <DEST_DIR> as positional arguments.

Output:
  --json and --plain are mutually exclusive. JSON is always compact.
  --plain prints tables as tab-separated columns without surrounding prose.
  Records, receipts and reports print key<TAB>value lines
  of their JSON fields: nested keys are dotted, array elements use their
  index (networks.0.status), empty arrays and objects print [] and {}, and null is unset.
  JSON results go to stdout; errors go to stderr with schema clams.error.v1, code, error and caused_by fields, plus next_command (an actionable recovery command when known), help (the invoked command's --help) and field (for input validation errors).
  Each JSON result names its versioned format in schema, such as clams.asset-add.v1.
  Paged JSON returns collection arrays in items and next (null on the last page); pass next unchanged as --cursor. Human pages end
  with the exact --cursor argument. Writes report status applied or unchanged; --dry-run (-n)
  writes nothing and reports status=dry_run, dry_run=true and would_change.
  Commands that remove data (delete, clear, prune, metadata tag rename, --clear-* flags) ask you to
  type yes at an interactive terminal; scripts, non-terminal stdin and --json require --yes (-y).
  Declining or unavailable confirmation leaves the book unchanged and exits 1.
  CSV stdout reports keep CSV on stdout and their receipt on stderr. Help and version remain text.
  JSON is never paged. Human output uses PAGER, or less -FIRX, when it exceeds LINES (default 24).
  --quiet (-q) disables notices and paging; results and errors remain visible.

Environment:
  CLAMS_HOME overrides $HOME/.clams ($USERPROFILE/.clams on Windows) for plugins, logs and default data.
  CLAMS_PLUGIN_REGISTRY overrides the registry URL and CLAMS_PLUGIN_REGISTRY_KEY overrides its minisign public key.
  CLAMS_RELEASE_URL overrides the Clams release URL and CLAMS_RELEASE_KEY overrides its minisign public key.
  NO_COLOR or TERM=dumb disables application error color and takes precedence over FORCE_COLOR.
  Otherwise FORCE_COLOR enables color, or color follows the stderr terminal.
  COLUMNS, or else the stdout terminal's width, sets the table width; wider tables wrap their
  text columns. Only --plain prints tab-separated columns.
  A nonempty CLAMS_DEBUG permits progress notices outside a terminal unless --quiet or --json is set.
  Every command appends redacted log lines to CLAMS_HOME/logs (default $HOME/.clams/logs); the 14 newest daily files are
  kept. CLAMS_LOG=debug|info|warn|error sets the level (default info) and any other value is
  rejected before the command runs. --verbose (-v) also prints the lines to stderr, except with --json.

Exit codes:
  0 success, bare invocation help, or requested help/version; 1 runtime failure; 2 invalid or missing arguments,
  or an unsupported CLAMS_LOG value.
  130 interrupted by Ctrl-C: connection sync stops at the next safe boundary on the first
  interrupt and exits on the second; every other command exits on the first.
  74 failure to write diagnostic output.";
