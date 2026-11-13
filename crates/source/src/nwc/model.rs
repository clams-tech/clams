#![doc = "NWC response model: millisatoshi and time values, payment hashes and preimages, payment records and details, transaction pages, info and service errors."]
use super::request::TransactionId;
use std::fmt;

#[doc = r" Exact unsigned millisatoshi observation from NWC JSON."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Millisatoshi(u64);

impl Millisatoshi {
    pub(super) const fn new(value: u64) -> Self {
        Self(value)
    }

    #[doc = r" Exact integer value without rounding or unit conversion."]
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[doc = r" Exact unsigned Unix-second observation from NWC JSON."]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnixSeconds(u64);

impl UnixSeconds {
    pub(super) const fn new(value: u64) -> Self {
        Self(value)
    }

    #[doc = r" Exact integer second supplied by the wallet service."]
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[doc = r" Checked lowercase 32-byte BOLT11 payment hash."]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaymentHash([u8; 32]);

impl PaymentHash {
    pub(super) fn parse(value: &str) -> Option<Self> {
        decode_lower_hex_32(value).map(Self)
    }

    pub(super) fn to_hex(self) -> String {
        crate::bytes32::encode_hex(&self.0)
    }

    #[doc = r" Exact native hash bytes; correlation evidence, not payment identity."]
    #[must_use]
    pub const fn to_byte_array(self) -> [u8; 32] {
        self.0
    }
}

#[doc = r" Checked 32-byte BOLT11 payment preimage."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Preimage([u8; 32]);

impl Preimage {
    pub(super) fn parse(value: &str) -> Option<Self> {
        decode_hex_32(value).map(Self)
    }

