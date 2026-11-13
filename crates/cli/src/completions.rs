#![doc = "Generates shell completion scripts from the current Clap command tree."]

use crate::{args::Cli, storage::CliResult};
use clap::CommandFactory as _;

pub(crate) fn run(shell: clap_complete::Shell) -> CliResult<String> {
    let mut bytes = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), "clams-cli", &mut bytes);
    Ok(String::from_utf8(bytes)?)
}
