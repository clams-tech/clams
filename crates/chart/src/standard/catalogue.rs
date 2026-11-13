#![doc = r" Definition facts of the standard account catalogue and their validation."]

use crate::text::is_valid_semantic_key;
use crate::{
    AccountKind, MAX_ACCOUNT_DEPTH, MAX_DISPLAY_LABEL_CHARS, MAX_SEMANTIC_KEY_BYTES,
    StandardAccount,
};

const RFC4122_VARIANT_MASK: u128 = 0b11 << 62;
const RFC4122_VARIANT: u128 = 0b10 << 62;
const MAX_DEFINITION_COUNT: usize = StandardAccount::ALL.len();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DefinitionFacts<'a> {
    id: u128,
    key: &'a str,
    label: &'a str,
    kind: AccountKind,
    parent_id: Option<u128>,
}

impl DefinitionFacts<'static> {
    const EMPTY: Self = Self {
        id: 0,
        key: "",
        label: "",
        kind: AccountKind::Asset,
        parent_id: None,
    };

    const fn from_standard(account: StandardAccount) -> Self {
        Self {
            id: account.id_value(),
            key: account.key(),
            label: account.label(),
            kind: account.kind(),
            parent_id: match account.parent() {
                Some(parent) => Some(parent.id_value()),
                None => None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DefinitionFactsError {
    Empty,
    TooManyDefinitions {
        length: usize,
        max: usize,
    },
    NonCanonicalId {
        index: usize,
    },
    DuplicateId {
        first_index: usize,
        second_index: usize,
    },
    InvalidKey {
        index: usize,
    },
    DuplicateKey {
        first_index: usize,
        second_index: usize,
    },
    InvalidLabel {
        index: usize,
    },
    MissingParent {
        index: usize,
        parent_id: u128,
    },
    ParentKindMismatch {
        child_index: usize,
        parent_index: usize,
    },
    ParentNotEarlier {
        child_index: usize,
        parent_index: usize,
    },
}

const STANDARD_DEFINITIONS: [DefinitionFacts<'static>; MAX_DEFINITION_COUNT] =
    standard_definitions(StandardAccount::ALL);

const _: [(); 1] = [(); if standard_definitions_are_valid() {
    1
} else {
    0
}];
const _: [(); 1] = [(); if MAX_DEFINITION_COUNT - 1 <= MAX_ACCOUNT_DEPTH {
    1
} else {
    0
}];

const fn standard_definitions<const N: usize>(
    accounts: [StandardAccount; N],
) -> [DefinitionFacts<'static>; N] {
    let mut definitions = [DefinitionFacts::EMPTY; N];
    let mut account_tail: &[StandardAccount] = &accounts;
    let mut definition_tail: &mut [DefinitionFacts<'static>] = &mut definitions;
    while let (Some((account, remaining_accounts)), Some((definition, remaining_definitions))) = (
        account_tail.split_first(),
        definition_tail.split_first_mut(),
    ) {
        *definition = DefinitionFacts::from_standard(*account);
        account_tail = remaining_accounts;
        definition_tail = remaining_definitions;
    }
    definitions
}

const fn standard_definitions_are_valid() -> bool {
    matches!(validate_definition_facts(&STANDARD_DEFINITIONS), Ok(()))
}

const fn validate_definition_facts(
    definitions: &[DefinitionFacts<'_>],
) -> Result<(), DefinitionFactsError> {
    if definitions.is_empty() {
        return Err(DefinitionFactsError::Empty);
    }
    if definitions.len() > MAX_DEFINITION_COUNT {
        return Err(DefinitionFactsError::TooManyDefinitions {
            length: definitions.len(),
            max: MAX_DEFINITION_COUNT,
        });
    }

    match validate_ids(definitions) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    match validate_keys(definitions) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    match validate_labels(definitions) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    match validate_parent_links(definitions) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

const fn validate_ids(definitions: &[DefinitionFacts<'_>]) -> Result<(), DefinitionFactsError> {
    let mut remaining = definitions;
    let mut index = 0_usize;
    while let Some((definition, tail)) = remaining.split_first() {
        if definition.id & RFC4122_VARIANT_MASK != RFC4122_VARIANT {
            return Err(DefinitionFactsError::NonCanonicalId { index });
        }
        remaining = tail;
        index = index.saturating_add(1);
    }

    remaining = definitions;
    index = 0;
    while let Some((definition, tail)) = remaining.split_first() {
        let mut other_remaining = tail;
        let mut other_index = index.saturating_add(1);
        while let Some((other, other_tail)) = other_remaining.split_first() {
            if definition.id == other.id {
                return Err(DefinitionFactsError::DuplicateId {
                    first_index: index,
                    second_index: other_index,
                });
            }
            other_remaining = other_tail;
            other_index = other_index.saturating_add(1);
        }

        remaining = tail;
        index = index.saturating_add(1);
    }
    Ok(())
}

const fn validate_keys(definitions: &[DefinitionFacts<'_>]) -> Result<(), DefinitionFactsError> {
    let mut remaining = definitions;
    let mut index = 0_usize;
    while let Some((definition, tail)) = remaining.split_first() {
        let key = definition.key;
        if key.len() > MAX_SEMANTIC_KEY_BYTES {
            return Err(DefinitionFactsError::InvalidKey { index });
        }
        if !is_valid_semantic_key(key.as_bytes()) {
            return Err(DefinitionFactsError::InvalidKey { index });
        }

        let mut other_remaining = tail;
        let mut other_index = index.saturating_add(1);
        while let Some((other, other_tail)) = other_remaining.split_first() {
            if strings_equal(key, other.key) {
                return Err(DefinitionFactsError::DuplicateKey {
                    first_index: index,
                    second_index: other_index,
                });
            }
            other_remaining = other_tail;
            other_index = other_index.saturating_add(1);
        }

        remaining = tail;
        index = index.saturating_add(1);
    }
    Ok(())
}

const fn strings_equal(left: &str, right: &str) -> bool {
    let mut left_remaining = left.as_bytes();
    let mut right_remaining = right.as_bytes();
    while let (Some((left_byte, left_tail)), Some((right_byte, right_tail))) =
        (left_remaining.split_first(), right_remaining.split_first())
    {
        if *left_byte != *right_byte {
            return false;
        }
        left_remaining = left_tail;
        right_remaining = right_tail;
    }
    left_remaining.is_empty() && right_remaining.is_empty()
}

const fn validate_labels(definitions: &[DefinitionFacts<'_>]) -> Result<(), DefinitionFactsError> {
    let mut remaining = definitions;
    let mut index = 0_usize;
    while let Some((definition, tail)) = remaining.split_first() {
        if !is_valid_standard_label(definition.label) {
            return Err(DefinitionFactsError::InvalidLabel { index });
        }
        remaining = tail;
        index = index.saturating_add(1);
    }
    Ok(())
}

#[doc = r" Fixed labels use a printable ASCII subset of the public Unicode rule."]
#[doc = r" ASCII bytes equal Unicode scalar counts and directly prove trimming and"]
#[doc = r" control-character validity; user-created labels still accept Unicode."]
const fn is_valid_standard_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    let Some((first, mut remaining)) = bytes.split_first() else {
        return false;
    };
    if bytes.len() > MAX_DISPLAY_LABEL_CHARS {
        return false;
    }
    if *first <= b' ' || *first > b'~' {
        return false;
    }

    let mut last = first;
    while let Some((byte, tail)) = remaining.split_first() {
        if *byte < b' ' || *byte > b'~' {
            return false;
        }
        last = byte;
        remaining = tail;
    }
    *last != b' '
}

const fn validate_parent_links(
    definitions: &[DefinitionFacts<'_>],
) -> Result<(), DefinitionFactsError> {
    let mut remaining = definitions;
    let mut child_index = 0_usize;
    while let Some((child, tail)) = remaining.split_first() {
        let Some(parent_id) = child.parent_id else {
            remaining = tail;
            child_index = child_index.saturating_add(1);
            continue;
        };
        let Some((parent_index, parent)) = definition_by_id(definitions, parent_id) else {
            return Err(DefinitionFactsError::MissingParent {
                index: child_index,
                parent_id,
            });
        };
        if !account_kinds_match(child.kind, parent.kind) {
            return Err(DefinitionFactsError::ParentKindMismatch {
                child_index,
                parent_index,
            });
        }
        if parent_index >= child_index {
            return Err(DefinitionFactsError::ParentNotEarlier {
                child_index,
                parent_index,
            });
        }
        remaining = tail;
        child_index = child_index.saturating_add(1);
    }
    Ok(())
}

const fn definition_by_id<'a, 'b>(
    definitions: &'a [DefinitionFacts<'b>],
    id: u128,
) -> Option<(usize, &'a DefinitionFacts<'b>)> {
    let mut remaining = definitions;
    let mut index = 0_usize;
    while let Some((definition, tail)) = remaining.split_first() {
        if definition.id == id {
            return Some((index, definition));
        }
        remaining = tail;
        index = index.saturating_add(1);
    }
    None
}

const fn account_kinds_match(left: AccountKind, right: AccountKind) -> bool {
    matches!(
        (left, right),
        (AccountKind::Asset, AccountKind::Asset)
            | (AccountKind::Liability, AccountKind::Liability)
            | (AccountKind::Equity, AccountKind::Equity)
            | (AccountKind::Income, AccountKind::Income)
            | (AccountKind::Expense, AccountKind::Expense)
    )
}