    #[doc = r" Exact native preimage bytes from the response."]
    #[must_use]
    pub const fn to_byte_array(self) -> [u8; 32] {
        self.0
    }
}

#[doc = r" Provider network string from `get_info`."]
#[derive(Clone, PartialEq, Eq)]
pub enum Network {
    #[doc = r" Bitcoin mainnet (`mainnet`)."]
    Mainnet,
    #[doc = r" Bitcoin testnet (`testnet`)."]
    Testnet,
    #[doc = r" Bitcoin signet (`signet`)."]
    Signet,
    #[doc = r" Bitcoin regtest (`regtest`)."]
    Regtest,
    #[doc = r" Bounded unrecognized value retained for capability review."]
    Unsupported(String),
}

#[doc = r" Provider direction observation."]
#[derive(Clone, PartialEq, Eq)]
pub enum Direction {
    #[doc = r" Incoming wallet record."]
    Incoming,
    #[doc = r" Outgoing wallet record."]
    Outgoing,
    #[doc = r" Bounded unrecognized value retained without economic interpretation."]
    Unsupported(String),
}

#[doc = r" Provider payment-state observation."]
#[derive(Clone, PartialEq, Eq)]
pub enum PaymentState {
    #[doc = r" Payment exists without reaching settlement policy."]
    Pending,
    #[doc = r" Funds are held before settlement."]
    Accepted,
    #[doc = r" Wallet considers the payment final under its policy."]
    Settled,
    #[doc = r" Outgoing attempt ended unsuccessfully."]
    Failed,
    #[doc = r" Payment request expired."]
    Expired,
    #[doc = r" Payment or request was canceled."]
    Canceled,
    #[doc = r" Bounded unrecognized value retained without lifecycle ranking."]
    Unsupported(String),
}

#[doc = r" NWC-09 payment-type observation."]
#[derive(Clone, PartialEq, Eq)]
pub enum PaymentType {
    #[doc = r" NWC-09 BOLT11 semantics."]
    Bolt11,
    #[doc = r" Bounded extension-defined or unknown type retained for review."]
    Unsupported(String),
}

#[doc = r" BOLT11 protocol-specific details from an NWC-09 record."]
#[derive(Clone, PartialEq, Eq)]
pub struct Bolt11Details {
    #[doc = r" Required BOLT11 payment hash."]
    pub payment_hash: PaymentHash,
    #[doc = r" Optional exact encoded invoice text."]
    pub invoice: Option<String>,
    #[doc = r" Optional hash-checked payment preimage."]
    pub preimage: Option<Preimage>,
    #[doc = r" Optional description text."]
    pub description: Option<String>,
    #[doc = r" Optional description-hash text retained without interpretation."]
    pub description_hash: Option<String>,
}

#[doc = r" Protocol details retained only to the modeled level supported by this slice."]
#[derive(Clone, PartialEq, Eq)]
pub enum PaymentDetails {
    #[doc = r" Checked NWC-09 BOLT11 fields."]
    Bolt11(Bolt11Details),
    #[doc = r" Extension-defined details remain in the exact caller-retained plaintext."]
    Unsupported,
}

#[doc = r" NWC-09 common payment record."]
#[derive(Clone, PartialEq, Eq)]
pub struct PaymentRecord {
    #[doc = r" Stable wallet-service-scoped native record identity."]
    pub transaction_id: TransactionId,
    #[doc = r" Provider direction observation."]
    pub direction: Direction,
    #[doc = r" Provider lifecycle observation, with no locally invented ranking."]
    pub state: PaymentState,
    #[doc = r" Native or extension-defined payment type."]
    pub payment_type: PaymentType,
    #[doc = r" Exact payment amount in millisatoshis."]
    pub amount: Millisatoshi,
    #[doc = r" Exact attributed fee; missing remains `None`, while zero is `Some(0)`."]
    pub fees_paid: Option<Millisatoshi>,
    #[doc = r" Wallet record creation time."]
    pub created_at: UnixSeconds,
    #[doc = r" Optional update observation; never a source revision by itself."]
    pub updated_at: Option<UnixSeconds>,
    #[doc = r" Optional expiration observation."]
    pub expires_at: Option<UnixSeconds>,
    #[doc = r" Optional settlement observation."]
    pub settled_at: Option<UnixSeconds>,
    #[doc = r" Optional bounded failure text."]
    pub failure_reason: Option<String>,
    #[doc = r" Type-specific details."]
    pub details: PaymentDetails,
}

#[doc = r" Legacy NWC-05 BOLT11 candidate without native transaction identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct LegacyBolt11Record {
    #[doc = r" Provider direction observation."]
    pub direction: Direction,
    #[doc = r" Optional provider lifecycle observation."]
    pub state: Option<PaymentState>,
    #[doc = r" Correlation/lookup selector only; never native record identity."]
    pub payment_hash: PaymentHash,
    #[doc = r" Optional hash-checked preimage."]
    pub preimage: Option<Preimage>,
    #[doc = r" Exact payment amount in millisatoshis."]
    pub amount: Millisatoshi,
    #[doc = r" Exact fee if present; missing is unknown and never zero."]
    pub fees_paid: Option<Millisatoshi>,
    #[doc = r" Wallet record creation time."]
    pub created_at: UnixSeconds,
    #[doc = r" Optional expiration observation."]
    pub expires_at: Option<UnixSeconds>,
    #[doc = r" Optional settlement observation."]
    pub settled_at: Option<UnixSeconds>,
}

#[doc = r" One list candidate with explicit native-identity distinction."]
#[derive(Clone, PartialEq, Eq)]
pub enum Candidate {
    #[doc = r" NWC-09 common envelope with stable native transaction ID."]
    Common(PaymentRecord),
    #[doc = r" Legacy NWC-05 row whose payment hash is only a lookup selector."]
    LegacyBolt11(LegacyBolt11Record),
}

impl Candidate {
    #[doc = r" Creation time used only to validate provider page ordering."]
    #[must_use]
    pub const fn created_at(&self) -> UnixSeconds {
        match self {
            Self::Common(record) => record.created_at,
            Self::LegacyBolt11(record) => record.created_at,
        }
    }
}

#[doc = r" Bounded NWC-05 current-view page."]
#[derive(Clone, PartialEq, Eq)]
pub struct TransactionPage {
    #[doc = r" Candidates in provider order; duplicates are retained."]
    pub transactions: Vec<Candidate>,
    #[doc = r" Advisory provider count; absence and zero remain distinct."]
    pub total_count: Option<u64>,
    #[doc = r" Request offset plus exact returned row count."]
    pub next_offset: u64,
}

#[doc = r" Provider assertions used by later capability policy."]
#[derive(Clone, PartialEq, Eq)]
pub struct GetInfo {
    #[doc = r" Provider network observation."]
    pub network: Network,
    #[doc = r" Bounded unique method names supported for the connection."]
    pub methods: Vec<String>,
    #[doc = r" Optional bounded unique NWC extension identifiers."]
    pub extensions: Option<Vec<String>>,
}

#[doc = r" Bounded wallet-service error response."]
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceError {
    code: String,
    message: String,
}

impl ServiceError {
    pub(super) const fn new(code: String, message: String) -> Self {
        Self { code, message }
    }

