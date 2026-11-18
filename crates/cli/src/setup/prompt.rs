#![doc = "Collects missing setup answers only from an interactive terminal."]

use std::io::{self, BufRead as _, IsTerminal as _, Read as _, Write as _};

use clams_storage_sqlite::api::MAX_DURABLE_IDENTITY_BYTES;

use crate::storage::CliResult;


#[doc = "Numbered choices shown on each line of a choice prompt."]
const CHOICES_PER_LINE: usize = 5;

pub(super) fn enabled(no_input: bool, json_output: bool) -> bool {
    !no_input && !json_output && io::stdin().is_terminal()
}

#[doc = "Returns the explicit answer, else asks for it as [`required`] does."]
pub(super) fn given_or_required(
    given: Option<&str>,
    label: &str,
    needed: &str,
    interactive: bool,
) -> CliResult<String> {
    match given {
        Some(value) => Ok(value.to_owned()),
        None => required(label, needed, interactive),
    }
}

#[doc = "Returns the explicit answer, else asks for one of `options` as [`chosen`] does."]
pub(super) fn given_or_chosen(
    given: Option<&str>,
    label: &str,
    options: &[&str],
    needed: &str,
    interactive: bool,
) -> CliResult<String> {
    match given {
        Some(value) => Ok(value.to_owned()),
        None => chosen(label, options, needed, interactive),
    }
}

pub(super) fn required(label: &str, needed: &str, interactive: bool) -> CliResult<String> {
    if !interactive {
        return Err(not_interactive(needed));
    }
    ask(&format!("{label}: "), needed)
}

#[doc = "Asks for one of the numbered `options`, accepting its number or its name in any case."]
#[doc = ""]
#[doc = "Any other answer is returned unchanged, so the caller's parser rejects it with its own error."]
pub(super) fn chosen(
    label: &str,
    options: &[&str],
    needed: &str,
    interactive: bool,
) -> CliResult<String> {
    if !interactive {
        return Err(not_interactive(needed));
    }
    let menu = numbered(options);
    let answer = ask(&format!("{label}:\n{menu}\nNumber or name: "), needed)?;
    Ok(resolve(&answer, options))
}

#[doc = "The options as numbered columns, [`CHOICES_PER_LINE`] to a line."]
fn numbered(options: &[&str]) -> String {
    let width = options
        .iter()
        .map(|option| option.len())
        .max()
        .unwrap_or_default();
    let digits = options.len().to_string().len();
    let cells = (1_usize..)
        .zip(options)
        .map(|(number, option)| format!("{number:>digits$}) {option:<width$}"))
        .collect::<Vec<_>>();
    cells
        .chunks(CHOICES_PER_LINE)
        .map(|line| format!("  {}", line.join("   ").trim_end()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[doc = "The option an answer names by its number or case-insensitive name, else the answer itself."]
fn resolve(answer: &str, options: &[&str]) -> String {
    let by_number = (1_usize..)
        .zip(options)
        .find(|(number, _)| number.to_string() == answer)
        .map(|(_, option)| option);
    by_number
        .or_else(|| {
            options
                .iter()
                .find(|option| option.eq_ignore_ascii_case(answer))
        })
        .map_or_else(|| answer.to_owned(), |option| (*option).to_owned())
}

fn not_interactive(needed: &str) -> Box<dyn std::error::Error> {
    format!("setup needs {needed}; pass it explicitly or run setup in a terminal without --json or --no-input; see setup --help").into()
}

fn ask(prompt: &str, needed: &str) -> CliResult<String> {
    let mut stderr = io::stderr().lock();
    write!(stderr, "{prompt}")?;
    stderr.flush()?;
    drop(stderr);
    let maximum = u64::try_from(MAX_DURABLE_IDENTITY_BYTES)?
        .checked_add(1)
        .ok_or("setup answer size overflows")?;
    let mut answer = String::new();
    let count = io::stdin().lock().take(maximum).read_line(&mut answer)?;
    if count == 0 {
        return Err("setup cancelled at end of input; no configuration was saved".into());
    }
    if count > MAX_DURABLE_IDENTITY_BYTES {
        return Err("setup answer is too long; no configuration was saved".into());
    }
    let value = answer.trim();
    if value.is_empty() {
        return Err(format!("setup needs {needed}; no configuration was saved").into());
    }
    Ok(value.to_owned())
}
