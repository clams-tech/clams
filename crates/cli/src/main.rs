#![doc = "Command-line interface for Clams."]

mod args;
extern crate serde_json;

mod asset;
mod balances;
mod book;
mod chart;
mod completions;
mod config;
mod connection;
mod designation;
mod display;
mod failure;
mod helptext;
mod interrupt;
mod journals;
mod limits;
mod logging;
mod logs;
mod metadata;
mod onchain;
mod pdf;
mod plugin;
mod presentation;
mod rates;
mod report;
mod selector;
mod settings;
mod setup;
mod spec;
mod status;
mod storage;
mod table;
mod time_input;
mod update;
mod write_status;

use std::{
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use args::{BookCommand, Cli, Command, MachineCommand};

const EXIT_CANCELLED: u8 = 130;
const EXIT_DIAGNOSTIC_LOST: u8 = 74;
const EXIT_INVALID_SETTING: u8 = 2;

struct ExecutionResult {
    exit_code: ExitCode,
    outcome: storage::CommandOutcome,
    #[doc = "Whether the failure was unexpected, so the user is told how to attach their logs."]
    report_hint: bool,
}

impl ExecutionResult {
    fn into_exit_code(self) -> ExitCode {
        self.exit_code
    }
}

struct CommandOutput {
    text: Option<String>,
    status_on_stderr: bool,
    failure: Option<Box<dyn std::error::Error>>,
    exit_code: u8,
    outcome: storage::CommandOutcome,
    report_hint: bool,
}

impl CommandOutput {
    fn successful(text: String, exit_code: u8) -> Self {
        Self {
            text: Some(text),
            status_on_stderr: false,
            failure: None,
            exit_code,
            outcome: storage::CommandOutcome::Succeeded,
            report_hint: false,
        }
    }
}

fn main() -> ExitCode {
    if std::env::args_os().len() == 1 {
        return presentation::concise_help_exit();
    }
    let (cli, command, matches) = args::parse();
    execute(cli, &command, &matches).into_exit_code()
}

fn execute(cli: Cli, command: &clap::Command, matches: &clap::ArgMatches) -> ExecutionResult {
    let _session = presentation::install(&cli, matches);
    let log = match logging::start(&cli, command, matches) {
        Ok(log) => log,
        Err(error) => return setting_error(&error),
    };
    let json = cli.output.json;
    let result = run_command(cli);
    let hinted = if result.report_hint && !json {
        presentation::notice(logging::REPORT_HINT)
    } else {
        Ok(())
    };
    if log.finish(result.outcome).is_err() || hinted.is_err() {
        return ExecutionResult {
            exit_code: ExitCode::from(EXIT_DIAGNOSTIC_LOST),
            ..result
        };
    }
    result
}

#[doc = "Reports an unsupported environment setting before the command runs and exits 2."]
fn setting_error(error: &(dyn std::error::Error + 'static)) -> ExecutionResult {
    let exit_code = if presentation::write_error(error).is_err() {
        ExitCode::from(EXIT_DIAGNOSTIC_LOST)
    } else {
        ExitCode::from(EXIT_INVALID_SETTING)
    };
    ExecutionResult {
        exit_code,
        outcome: storage::CommandOutcome::Failed,
        report_hint: false,
    }
}

fn run_command(cli: Cli) -> ExecutionResult {
    let connection_sync = is_connection_sync(&cli.command);
    let json = cli.output.json;
    let cancellation = clams_engine::CancellationToken::default();
    let notice_lost = Arc::new(AtomicBool::new(false));
    let result = match interrupt::install(connection_sync, &cancellation, &notice_lost) {
        Ok(()) => dispatch_command(cli.command, json, &cancellation),
        Err(error) => Err(error.into()),
    };
    match result {
        Ok(output) => write_command_output(&output, connection_sync, &cancellation, &notice_lost),
        Err(error) => report_command_error(&*error, connection_sync, &cancellation, &notice_lost),
    }
}

fn is_connection_sync(command: &Command) -> bool {
    matches!(
        command,
        Command::Connection(options)
            if matches!(
                &options.command,
                args::connection::ConnectionCommand::Sync(_)
            )
    )
}

fn exit_after_notice(code: u8, notice_lost: &AtomicBool) -> ExitCode {
    if matches!(code, 0 | EXIT_CANCELLED) && notice_lost.load(Ordering::SeqCst) {
        ExitCode::from(EXIT_DIAGNOSTIC_LOST)
    } else {
        ExitCode::from(code)
    }
}

fn dispatch_command(
    command: Command,
    json: bool,
    cancellation: &clams_engine::CancellationToken,
) -> storage::CliResult<CommandOutput> {
    match command {
        Command::Machine(command) => dispatch_machine(command, json, cancellation),
        Command::Status(_) => run_output(status::run(), json),
        Command::Balances(args) => rendered(balances::run(&args, json, cancellation)),
        Command::Setup(args) => run_output(setup::run(&args, json), json),
        Command::Settings(args) => run_output(settings::run(args.command), json),
        Command::Connection(options) => {
            run_output(connection::run(options.command, cancellation), json)
        }
        Command::Journals(options) => {
            presentation::set_allow_stale(options.command.allow_stale());
            run_output(journals::run(options.command), json)
        }
        Command::Onchain(options) => run_output(onchain::run(options.command), json),
        Command::Report(options) => {
            presentation::set_allow_stale(options.command.allow_stale());
            rendered(report::run(options.command, json, cancellation))
        }
        Command::Rates(options) => run_output(rates::run(options.command, cancellation), json),
        Command::Book(command) => run_output(book_command(command, cancellation), json),
    }
}

fn dispatch_machine(
    command: MachineCommand,
    json: bool,
    cancellation: &clams_engine::CancellationToken,
) -> storage::CliResult<CommandOutput> {
    match command {
        MachineCommand::Config(args) => run_output(config::run(&args), json),
        MachineCommand::Spec { depth, path } => run_output(spec::run(&path, depth), json),
        MachineCommand::Completions { shell } => rendered(completions::run(shell)),
        MachineCommand::Plugin(options) => run_output(plugin::run(options.command), json),
        MachineCommand::Logs(options) => run_output(logs::run(options.command), json),
        MachineCommand::Update(args) => run_output(update::run(&args, cancellation), json),
    }
}

fn book_command(
    command: BookCommand,
    cancellation: &clams_engine::CancellationToken,
) -> storage::CliResult<storage::Output> {
    match command {
        BookCommand::Asset(options) => asset::run(options),
        BookCommand::Chart(options) => chart::run(options.command),
        BookCommand::Metadata(options) => metadata::run(options.command),
        BookCommand::Designation(options) => designation::run(options.command),
        BookCommand::Backup(options) => storage::backup(options, cancellation),
        BookCommand::Restore(options) => storage::restore(options, cancellation),
    }
}

fn rendered(result: storage::CliResult<String>) -> storage::CliResult<CommandOutput> {
    result.map(|message| CommandOutput {
        status_on_stderr: presentation::status_on_stderr(),
        ..CommandOutput::successful(message, 0)
    })
}

fn write_command_output(
    output: &CommandOutput,
    connection_sync: bool,
    cancellation: &clams_engine::CancellationToken,
    notice_lost: &AtomicBool,
) -> ExecutionResult {
    let written = output.text.as_deref().map_or(Ok(()), |text| {
        if output.status_on_stderr || presentation::status_on_stderr() {
            presentation::write_stderr_text(text)
        } else {
            presentation::write_stdout_text(text)
        }
    });
    match written {
        Ok(()) => {
            let reported = output.failure.as_deref().map_or(Ok(()), |failure| {
                tracing::error!(target: "clams::command", error = %logging::failure_text(failure), "command failed");
                presentation::write_error(failure)
            });
            let cancelled = connection_sync && cancellation.is_cancelled();
            let code = if cancelled {
                EXIT_CANCELLED
            } else {
                output.exit_code
            };
            ExecutionResult {
                exit_code: if reported.is_err() {
                    ExitCode::from(EXIT_DIAGNOSTIC_LOST)
                } else {
                    exit_after_notice(code, notice_lost)
                },
                outcome: if cancelled {
                    storage::CommandOutcome::Cancelled
                } else {
                    output.outcome
                },
                report_hint: !cancelled
                    && (output.report_hint
                        || output
                            .failure
                            .as_deref()
                            .is_some_and(logging::hint_after_error)),
            }
        }
        Err(error) => {
            let notice =
                presentation::write_stderr_text(&format!("error: could not write result: {error}"));
            ExecutionResult {
                exit_code: if notice.is_err() {
                    ExitCode::from(EXIT_DIAGNOSTIC_LOST)
                } else {
                    ExitCode::FAILURE
                },
                outcome: storage::CommandOutcome::Failed,
                report_hint: false,
            }
        }
    }
}

fn report_command_error(
    error: &(dyn std::error::Error + 'static),
    connection_sync: bool,
    cancellation: &clams_engine::CancellationToken,
    notice_lost: &AtomicBool,
) -> ExecutionResult {
    tracing::error!(target: "clams::command", error = %logging::failure_text(error), "command failed");
    let reported = presentation::write_error(error);
    let cancelled = connection_sync && cancellation.is_cancelled();
    ExecutionResult {
        exit_code: if cancelled {
            exit_after_notice(EXIT_CANCELLED, notice_lost)
        } else if reported.is_err() {
            ExitCode::from(EXIT_DIAGNOSTIC_LOST)
        } else {
            ExitCode::FAILURE
        },
        outcome: if cancelled {
            storage::CommandOutcome::Cancelled
        } else {
            storage::CommandOutcome::Failed
        },
        report_hint: !cancelled && logging::hint_after_error(error),
    }
}

fn run_output(
    result: storage::CliResult<storage::Output>,
    json: bool,
) -> storage::CliResult<CommandOutput> {
    let result = result?;
    let outcome = result.outcome;
    let text = if result.streamed || result.failure.is_some() {
        None
    } else if json {
        Some(presentation::format_json(&result.value)?)
    } else {
        Some(result.message)
    };
    Ok(CommandOutput {
        text,
        status_on_stderr: result.status_on_stderr,
        failure: result.failure,
        exit_code: result.exit_code,
        outcome,
        report_hint: result.report_hint,
    })
}

