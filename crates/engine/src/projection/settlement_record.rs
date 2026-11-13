#![doc = r" The typed Lightning and NWC facts one correlation group settles, with the identity each journal carries."]

#[derive(Debug, Clone)]
pub(super) enum ArchivedSettlementFact {
    Payment(clams_source::PaymentFact),
    Invoice(clams_source::InvoiceFact),
    NwcPayment(clams_source::NwcPaymentFact),
    NwcIncomingReceipt {
        fact: clams_source::NwcPaymentFact,
        policy: Box<crate::nwc_receipt_policy::NwcReceiptPolicyEntry>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArchivedSettlementRole {
    SelectedLightning,
    SelectedNwc,
}

#[derive(Debug, Clone)]
pub(super) struct ArchivedSettlementRecord {
    pub(super) role: ArchivedSettlementRole,
    pub(super) observation_id: String,
    pub(super) canonical_entity_id: String,
    pub(super) canonical_kind: String,
    pub(super) source_id: String,
    pub(super) connection_id: String,
    pub(super) source_authority: Option<String>,
    pub(super) fact: ArchivedSettlementFact,
}
