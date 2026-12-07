#![doc = "Opens the existing book at the selected data root, naming clams setup when there is none."]

use clams_engine::{Engine, EngineError, LocalEngineFactory, RootError};

use crate::storage::CliResult;

#[doc = "Opens the existing book at the selected data root."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "A missing root directory fails with the engine error as its cause and says how to create"]
#[doc = "or select a book; every other open failure is returned unchanged."]
pub(crate) fn open() -> CliResult<Engine> {
    let mut engine = Engine::open(&crate::args::data_root(), &LocalEngineFactory::default())
        .map_err(|error| {
            if let EngineError::Root(RootError::Missing(_)) = &error {
                crate::failure::context(
                    "no book at the data root; run clams setup to create one, or select an existing book with --root DIR or CLAMS_ROOT",
                )(error)
            } else {
                error.into()
            }
        })?;
    if crate::presentation::allow_stale() {
        engine.set_stale_policy(clams_engine::StalePolicy::Allow);
    }
    Ok(engine)
}
