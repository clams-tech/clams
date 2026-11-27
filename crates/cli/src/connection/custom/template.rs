#![doc = r" Resolves a statement mapping from a local file, a bundled template or an installed CSV template."]

use clams_source::custom::MAX_CUSTOM_MAPPING_BYTES;

use crate::{args::connection::custom::MappingArgs, connection::config_file, storage::CliResult};

#[doc = r" The bundled template IDs, in the order help lists them."]
pub(crate) const BUNDLED: [&str; 3] = ["gemini", "kraken", "node-invoices"];

#[doc = r" The mapping JSON of the bundled template `id`, or `None` when no template has that ID."]
pub(crate) fn bundled(id: &str) -> Option<&'static [u8]> {
    match id {
        "gemini" => Some(include_bytes!("../../config/mappings/gemini-exchange.json")),
        "kraken" => Some(include_bytes!(
            "../../config/mappings/kraken-btc-usd-ledger.json"
        )),
        "node-invoices" => Some(include_bytes!("../../config/mappings/node-invoices.json")),
        _ => None,
    }
}

#[doc = r" Reads the mapping `args` names: the file, else the bundled template, else the installed"]
#[doc = r" CSV template plugin of that ID."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a missing selection, an unreadable or oversized file, an unknown template and a"]
#[doc = r" plugin that is not a CSV template."]
pub(crate) fn mapping_text(args: &MappingArgs) -> CliResult<String> {
    if let Some(path) = &args.mapping {
        return config_file::read_text(path, "Custom mapping", MAX_CUSTOM_MAPPING_BYTES);
    }
    let id = args
        .template
        .as_ref()
        .ok_or("supply --mapping FILE or --template ID")?;
    if let Some(bytes) = bundled(id.as_str()) {
        return Ok(String::from_utf8(bytes.to_vec())?);
    }
    let found = clams_engine::plugins::installed_plugin(&crate::args::plugins_dir(), id)?
        .ok_or_else(|| {
            format!(
                "CSV template {id} is neither bundled ({}) nor installed; install its TOML with clams-cli plugin install",
                BUNDLED.join(", ")
            )
        })?;
    let manifest = found.manifest();
    manifest.csv_mapping().map(str::to_owned).ok_or_else(|| {
        format!(
            "plugin {id} is a {} plugin; use a CSV template from plugin list",
            manifest.kind()
        )
        .into()
    })
}
