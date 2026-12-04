#![doc = "Errors from validating managed-balance activities and planning a batch of them."]

use clams_ledger::{Amount, AmountError, ConnectionId, IdError, InstrumentError};
use thiserror::Error;

#[doc = r" An activity a connector reported that cannot be accepted, or an invalid planning batch."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum ManagedBalanceError {
    #[doc = r" An identifier is empty, too long, or not printable ASCII without spaces."]
    #[error(
        "{field} must be 1 to {max_bytes} printable ASCII bytes without spaces; the connector must report a valid {field}"
    )]
    Identifier {
        #[doc = r" The invalid field."]
        field: &'static str,
        #[doc = r" The field's byte bound."]
        max_bytes: usize,
    },
    #[doc = r" A category is not a lowercase machine identifier."]
    #[error(
        "category `{0}` must be 1 to 64 bytes of lowercase ASCII letters, digits, `_`, `-` or `.`"
    )]
    Category(String),
    #[doc = r" The description is longer than its bound."]
    #[error("description exceeds 4096 bytes; the connector must shorten it")]
    Description,
    #[doc = r" The event time has a fraction of a second."]
    #[error("occurred_at must be a whole second; the connector must truncate the provider's time")]
    SubsecondTime,
    #[doc = r" The activity has fewer than two or more than the maximum legs."]
    #[error("an activity needs 2 to 256 legs, but it has {0}")]
    LegCount(usize),
    #[doc = r" Two legs share an identifier."]
    #[error("leg `{0}` appears more than once in the activity")]
    DuplicateLeg(String),
    #[doc = r" A leg has a zero amount."]
    #[error("leg `{leg}` must have a positive amount")]
    ZeroAmount {
        #[doc = r" The leg."]
        leg: String,
    },
    #[doc = r" A leg's amount has another precision than the asset's catalogue precision."]
    #[error(
        "leg `{leg}` has precision {actual}, but its asset's catalogue precision is {expected}"
    )]
    Precision {
        #[doc = r" The leg."]
        leg: String,
        #[doc = r" The leg's precision."]
        actual: u8,
        #[doc = r" The catalogue precision."]
        expected: u8,
    },
    #[doc = r" No leg moves a managed account."]
    #[error("an activity needs at least one managed-account leg")]
    MissingManagedAccount,
    #[doc = r" More than one leg is a transfer clearing."]
    #[error("an activity may have at most one transfer-clearing leg")]
    MultipleClearingLegs,
    #[doc = r" The legs' debits differ from their credits."]
    #[error("the activity's debits {debits} differ from its credits {credits}")]
    Unbalanced {
        #[doc = r" Total debits."]
        debits: Amount,
        #[doc = r" Total credits."]
        credits: Amount,
    },
    #[doc = r" The same activity identity appears twice in one batch."]
    #[error(
        "activity `{source_event_id}` of connection {connection} appears more than once in the batch; plan each stored activity once"
    )]
    DuplicateActivity {
        #[doc = r" The reporting connection."]
        connection: ConnectionId,
        #[doc = r" The repeated event identifier."]
        source_event_id: String,
    },
    #[doc = r" Exact arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
    #[doc = r" A derived journal or line identifier is invalid."]
    #[error(transparent)]
    Id(#[from] IdError),
    #[doc = r" A derived journal identity is invalid."]
    #[error(transparent)]
    Movement(#[from] crate::movement::MovementError),
    #[doc = r" A provider key does not fit an instrument."]
    #[error(transparent)]
    Instrument(#[from] InstrumentError),
}
