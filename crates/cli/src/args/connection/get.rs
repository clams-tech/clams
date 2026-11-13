#![doc = "Arguments for inspecting a stored summary of any connection kind."]

use super::Args;

#[derive(Args)]
#[command(
    after_help = "Works with every registered connection kind. Reads local connection metadata and safe stored sync or archive status without contacting providers or changing the book. Connections without saved sync settings or retained history are supported; unavailable status is null in JSON and Unknown in human output. Labels are case-sensitive and must identify one connection. Output omits endpoints, keys, descriptors and individual records. JSON uses schema clams.connection-get.v1 with connection_id, kind, state, label, configured, network, binding, last_sync, sync_status and archive. Failures write stderr and return exit 1; argument errors return exit 2.\n\nExamples:\n  clams-cli connection get --connection \"My LND\"\n  clams-cli connection get --connection UUID --json"
)]
pub(crate) struct GetArgs {
    #[doc = "Registered connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = "Maximum compact JSON summary size before the command fails without output."]
    #[arg(long, default_value_t = 16 * 1024 * 1024, value_name = "BYTES", value_parser = clap::value_parser!(u64).range(1..))]
    pub max_bytes: u64,
}
