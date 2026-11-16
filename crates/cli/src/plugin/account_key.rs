#![doc = r" Your Clams account key: read from a file or stdin only for a plugin installed from the Clams plugin registry and signed by its key, and refused for every other plugin."]

use std::io::Read as _;

use clams_engine::connections::MAX_ACCOUNT_KEY_BYTES;
use clams_engine::plugins::installed_plugins;
use clams_journal::plugin::PluginId;

use crate::args::plugin::AccountKeyArgs;
use crate::storage::CliResult;

#[doc = r" Room for surrounding whitespace, such as a trailing newline, beyond the key's own bound."]
const WHITESPACE_BYTES: usize = 64;

#[doc = r" Where an installed plugin came from."]
enum Installed {
    #[doc = r" Not installed; the command reports that itself."]
    Missing,
    #[doc = r" From a local file."]
    File,
    #[doc = r" From this URL, signed by the Clams plugin registry's key or not."]
    Url(String, bool),
}

fn installed_source(plugin: &PluginId) -> CliResult<Installed> {
    let found = installed_plugins(&crate::args::plugins_dir())?
        .into_iter()
        .find(|installed| installed.manifest().id() == plugin);
    Ok(match found {
        None => Installed::Missing,
        Some(installed) => match installed.source() {
            None => Installed::File,
            Some(source) => {
                let key = crate::args::plugin::clams_registry_key()?;
                let signed =
                    super::in_clams_registry(Some(source)) && installed.publisher() == Some(&key);
                Installed::Url(source.to_string(), signed)
            }
        },
    })
}

#[doc = r" Reads the account key for `plugin` when it came from the Clams plugin registry signed by its"]
#[doc = r" key and `wanted` says the command uses a key for it. Refuses a key offered to any other"]
#[doc = r" plugin or for a plugin that does not use one, and a missing key where one is needed;"]
#[doc = r" `command` names the command in the refusal."]
pub(crate) fn gated(
    args: &AccountKeyArgs,
    plugin: &PluginId,
    wanted: bool,
    command: &str,
) -> CliResult<Option<Vec<u8>>> {
    let offered = args.key_file.is_some() || args.key_stdin;
    let registry = crate::args::plugin::clams_registry();
    let (source, trusted) = match installed_source(plugin)? {
        Installed::Missing => return Ok(None),
        Installed::File => ("a local file".to_owned(), false),
        Installed::Url(url, signed) => (url, signed),
    };
    let without = format!("run {command} without --key-file or --key-stdin");
    match (wanted, trusted, offered) {
        (true, true, true) => read_key(args).map(Some),
        (true, true, false) => Err(format!(
            "plugin {plugin} from the Clams plugin registry needs your Clams account key; pass --key-file or --key-stdin"
        )
        .into()),
        (false, _, true) => Err(format!(
            "plugin {plugin} does not use your Clams account, so it never receives your Clams account key; {without}"
        )
        .into()),
        (true, false, true) => Err(format!(
            "plugin {plugin} was installed from {source}, not signed by the Clams plugin registry {registry}, so it never receives your Clams account key; {without}"
        )
        .into()),
        (_, _, false) => Ok(None),
    }
}

fn read_key(args: &AccountKeyArgs) -> CliResult<Vec<u8>> {
    let maximum = MAX_ACCOUNT_KEY_BYTES.saturating_add(WHITESPACE_BYTES);
    if let Some(path) = args.key_file.as_deref() {
        return crate::connection::config_file::read_bytes(path, "account key file", maximum);
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(u64::try_from(maximum)?.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > maximum {
        return Err(
            format!("the account key on stdin exceeds the {maximum}-byte input limit").into(),
        );
    }
    Ok(bytes)
}
