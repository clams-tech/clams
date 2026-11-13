#![doc = r" Check that a rune grants only read methods and covers the requested profile."]
use runeauth::{Alternative, Condition, ConditionChecker, Restriction};

use super::{ClnAuthorityError, ClnMissingMethods, ClnReadProfile};

const METHOD_FIELD: &str = "method";
const READ_PREFIXES: [&str; 2] = ["list", "get"];
const READ_SUMMARY: &str = "summary";
const SECRET_READ: &str = "listdatastore";

#[doc = r" Accept rune restrictions that provably allow only CLN's read-only family and"]
#[doc = r" cannot block any method of the profile."]
#[doc = r""]
#[doc = r" The read-only family is what CLN's built-in `readonly` rune allows:"]
#[doc = r" `method^list|method^get|method=summary&method/listdatastore`. Restrictions on"]
#[doc = r" other fields, such as `time`, `rate` or `id`, are left to the node."]
pub(super) fn require_read_only_authority(
    restrictions: &[Restriction],
    profile: ClnReadProfile,
) -> Result<(), ClnAuthorityError> {
    let groups = restrictions.get(1..).unwrap_or_default();
    let bounding = groups
        .iter()
        .filter(|group| bounds_methods(group))
        .collect::<Vec<_>>();
    if bounding.is_empty() {
        return Err(ClnAuthorityError::Unrestricted { profile });
    }
    if !proves_read_only(&bounding) {
        return Err(ClnAuthorityError::NotReadOnly { profile });
    }
    let blocked = profile.methods().iter().copied().filter(|method| {
        groups
            .iter()
            .any(|group| refers_to_methods(group) && !allows(group, method))
    });
    match ClnMissingMethods::from_methods(blocked) {
        Some(missing) => Err(ClnAuthorityError::MissingMethods { profile, missing }),
        None => Ok(()),
    }
}

#[doc = r" A restriction bounds the callable methods only when every alternative tests"]
#[doc = r" the method; any other alternative could pass for every method."]
fn bounds_methods(group: &Restriction) -> bool {
    group.alternatives.iter().all(|alternative| {
        alternative.get_field() == METHOD_FIELD && alternative.get_condition() != Condition::Comment
    })
}

fn refers_to_methods(group: &Restriction) -> bool {
    group
        .alternatives
        .iter()
        .any(|alternative| alternative.get_field() == METHOD_FIELD)
}

#[doc = r" Whether the restriction passes for a call of `method` whatever its other"]
#[doc = r" fields, evaluated with the pinned `runeauth` condition semantics."]
fn allows(group: &Restriction, method: &str) -> bool {
    group.alternatives.iter().any(|alternative| {
        alternative.get_condition() == Condition::Comment
            || (alternative.get_field() == METHOD_FIELD
                && alternative
                    .test(ConditionChecker {
                        value: method.to_owned(),
                    })
                    .is_ok())
    })
}

#[doc = r" One bounding restriction must keep every method inside `list*`, `get*` or"]
#[doc = r" `summary`, and one must exclude `listdatastore`; together their intersection"]
#[doc = r" lies inside the read-only family."]
fn proves_read_only(bounding: &[&Restriction]) -> bool {
    let within_family = bounding
        .iter()
        .any(|group| group.alternatives.iter().all(allows_only_read_family));
    let excludes_secret_read = bounding.iter().any(|group| !allows(group, SECRET_READ));
    within_family && excludes_secret_read
}

fn allows_only_read_family(alternative: &Alternative) -> bool {
    let value = alternative.get_value();
    match alternative.get_condition() {
        Condition::Equal => is_read_only_method(&value),
        Condition::BeginsWith => READ_PREFIXES.iter().any(|prefix| value.starts_with(prefix)),
        Condition::Missing => true,
        Condition::NotEqual
        | Condition::EndsWith
        | Condition::Contains
        | Condition::IntLT
        | Condition::IntGT
        | Condition::LexLT
        | Condition::LexGT
        | Condition::Comment => false,
    }
}

fn is_read_only_method(method: &str) -> bool {
    (method == READ_SUMMARY
        || READ_PREFIXES
            .iter()
            .any(|prefix| method.starts_with(prefix)))
        && method != SECRET_READ
}
