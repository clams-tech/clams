#![doc = r" An example Clams report plugin that writes one tax year of realized gains as one CSV file."]
#![doc = r" Copy this directory to start a report plugin for a tax authority or tax software."]
#![doc = r""]
#![doc = r" A report plugin is a WebAssembly component of the `clams:report@1.0.0` world in"]
#![doc = r" `wit/report.wit`. Clams computes the realized gains under the book's gains policies and calls"]
#![doc = r" `render` once with the whole tax year. The world imports nothing, so the plugin cannot send"]
#![doc = r" the user's data anywhere. Clams validates what `render` returns and writes the files."]
#![doc = r""]
#![doc = r" Build and install it:"]
#![doc = r""]
#![doc = r" ```text"]
#![doc = r" rustup target add wasm32-unknown-unknown"]
#![doc = r" cargo install --locked wasm-tools"]
#![doc = r" cargo build --release --target wasm32-unknown-unknown"]
#![doc = r" wasm-tools component new target/wasm32-unknown-unknown/release/example_report.wasm -o example-report.wasm"]
#![doc = r" clams-cli plugin install ./example-report.wasm"]
#![doc = r" clams-cli report export --plugin example-report --tax-year 2025 --output reports/2025"]
#![doc = r" ```"]
#![doc = r""]
#![doc = r" The manifest (`example-report.toml`) accepts every cost method, including the pooled average"]
#![doc = r" cost methods, because the plugin writes each row as given: a pooled row names no acquisition"]
#![doc = r" and has no holding period, so those cells are empty. A plugin whose output needs a holding"]
#![doc = r" period on every row leaves `average_cost`, `periodic_average` and `portfolio_proportional`"]
#![doc = r" out of `lot_methods`. The manifest does not set `loss_deferral`, so Clams refuses to run the"]
#![doc = r" plugin on a year whose gains policy defers losses, and no row carries a disallowed loss."]

mod csv;

use crate::bindings::exports::clams::report::report::{File, Guest, ReportInput, ReportOutput};

#[doc = r" Bindings generated from `wit/report.wit`."]
mod bindings {
    wit_bindgen::generate!({ path: "wit", world: "report-plugin" });
}

#[doc = r" The exported report."]
struct Report;

impl Guest for Report {
    fn render(input: ReportInput) -> Result<ReportOutput, String> {
        Ok(ReportOutput {
            files: vec![File {
                name: format!("realized-gains-{}.csv", input.tax_year.year),
                media_type: "text/csv".to_owned(),
                contents: csv::render(&input).into_bytes(),
            }],
            document: None,
        })
    }
}

bindings::export!(Report with_types_in bindings);
