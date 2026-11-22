#![doc = "Resolves a selector that is an exact name or a UUID to the one record it names."]

use std::fmt::Display;

use crate::storage::CliResult;

#[doc = "How errors name what a selector selects, such as asset and code or onchain source and label."]
pub(crate) struct Terms {
    #[doc = "The record kind, as in `asset` or `onchain source`."]
    pub kind: &'static str,
    #[doc = "The record kind after its first mention, as in `asset` or `source`."]
    pub short_kind: &'static str,
    #[doc = "The exact name field, as in `code` or `label`."]
    pub name: &'static str,
    #[doc = "The command group whose `list` finds selectors, as in `asset` or `onchain`."]
    pub list: &'static str,
    #[doc = "How a missing-record error names the exact name, as in `exact code`."]
    pub exact_name: &'static str,
}

#[doc = "The record `by_name` or `by_id` found for `selector`; finding two different records is ambiguous and finding none is an error that names the list command."]
pub(crate) fn exact<R, I: PartialEq + Display>(
    selector: &str,
    terms: &Terms,
    by_name: Option<R>,
    by_id: Option<R>,
    id: impl Fn(&R) -> I,
) -> CliResult<R> {
    if let (Some(named), Some(identified)) = (&by_name, &by_id)
        && id(named) != id(identified)
    {
        return Err(format!(
            "{} selector {selector} is ambiguous: its {} names {} {} and its UUID names {} {}; run {} list and use another exact {} or UUID",
            terms.kind,
            terms.name,
            terms.short_kind,
            id(named),
            terms.short_kind,
            id(identified),
            terms.list,
            terms.name,
        )
        .into());
    }
    by_name.or(by_id).ok_or_else(|| {
        format!(
            "{} {selector} was not found; run {} list to find its UUID or {}",
            terms.kind, terms.list, terms.exact_name
        )
        .into()
    })
}
