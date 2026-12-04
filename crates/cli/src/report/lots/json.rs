#![doc = "Shared JSON presentation of lot scope, origin, coverage, keys and exact amounts."]

use clams_ledger::Amount;
use clams_lots::{Basis, EventKey, InventoryOrigin, PoolScope, realized_gains::SignedAmount};
use clams_reports::InputCoverage;
use serde_json::{Value, json};

#[doc = "Presents the owner pool's asset identities and basis precision."]
pub(in crate::report) fn scope_json(scope: &PoolScope) -> Value {
    json!({
        "pool_id": scope.id().as_str(),
        "bitcoin_asset": scope.bitcoin_asset().to_string(),
        "basis_asset": scope.basis_asset().to_string(),
        "basis_precision": scope.basis_precision(),
    })
}

#[doc = "Presents the original inception or opening-inventory assertion."]
pub(in crate::report) fn origin_json(origin: &InventoryOrigin) -> Value {
    match origin {
        InventoryOrigin::Inception { reference } => {
            json!({"kind": "inception", "evidence": reference.as_str()})
        }
        InventoryOrigin::Opening { reference, through } => json!({
            "kind": "opening", "evidence": reference.as_str(), "through": key_json(through),
        }),
    }
}

#[doc = "Presents supplied coverage and its existing typed status and issue summary."]
pub(in crate::report) fn coverage_json(coverage: &clams_reports::ReportCoverage) -> Value {
    json!({
        "input": input_coverage_name(coverage.input()),
        "status": coverage.status().as_str(),
        "issues": coverage.issues().iter().map(|issue| json!({"source":issue.source(), "detail":issue.detail()})).collect::<Vec<_>>(),
        "summary": coverage.summary().map(|summary| json!({
            "skipped": summary.skipped(),
            "needs_review": summary.needs_review(),
            "failed": summary.failed(),
            "audit_reference": summary.audit_reference(),
        })),
    })
}

#[doc = "Names a source input coverage state."]
pub(in crate::report) const fn input_coverage_name(coverage: InputCoverage) -> &'static str {
    match coverage {
        InputCoverage::Complete => "complete",
        InputCoverage::Partial => "partial",
        InputCoverage::Unknown | _ => "unknown",
    }
}

#[doc = "Presents an original lot source key without changing identity or time."]
pub(in crate::report) fn key_json(key: &EventKey) -> Value {
    json!({"at": key.at().to_rfc3339(), "id": key.id().as_str()})
}

#[doc = "Presents an exact amount together with its declared precision."]
pub(in crate::report) fn amount_json(amount: Amount) -> Value {
    json!({"value": amount.to_string(), "precision": amount.precision()})
}

#[doc = "Presents a known or unknown basis or valuation amount without fabricating zero."]
pub(in crate::report) fn basis_json(basis: &Basis) -> Value {
    match basis {
        Basis::Known(amount) => json!({"kind": "known", "amount": amount_json(*amount)}),
        Basis::Unknown { reference } => {
            json!({"kind": "unknown", "evidence": reference.as_str()})
        }
    }
}

#[doc = "Presents a signed financial magnitude with an explicit variant kind and exact amount."]
pub(in crate::report) fn signed_json(kind: &'static str, amount: Amount) -> Value {
    json!({"kind": kind, "amount": amount_json(amount)})
}

#[doc = "Presents a signed amount together with its declared precision."]
pub(in crate::report) fn signed_amount_json(amount: SignedAmount) -> Value {
    match amount {
        SignedAmount::NonNegative(value) => amount_json(value),
        SignedAmount::Negative(value) => {
            json!({"value": format!("-{value}"), "precision": value.precision()})
        }
    }
}
