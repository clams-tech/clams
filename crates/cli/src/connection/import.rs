#![doc = r" Dispatch of statement imports."]

use clams_engine::PhoenixStatementProducer;

use super::{custom, phoenix, river};
use crate::{
    args::connection::ImportCommand,
    storage::{CliResult, Output},
};

pub(super) fn run(command: ImportCommand) -> CliResult<Output> {
    match command {
        ImportCommand::Custom(args) => custom::import(&args),
        ImportCommand::River(args) => river::import(&args),
        ImportCommand::Phoenix(args) => phoenix::import(PhoenixStatementProducer::Phoenix, &args),
        ImportCommand::Phoenixd(args) => phoenix::import(PhoenixStatementProducer::Phoenixd, &args),
    }
}