    #[doc = r" Exact bounded protocol error code."]
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    #[doc = r" Exact bounded human-readable message. Do not log without redaction."]
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

#[doc = r" Method-bound decoded result or provider error."]
#[derive(Clone, PartialEq, Eq)]
pub enum Response {
    #[doc = r" `get_info` response."]
    GetInfo(Result<GetInfo, ServiceError>),
    #[doc = r" `get_balance` wallet observation in millisatoshis."]
    GetBalance(Result<Millisatoshi, ServiceError>),
    #[doc = r" `list_transactions` response."]
    ListTransactions(Result<TransactionPage, ServiceError>),
    #[doc = r" `lookup_payment` response."]
    LookupPayment(Result<Box<PaymentRecord>, ServiceError>),
}

#[doc = r" Decoded observations of one decrypted plaintext response."]
#[derive(Clone, PartialEq, Eq)]
pub struct DecodedResponse {
    #[doc = r" Method-bound provider observation."]
    pub response: Response,
}

impl fmt::Debug for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServiceError([redacted])")
    }
}

impl fmt::Debug for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::GetBalance(Ok(_)) => "GetBalanceSuccess",
            Self::GetBalance(Err(ServiceError { .. })) => "GetBalanceError",
            Self::GetInfo(Ok(_)) => "GetInfoSuccess",
            Self::GetInfo(Err(ServiceError { .. })) => "GetInfoError",
            Self::ListTransactions(Ok(_)) => "ListTransactionsSuccess",
            Self::ListTransactions(Err(ServiceError { .. })) => "ListTransactionsError",
            Self::LookupPayment(Ok(_)) => "LookupPaymentSuccess",
            Self::LookupPayment(Err(ServiceError { .. })) => "LookupPaymentError",
        };
        f.debug_struct(name).finish_non_exhaustive()
    }
}

fn decode_lower_hex_32(value: &str) -> Option<[u8; 32]> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    let mut output = [0; 32];
    for (target, pair) in output.iter_mut().zip(value.as_bytes().as_chunks::<2>().0) {
        let high = crate::bytes32::hex_nibble(pair.first().copied()?)?;
        let low = crate::bytes32::hex_nibble(pair.get(1).copied()?)?;
        *target = (high << 4) | low;
    }
    Some(output)
}

fn decode_hex_32(value: &str) -> Option<[u8; 32]> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut output = [0; 32];
    for (target, pair) in output.iter_mut().zip(value.as_bytes().as_chunks::<2>().0) {
        let high = crate::bytes32::hex_nibble(pair.first().copied()?)?;
        let low = crate::bytes32::hex_nibble(pair.get(1).copied()?)?;
        *target = (high << 4) | low;
    }
    Some(output)
}
