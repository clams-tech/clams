#![doc = "The flags and help sentence shared by every command that removes data."]

use super::Args;

#[doc = "The one sentence every removal command's help ends with."]
pub(crate) const CONFIRMATION: &str = "This removal asks you to type yes at an interactive terminal and requires --yes in scripts, without a terminal on stdin or with --json; --dry-run (also allowed with --yes) never prompts or writes and reports status=dry_run, and declining, end of input or unavailable confirmation leaves the book unchanged and exits 1.";

#[doc = "Appends the shared confirmation sentence to a removal command's own help."]
pub(crate) fn help(specific: &str) -> String {
    format!("{specific}\n\n{CONFIRMATION}")
}

#[doc = "Whether a removal only previews, and whether the user confirmed it in advance."]
#[derive(Args, Clone, Copy)]
pub(crate) struct RemovalArgs {
    #[doc = "Validate the change and report it without prompting or writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    #[doc = "Confirm the removal without prompting; required in scripts, without a terminal on stdin and with --json."]
    #[arg(short, long)]
    pub yes: bool,
}

#[doc = "Whether a confirmed write only previews, and whether the user confirmed it in advance."]
#[derive(Args, Clone, Copy)]
pub(crate) struct ConfirmArgs {
    #[doc = "Validate the change and report it without prompting or writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    #[doc = "Confirm the action without prompting; required in scripts, without a terminal on stdin and with --json."]
    #[arg(short, long)]
    pub yes: bool,
}

impl From<ConfirmArgs> for RemovalArgs {
    fn from(confirm: ConfirmArgs) -> Self {
        Self {
            dry_run: confirm.dry_run,
            yes: confirm.yes,
        }
    }
}
