#![doc = "Registers, reads, updates and deletes saved onchain sources."]

mod read;
pub(crate) mod selector;
mod tls;

use clams_engine::api::StorageError;
use clams_engine::api::catalogue::{
    BitcoinRpcSourceSettings, CatalogueChangeSet, CatalogueMutation,
    DEFAULT_ONCHAIN_SOURCE_TIMEOUT_SECONDS, OnchainChain, OnchainServerSettings,
    OnchainSourceDefinition, OnchainSourceKind, OnchainSourceSettings,
};
use clams_engine::{CatalogueCommit, CatalogueWriteError, Engine};
use clams_ledger::{OnchainSourceId, Revision};
use clams_source::bitcoin_rpc::BitcoinRpcEndpoint;
use clams_source::electrum::ElectrumEndpoint;
use clams_source::esplora::EsploraEndpoint;
use serde_json::json;

use crate::{
    args::onchain::{AddArgs, Chain, DeleteArgs, OnchainCommand, UpdateArgs},
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

pub(crate) fn run(command: OnchainCommand) -> CliResult<Output> {
    match command {
        OnchainCommand::Add(args) => add(&args),
        OnchainCommand::List(args) => read::list(&args),
        OnchainCommand::Get(args) => read::get(&args),
        OnchainCommand::Update(args) => update(&args),
        OnchainCommand::Delete(args) => delete(&args),
    }
}

fn add(args: &AddArgs) -> CliResult<Output> {
    let source = OnchainSourceId::try_from(uuid::Uuid::new_v4().into_bytes())?;
    let chain = match args.chain {
        Chain::Bitcoin => OnchainChain::Bitcoin,
        Chain::Liquid => OnchainChain::Liquid,
    };
    let mut definition = definition(
        source,
        chain,
        args.kind.into(),
        &args.label,
        &args.url,
        args.timeout_seconds,
        args.cookie.as_deref(),
    )?;
    let mut engine = crate::book::open()?;
    tls::configure(
        &engine,
        &mut definition,
        args.trust,
        args.ca_file.as_deref(),
        None,
    )?;
    put(&mut engine, &definition, CatalogueCommit::Apply, Write::Add)
}

fn update(args: &UpdateArgs) -> CliResult<Output> {
    let commit = commit_mode(args.dry_run);
    let mut engine = crate::book::open()?;
    let saved = selector::lookup(&engine.read()?, &args.source)?.definition;
    let settings = &saved.settings;
    let saved_cookie = match settings {
        OnchainSourceSettings::BitcoinRpc(settings) => Some(settings.cookie_path.as_str()),
        OnchainSourceSettings::Electrum(_) | OnchainSourceSettings::Esplora(_) | _ => None,
    };
    let mut definition = definition(
        saved.id,
        saved.chain,
        settings.kind(),
        args.label.as_deref().unwrap_or(&saved.label),
        args.url.as_deref().unwrap_or(settings.target()),
        Some(args.timeout_seconds.unwrap_or(settings.timeout_seconds())),
        args.cookie.as_deref().or(saved_cookie),
    )?;
    tls::configure(
        &engine,
        &mut definition,
        args.trust,
        args.ca_file.as_deref(),
        Some(settings),
    )?;
    put(&mut engine, &definition, commit, Write::Update)
}

fn delete(args: &DeleteArgs) -> CliResult<Output> {
    let commit = commit_mode(args.removal.dry_run);
    let mut engine = crate::book::open()?;
    let source = selector::lookup(&engine.read()?, &args.source)?
        .definition
        .id;
    engine.read()?.live_onchain_source(source)?;
    crate::presentation::confirm_removal(
        args.removal,
        &format!("deleting onchain source {source}"),
    )?;
    let changes = CatalogueChangeSet {
        changes: vec![CatalogueMutation::DeleteOnchainSource { id: source }],
    };
    let committed = match commit {
        CatalogueCommit::Apply => engine.apply_catalogue(&changes),
        CatalogueCommit::Preview | _ => engine.preview_catalogue(&changes),
    };
    let root = unretired(&engine, source, committed)?;
    let status = status(commit, true);
    record_output(
        format!("{} onchain source {source}", Write::Delete.verb(status)),
        status.with(json!({
            "schema": Write::Delete.schema(),
            "source_id": source.to_string(),
            "root_revision": root,
        })),
    )
}

fn put(
    engine: &mut Engine,
    definition: &OnchainSourceDefinition,
    commit: CatalogueCommit,
    write: Write,
) -> CliResult<Output> {
    let source = definition.id;
    let read = engine.read()?;
    read.require_onchain_label_free(definition)?;
    let stored = read.onchain_source(source)?.map(|record| record.revision);
    drop(read);
    let committed = engine.put_onchain_source(definition, commit);
    let (root, changed) = unretired(engine, source, committed)?;
    let revision = match stored {
        Some(stored) if !changed => stored,
        Some(stored) => clams_engine::api::next_revision(stored)?,
        None => Revision(1),
    };
    let kind = definition.settings.kind();
    let status = status(commit, changed);
    let next_command = if write == Write::Add && matches!(commit, CatalogueCommit::Apply) {
        let has_connections = !engine
            .read()?
            .connection_descriptors_by_label(
                clams_engine::api::ConnectionState::Active,
                None,
                clams_engine::api::PageLimit::default(),
            )?
            .items
            .is_empty();
        (!has_connections).then_some("clams connection add --help")
    } else {
        None
    };
    record_output(
        format!(
            "{} {} onchain source {source}",
            write.verb(status),
            kind.as_str()
        ),
        status.with(json!({
            "schema": write.schema(),
            "source_id": source.to_string(),
            "kind": kind.as_str(),
            "timeout_seconds": definition.settings.timeout_seconds(),
            "revision": revision.0,
            "root_revision": root,
            "next_command": next_command,
        })),
    )
}

#[doc = "Names a deleted identity when a catalogue write fails, and passes the result through otherwise."]
fn unretired<T>(
    engine: &Engine,
    source: OnchainSourceId,
    committed: Result<T, StorageError>,
) -> CliResult<T> {
    match committed {
        Ok(written) => Ok(written),
        Err(error) => {
            engine.read()?.require_unretired_onchain_source(source)?;
            Err(CatalogueWriteError::from(error).into())
        }
    }
}

const fn commit_mode(dry_run: bool) -> CatalogueCommit {
    if dry_run {
        CatalogueCommit::Preview
    } else {
        CatalogueCommit::Apply
    }
}

const fn status(commit: CatalogueCommit, changed: bool) -> WriteStatus {
    match commit {
        CatalogueCommit::Apply => WriteStatus::committed(changed),
        CatalogueCommit::Preview | _ => WriteStatus::DryRun {
            would_change: changed,
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Write {
    Add,
    Update,
    Delete,
}

impl Write {
    #[doc = "The versioned JSON schema name of this write's result."]
    const fn schema(self) -> &'static str {
        match self {
            Self::Add => "clams.onchain-add.v1",
            Self::Update => "clams.onchain-update.v1",
            Self::Delete => "clams.onchain-delete.v1",
        }
    }

    const fn verb(self, status: WriteStatus) -> &'static str {
        let preview = match status {
            WriteStatus::Unchanged
            | WriteStatus::DryRun {
                would_change: false,
            } => {
                return "Unchanged";
            }
            WriteStatus::Applied => false,
            WriteStatus::DryRun { would_change: true } => true,
        };
        match (self, preview) {
            (Self::Add, false) => "Registered",
            (Self::Add, true) => "Would register",
            (Self::Update, false) => "Updated",
            (Self::Update, true) => "Would update",
            (Self::Delete, false) => "Deleted",
            (Self::Delete, true) => "Would delete",
        }
    }
}

pub(crate) fn definition(
    id: OnchainSourceId,
    chain: OnchainChain,
    kind: OnchainSourceKind,
    label: &str,
    url: &str,
    timeout_seconds: Option<u64>,
    cookie: Option<&str>,
) -> CliResult<OnchainSourceDefinition> {
    let timeout_seconds = timeout_seconds.unwrap_or(DEFAULT_ONCHAIN_SOURCE_TIMEOUT_SECONDS);
    let settings = match kind {
        OnchainSourceKind::Electrum => {
            if cookie.is_some() {
                return Err("Electrum sources do not accept --cookie".into());
            }
            let endpoint = ElectrumEndpoint::parse(url).map_err(|error| error.to_string())?;
            OnchainSourceSettings::Electrum(OnchainServerSettings::new(
                endpoint.as_str(),
                timeout_seconds,
            ))
        }
        OnchainSourceKind::BitcoinRpc => {
            let cookie = cookie.ok_or("bitcoin-rpc sources require --cookie")?;
            let endpoint = BitcoinRpcEndpoint::parse(url).map_err(|error| error.to_string())?;
            OnchainSourceSettings::BitcoinRpc(BitcoinRpcSourceSettings::new(
                endpoint.as_str(),
                timeout_seconds,
                cookie,
            ))
        }
        OnchainSourceKind::Esplora => {
            if cookie.is_some() {
                return Err("Esplora sources do not accept --cookie".into());
            }
            let endpoint = EsploraEndpoint::parse(url).map_err(|error| error.to_string())?;
            OnchainSourceSettings::Esplora(OnchainServerSettings::new(
                endpoint.as_str(),
                timeout_seconds,
            ))
        }
        _ => return Err("unsupported onchain source kind".into()),
    };
    let definition = OnchainSourceDefinition {
        id,
        label: label.to_owned(),
        chain,
        settings,
    };
    definition.validate()?;
    Ok(definition)
}
