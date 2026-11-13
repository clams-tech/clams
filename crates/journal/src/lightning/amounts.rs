#![doc = r" Exact quantities supplied with Lightning settlement evidence."]

#[doc = r" Payment principal and routing fee, in millisatoshis."]
#[doc = r""]
#[doc = r" [`super::SettledPayment::try_new`] validates positivity and protocol bounds."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaymentAmountsMsats {
    #[doc = r" Amount delivered to the recipient."]
    pub principal: u64,
    #[doc = r" Routing fee paid in addition to principal."]
    pub fee: u64,
}

#[doc = r" Invoice quantities, in millisatoshis."]
#[doc = r""]
#[doc = r" [`super::SettledInvoice::try_new`] checks bounds and that gross equals net"]
#[doc = r" plus the liquidity fee."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvoiceAmountsMsats {
    #[doc = r" Requested amount, absent for an amountless invoice."]
    pub requested: Option<u64>,
    #[doc = r" Total amount received before liquidity fees."]
    pub gross: u64,
    #[doc = r" Amount credited after liquidity fees."]
    pub net: u64,
    #[doc = r" Liquidity fee withheld from the gross amount."]
    pub liquidity_fee: u64,
}
