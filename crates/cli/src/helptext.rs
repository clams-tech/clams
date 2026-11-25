#![doc = "Descriptions and examples for concise and full root command help."]

pub(crate) const ABOUT: &str =
    "Local accounting for Bitcoin and Lightning wallets. Docs: https://github.com/clams-tech/clams";

pub(crate) const BEFORE_HELP: &str = "\
Examples:
  clams-cli setup
  clams-cli chart account get --account \"Assets\"
  clams-cli onchain add --help
  clams-cli report balance-sheet --help

Verbs:
  add            create a new record
  update         change supplied fields of an existing record
  delete         remove a record
  retire         keep an account identity and stop using it
  unretire       return a retired account to use

`asset add` generates an asset UUID; `asset update` edits an existing asset; `asset delete`
removes one nothing uses.
`asset list` and `asset get` inspect the catalogue. Bitcoin is registered automatically, and
a Liquid connection's first sync registers its network's L-BTC.
`setup` creates and prepares a book; `restore` creates one from a backup. Every command that
reads or writes a book needs one. New books include the standard chart.
`chart account update` edits labels and descriptions; parent accounts cannot change.
`chart account retire` keeps the account identity and its postings; `chart account unretire`
returns a retired custom subaccount.
`event tag/note/exclude/include/rate` edits one source event, shared by all its journals;
copy its event_id from `journals list` or `journals get`.
`tag rename/delete` edits a tag on every event; `tag list/get/orphans` inspects them.
`connection policy set` replaces a connection's whole policy; an empty `{}` file clears it.

`clams-cli help` explains a command. Use `clams-cli config COMMAND` for input fields and editable examples or `clams-cli spec COMMAND` for machine-readable flags and help. Add `--help` to a command for its options and examples.
Issues: https://github.com/clams-tech/clams/issues
";

pub(crate) const CONCISE: &str = "\
clams-cli — local accounting for Bitcoin and Lightning wallets

Examples:
  clams-cli setup
  clams-cli onchain add --kind electrum --label \"Bitcoin source\" --url tcp://127.0.0.1:50301
  clams-cli report balance-sheet

Run `clams-cli --help` for the full command list.
Documentation: https://github.com/clams-tech/clams
Issues: https://github.com/clams-tech/clams/issues
";

pub(crate) const GLOBAL_OPTIONS: &str = "\
Global options work before or after nested commands. --version and -V work at every depth.

Book selection:
  --root DIR overrides CLAMS_ROOT, then $HOME/.clams/data ($USERPROFILE/.clams/data on Windows),
  then ./.clams/data.
  restore rejects --root and uses --destination for the new book.

Output:
  --json and --plain are mutually exclusive. JSON is always compact.
  --plain prints tables as tab-separated columns. report balance-history, portfolio-history
  and realized-gains print their sections as tab-separated tables and fields with exact amounts.
  Records, receipts and the other reports print key<TAB>value lines
  of their JSON fields: nested keys are dotted, array elements use their
  index (networks.0.status), empty arrays and objects print [] and {}, and null is unset.
  JSON results go to stdout; errors go to stderr as an object with error and caused_by fields. A hint on configuration, report or settings errors gives the recovery or help command.
  Each JSON result names its versioned format in schema, such as clams.asset-add.v1.
  Paged JSON has next (null on the last page); pass it unchanged as --cursor. Human pages end
  with the exact --cursor argument. Writes report status applied or unchanged; --dry-run
  writes nothing and reports status=dry_run, dry_run=true and would_change.
  Commands that remove data (delete, remove, clear, tag rename, --clear-* flags) ask you to
  type yes at an interactive terminal; scripts, non-terminal stdin and --json require --yes.
  Declining or unavailable confirmation leaves the book unchanged and exits 1.
  CSV stdout reports keep CSV on stdout and their receipt on stderr. Help and version remain text.
  JSON is never paged. Human output uses PAGER, or less -FIRX, when it exceeds LINES (default 24).
  --quiet disables notices and paging; results and errors remain visible.

Environment:
  NO_COLOR or TERM=dumb disables application error color and takes precedence over FORCE_COLOR.
  Otherwise FORCE_COLOR enables color, or color follows the stderr terminal.
  COLUMNS, or else the stdout terminal's width, sets the table width; wider tables wrap their
  text columns. Only --plain prints tab-separated columns.
  A nonempty DEBUG permits progress notices outside a terminal unless --quiet is set.
  Every command appends redacted log lines to $HOME/.clams/logs; the 14 newest daily files are
  kept. CLAMS_LOG=debug|info|warn|error sets the level (default info) and any other value is
  rejected before the command runs. --verbose also prints the lines to stderr, except with --json.

Exit codes:
  0 success or requested help/version; 1 runtime failure; 2 invalid or missing arguments,
  or an unsupported CLAMS_LOG value.
  130 interrupted by Ctrl-C: connection sync stops at the next safe boundary on the first
  interrupt and exits on the second; every other command exits on the first.
  74 failure to write diagnostic output.
";
