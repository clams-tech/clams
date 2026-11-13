#![doc = r" The version of the code and journaling rules that builds journals, stored on every generation."]

#[doc = r" The engine package version joined with the journaling rules version."]
pub(in crate::projection) fn current() -> String {
    format!(
        "{}+rules{}",
        env!("CARGO_PKG_VERSION"),
        clams_journal::RULES_VERSION
    )
}
