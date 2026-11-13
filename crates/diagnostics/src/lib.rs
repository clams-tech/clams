#![doc = "Local diagnostics artifact owner shared by the Clams CLI and `clams-dev`. Product libraries submit only fixed-schema records through `Recorder::try_record`, which never waits for disk; `Collector::start` runs a bounded channel and detached writer. The crate owns bounded admission, the local file format, retention and status inspection, rejects overlapping or symlinked paths, and never prunes old runs automatically."]

mod capture;
mod collector;
mod failure;
mod manifest;
mod model;
mod paths;
mod status;
mod summary;
mod writer;


pub use capture::{CaptureConfig, FinishOutcome, Record};
pub use collector::{Collector, Recorder};
pub use model::{
    CaptureKind, CaptureState, CollectionReason, InspectionReason, MAX_SELECTED_ROOTS, Operation,
    Outcome, ProcessReason, Provider, Reason, RetentionReason, RunId, RunIdParseError,
    SafetyReason, SampleSource, Stage,
};
pub use status::inspect;
pub use summary::{
    CaptureStatus, CaptureSummary, ResourceRoleSummary, ResourceSummary, SpanSummary,
};

#[doc = r" Returns the shared checkout-relative path for local diagnostic artifacts."]
#[doc = r""]
#[doc = r" The path is derived from this crate's compile-time workspace location without"]
#[doc = r" filesystem I/O. Explicit overrides are resolved against the process working"]
#[doc = r" directory on the writer thread. Pass selected Clams data roots so that the"]
#[doc = r" writer can reject overlap before creating diagnostic artifacts."]
pub fn default_diagnostics_root() -> std::path::PathBuf {
    let crate_directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    match crate_directory.parent().and_then(std::path::Path::parent) {
        Some(workspace_directory) => workspace_directory.join(".local").join("debug"),
        None => std::path::PathBuf::from(".local").join("debug"),
    }
}
