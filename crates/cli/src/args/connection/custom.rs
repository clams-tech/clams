#![doc = r" The statement mapping arguments of Custom connections and wallet CSV imports."]

use super::{Args, PathBuf};

#[doc = r" The statement mapping a command reads: a local JSON file or a named template."]
#[derive(Args)]
pub(crate) struct MappingArgs {
    #[doc = r" JSON mapping file, at most 32768 bytes. Run clams-cli config connection import for the fields and a matching CSV example."]
    #[arg(long, value_name = "FILE", conflicts_with = "template")]
    pub mapping: Option<PathBuf>,
    #[doc = "CSV template: bundled gemini, kraken or node-invoices, or an installed CSV template plugin ID from plugin list."]
    #[arg(long, value_name = "ID")]
    pub template: Option<clams_journal::plugin::PluginId>,
}

impl MappingArgs {
    #[doc = r" Whether a mapping file or template was named."]
    pub(crate) const fn is_given(&self) -> bool {
        self.mapping.is_some() || self.template.is_some()
    }
}
