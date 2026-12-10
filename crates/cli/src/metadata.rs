#![doc = "Inspects, sets, clears and prunes user-authored event metadata, account remaps and tags."]

mod account;
mod bip329;
mod bulk;
mod cursor;
mod custody;
mod edit;
mod list;
mod present;
mod prune;
pub(crate) mod resolve;
mod tag;

pub(crate) use present::{custody_text, metadata_json, tax_treatment_text};

use crate::args::metadata::MetadataCommand;
use crate::storage::{CliResult, Output};

pub(crate) fn run(command: MetadataCommand) -> CliResult<Output> {
    match command {
        MetadataCommand::List(args) => list::list(&args),
        MetadataCommand::Get(args) => list::get(&args),
        MetadataCommand::Set(args) => edit::set(&args),
        MetadataCommand::Clear(args) => edit::clear(&args),
        MetadataCommand::Prune(args) => prune::run(&args),
        MetadataCommand::Account(args) => account::run(args.command),
        MetadataCommand::Custody(args) => custody::run(args.command),
        MetadataCommand::Tag(args) => tag::run(args.command),
        MetadataCommand::Bip329(args) => bip329::run(args.command),
    }
}
