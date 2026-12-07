#![doc = "Engine creation and opening of a root and its SQLite store."]

use super::{
    Arc, Engine, EngineError, Generation, LocalEngineFactory, Path, ROOT_FORMAT_VERSION, Revision,
    Root, RootError, RootId, RootInfo, RootMode, StorageError,
};
use crate::seams::CommitStep;

impl Engine {
    #[doc = r" Creates a root and its `SQLite` store."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a root, factory, or adapter identity error. Repeating the same"]
    #[doc = r" request resumes a manifest-only root or a verified pristine `SQLite` file"]
    #[doc = r" left by failed adapter initialization under an exclusive root lease."]
    #[doc = r" Unknown schemas, versions, files, and corrupt databases fail closed;"]
    #[doc = r" ordinary open never creates missing physical storage."]
    pub fn create(path: &Path, factory: &LocalEngineFactory) -> Result<Self, EngineError> {
        let root = match Root::create_with_fs(path, &factory.seams().fs) {
            Ok(root) => {
                let path = root.path().to_path_buf();
                drop(root);
                Root::open(&path, RootMode::Exclusive)?
            }
            Err(RootError::AlreadyExists(_)) => Root::open(path, RootMode::Exclusive)?,
            Err(error) => return Err(error.into()),
        };
        let canonical = root.path().to_path_buf();
        if !LocalEngineFactory::is_uninitialized_sqlite(&root.backend_path())? {
            Self::open_store_under_lease(root, factory)?;
            return Err(RootError::AlreadyExists(canonical).into());
        }
        let initialized = Self::create_store(root, factory)?;
        drop(initialized);
        Self::open(&canonical, factory)
    }

    #[doc = r" Opens the backend selected by the root manifest."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a root, adapter-factory, or identity mismatch failure."]
    pub fn open(path: &Path, factory: &LocalEngineFactory) -> Result<Self, EngineError> {
        let root = Root::open(path, RootMode::Shared)?;
        Self::open_store_under_lease(root, factory)
    }

    #[doc = r" Opens a root, creating it on first use when the path does not exist yet."]
    #[doc = r""]
    #[doc = r" A missing directory is created with the default `inline` payload"]
    #[doc = r" placement. A path that exists but is not a valid root (including one"]
    #[doc = r" left corrupt or by an incompatible tool) fails closed and is never"]
    #[doc = r" recreated or truncated, so first-use initialization cannot clobber data."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns the same root, factory, or identity errors as"]
    #[doc = r" [`Self::open`] and [`Self::create`]."]
    pub fn open_or_create(path: &Path, factory: &LocalEngineFactory) -> Result<Self, EngineError> {
        if path.exists() {
            return Self::open(path, factory);
        }
        Self::create(path, factory)
    }

    pub(crate) fn open_store_under_lease(
        root: Root,
        factory: &LocalEngineFactory,
    ) -> Result<Self, EngineError> {
        let backend_path = root.backend_path();
        let store = factory.open_sqlite(&backend_path)?;
        let engine = Self {
            root: Arc::new(root),
            store,
            sqlite: factory.sqlite_config(),
            seams: factory.seams().clone(),
            stale_policy: crate::StalePolicy::Reject,
        };
        engine.validate_root_identity()?;
        Ok(engine)
    }

    #[doc = r" Opens a sibling `SQLite` handle on this already-leased root for a concurrent sync worker."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a storage error if the sibling database connection cannot be opened."]
    pub(crate) fn open_sync_worker(&self) -> Result<Self, StorageError> {
        let mut config = self.sqlite;
        config.busy_timeout = config.busy_timeout.max(std::time::Duration::from_secs(30));
        config.cache_kib = config.cache_kib.min(8 * 1024);
        let database = self.root.backend_path().join(crate::local::DATABASE_FILE);
        let store = clams_storage_sqlite::SqliteStorage::open(database, config)?;
        Ok(Self {
            root: Arc::clone(&self.root),
            store,
            sqlite: config,
            seams: self.seams.clone(),
            stale_policy: self.stale_policy,
        })
    }

    pub(super) fn create_store(
        root: Root,
        factory: &LocalEngineFactory,
    ) -> Result<Self, EngineError> {
        let root_info = expected_root_info(&root)?;
        let backend_path = root.backend_path();
        factory
            .seams()
            .gate
            .before(CommitStep::SqliteInitialization)
            .map_err(|source| {
                EngineError::io("initialize SQLite backend", &backend_path, source)
            })?;
        let store = factory.create_sqlite(&backend_path, &root_info)?;
        let engine = Self {
            root: Arc::new(root),
            store,
            sqlite: factory.sqlite_config(),
            seams: factory.seams().clone(),
            stale_policy: crate::StalePolicy::Reject,
        };
        engine.validate_root_identity()?;
        Ok(engine)
    }

    pub(super) fn validate_root_identity(&self) -> Result<(), EngineError> {
        let actual = self.root_info()?;
        let expected = expected_root_info(&self.root)?;
        if actual.root_id != expected.root_id
            || actual.engine != expected.engine
            || actual.format_version != expected.format_version
            || actual.instance_epoch != expected.instance_epoch
        {
            return Err(EngineError::RootIdentityMismatch);
        }
        Ok(())
    }
}

pub(super) fn expected_root_info(root: &Root) -> Result<RootInfo, EngineError> {
    let root_id = RootId::try_from_bytes(*root.manifest().root_id().as_bytes())
        .map_err(|error| StorageError::Corruption(error.to_string()))?;
    Ok(RootInfo {
        reporting_currency: None,
        root_id,
        engine: clams_storage_sqlite::api::EngineKind::Sqlite,
        format_version: ROOT_FORMAT_VERSION,
        instance_epoch: Generation(root.manifest().backend_generation()),
        data_revision: Revision(0),
        journal_metadata_revision: Revision(0),
        chart_revision: Revision(0),
    })
}
