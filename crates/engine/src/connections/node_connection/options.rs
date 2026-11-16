#![doc = "Builds the standard v1 Lightning projection options for one owned node connection: network mapping, bitcoin asset and the connection policy rules."]

use crate::ProjectionError;
use crate::projection::ArchivedLightningOptions;
use clams_journal::instruments::ChannelDirectory;
use clams_ledger::{AssetId, ConnectionId};
pub(crate) fn lightning_options(
    read: &crate::EngineRead<'_>,
    network: bitcoin::Network,
    (bitcoin_asset, owned_connection): (AssetId, ConnectionId),
    decoder_version: u32,
) -> Result<ArchivedLightningOptions, ProjectionError> {
    let network = match network {
        bitcoin::Network::Bitcoin => clams_journal::lightning::Network::Bitcoin,
        bitcoin::Network::Testnet => clams_journal::lightning::Network::Testnet,
        bitcoin::Network::Testnet4 => clams_journal::lightning::Network::Testnet4,
        bitcoin::Network::Signet => clams_journal::lightning::Network::Signet,
        bitcoin::Network::Regtest => clams_journal::lightning::Network::Regtest,
    };
    let (chart, user_rules) =
        crate::connection_policy::accounts::chart_and_rules(read, owned_connection)?;
    let mut options = ArchivedLightningOptions::standard_v1(
        network,
        bitcoin_asset,
        &[owned_connection],
        (&chart, user_rules),
        decoder_version,
    )
    .map_err(ProjectionError::StandardRules)?;
    options.channels = channel_directory(read, owned_connection)?;
    Ok(options)
}

#[doc = r" Every native identifier and alias the node reported for each of its channels, mapped to the"]
#[doc = r" channel's funding outpoint."]
fn channel_directory(
    read: &crate::EngineRead<'_>,
    node: ConnectionId,
) -> Result<ChannelDirectory, ProjectionError> {
    let mut directory = ChannelDirectory::default();
    let channels = read
        .view()
        .channel_catalogue(node)
        .map_err(ProjectionError::SourceStorage)?;
    for channel in channels {
        for alias in channel.aliases {
            let alias = String::from_utf8(alias).map_err(ProjectionError::invalid_because(
                "a stored native channel identifier is not text; sync the connection again",
            ))?;
            directory.insert(alias, channel.funding);
        }
    }
    Ok(directory)
}
