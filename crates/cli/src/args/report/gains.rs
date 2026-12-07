#![doc = r" Arguments that choose the realized-gains policy."]

use clap::{Args, ValueEnum};

use super::LotMethod;

#[doc = r" How realized gains cost each disposal."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum GainsMethod {
    #[doc = r" Consume the earliest acquisition first."]
    Fifo,
    #[doc = r" Consume the latest acquisition first."]
    Lifo,
    #[doc = r" Consume the highest unit cost first."]
    Hifo,
    #[doc = r" Consume the lowest unit cost first."]
    Lofo,
    #[doc = r" Cost each disposal at the average cost of its location's pooled position."]
    AverageCost,
    #[doc = r" Consume the lots saved with designation set; other disposals use --undesignated."]
    SpecificIdentification,
    #[doc = r" Cost every disposal of a period at that period's total average cost."]
    PeriodicAverage,
    #[doc = r" Cost each disposal as remaining portfolio cost times gross price over portfolio value."]
    PortfolioProportional,
    #[doc = r" Consume per disposal the lots that minimize tax at its price; needs --long-term."]
    TaxOptimized,
}

#[doc = r" Calendar period of a periodic average."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum PeriodArg {
    #[doc = r" Calendar months."]
    Month,
    #[doc = r" Calendar years."]
    Year,
}

#[doc = r" Which open lots a disposal may consume."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum ScopeArg {
    #[doc = r" Every open lot of the network's pool."]
    Pool,
    #[doc = r" Only lots held by the spending custody."]
    Custody,
}

#[doc = r" When a replacement must still be held to disallow a loss."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum HeldArg {
    #[doc = r" Every replacement acquired in the window counts."]
    Acquired,
    #[doc = r" Also limited to holdings at the end of the window."]
    WindowEnd,
}

#[doc = r" Holding period of a replacement that takes a disallowed loss."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum HoldingArg {
    #[doc = r" Its own acquisition time."]
    Own,
    #[doc = r" Also the time the replaced unit was held."]
    Inherited,
}

#[doc = r" How long-term holdings are taxed under tax-optimized selection."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum LongTermTaxArg {
    #[doc = r" Long-term gains are taxed at a reduced rate (e.g. US, Australia)."]
    ReducedRate,
    #[doc = r" Long-term gains are tax-exempt and long-term losses are non-deductible (e.g. Germany)."]
    Exempt,
}

#[doc = r" How Bitcoin fee legs are treated as disposals."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum FeePolicyArg {
    #[doc = r" Each Bitcoin fee leg is a separate taxable disposal."]
    SeparateDisposal,
    #[doc = r" Bitcoin fee legs are non-taxable non-cessions whose basis stays in remaining inventory."]
    NonCession,
}

#[doc = r" How lots transition across a dated policy cutover."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum CutoverModeArg {
    #[doc = r" Carry open lots into the new policy (default)."]
    CarryOver,
    #[doc = r" Segregate pre-cutover lots in a grandfathered FIFO pool isolated from the new policy."]
    Segregate,
}

#[doc = r" Gains policy building-block flags excluding `--tz`."]
#[derive(Args, Default, Clone)]
pub(crate) struct GainsPolicyRuleArgs {
    #[doc = r" Order for disposals without a designation under specific-identification [default: fifo]."]
    #[arg(long, value_enum, value_name = "METHOD")]
    pub undesignated: Option<LotMethod>,
    #[doc = r" Averaging period of periodic-average [default: year]."]
    #[arg(long, value_enum, value_name = "PERIOD")]
    pub period: Option<PeriodArg>,
    #[doc = r" Holding length from which a lot is long-term under tax-optimized, such as more-than:1y or at-least:12m."]
    #[arg(long, value_name = "THRESHOLD")]
    pub long_term: Option<String>,
    #[doc = r" Long-term tax treatment under tax-optimized [default: reduced-rate]."]
    #[arg(long, value_enum, value_name = "MODE")]
    pub long_term_tax: Option<LongTermTaxArg>,
    #[doc = r" How Bitcoin fee legs are treated as disposals [default: separate-disposal, or non-cession for portfolio-proportional]."]
    #[arg(long, value_enum, value_name = "POLICY")]
    pub fee_policy: Option<FeePolicyArg>,
    #[doc = r" Lots a disposal may consume [default: pool]. Choose custody to keep lots by spending location. Periodic-average, portfolio-proportional and --match require pool."]
    #[arg(long, value_enum, value_name = "SCOPE")]
    pub scope: Option<ScopeArg>,
    #[doc = r" Match acquisitions before ordinary lot selection (fifo, lifo, hifo, lofo or average-cost). Repeat in priority order using same-day, days-after:N or days-before:N. Requires pool scope and conflicts with --loss-deferral."]
    #[arg(long = "match", value_name = "RULE")]
    pub matching: Vec<String>,
    #[doc = r" Disallow losses on units replaced within BEFORE days before to AFTER days after the disposal. Use with lot methods, specific-identification or tax-optimized. Conflicts with --match."]
    #[arg(long, value_name = "BEFORE:AFTER")]
    pub loss_deferral: Option<String>,
    #[doc = r" When a replacement must still be held under --loss-deferral [default: acquired]."]
    #[arg(long, value_enum, value_name = "TEST")]
    pub replacement_held: Option<HeldArg>,
    #[doc = r" Holding period of a replacement under --loss-deferral [default: own]."]
    #[arg(long, value_enum, value_name = "PERIOD")]
    pub holding_period: Option<HoldingArg>,
}

impl GainsPolicyRuleArgs {
    #[doc = r" Builds `GainsPolicyArgs` with an explicit time zone only when a rule or method override is active."]
    pub(crate) fn into_policy_args(
        self,
        method: Option<GainsMethod>,
        tz: Option<String>,
    ) -> GainsPolicyArgs {
        let active = method.is_some()
            || self.undesignated.is_some()
            || self.period.is_some()
            || self.long_term.is_some()
            || self.long_term_tax.is_some()
            || self.fee_policy.is_some()
            || self.scope.is_some()
            || !self.matching.is_empty()
            || self.loss_deferral.is_some()
            || self.replacement_held.is_some()
            || self.holding_period.is_some();
        GainsPolicyArgs {
            undesignated: self.undesignated,
            period: self.period,
            long_term: self.long_term,
            long_term_tax: self.long_term_tax,
            fee_policy: self.fee_policy,
            scope: self.scope,
            matching: self.matching,
            loss_deferral: self.loss_deferral,
            replacement_held: self.replacement_held,
            holding_period: self.holding_period,
            tz: if active { tz } else { None },
        }
    }
}

#[doc = r" Gains policy building blocks besides the method."]
#[derive(Args, Default)]
pub(crate) struct GainsPolicyArgs {
    #[doc = r" Order for disposals without a designation under specific-identification [default: fifo]."]
    #[arg(long, value_enum, value_name = "METHOD")]
    pub undesignated: Option<LotMethod>,
    #[doc = r" Averaging period of periodic-average [default: year]."]
    #[arg(long, value_enum, value_name = "PERIOD")]
    pub period: Option<PeriodArg>,
    #[doc = r" Holding length from which a lot is long-term under tax-optimized, such as more-than:1y or at-least:12m."]
    #[arg(long, value_name = "THRESHOLD")]
    pub long_term: Option<String>,
    #[doc = r" Long-term tax treatment under tax-optimized [default: reduced-rate]."]
    #[arg(long, value_enum, value_name = "MODE")]
    pub long_term_tax: Option<LongTermTaxArg>,
    #[doc = r" How Bitcoin fee legs are treated as disposals [default: separate-disposal, or non-cession for portfolio-proportional]."]
    #[arg(long, value_enum, value_name = "POLICY")]
    pub fee_policy: Option<FeePolicyArg>,
    #[doc = r" Lots a disposal may consume [default: pool]. Choose custody to keep lots by spending location. Periodic-average, portfolio-proportional and --match require pool."]
    #[arg(long, value_enum, value_name = "SCOPE")]
    pub scope: Option<ScopeArg>,
    #[doc = r" Match acquisitions before ordinary lot selection (fifo, lifo, hifo, lofo or average-cost). Repeat in priority order using same-day, days-after:N or days-before:N. Requires pool scope and conflicts with --loss-deferral."]
    #[arg(long = "match", value_name = "RULE")]
    pub matching: Vec<String>,
    #[doc = r" Disallow losses on units replaced within BEFORE days before to AFTER days after the disposal. Use with lot methods, specific-identification or tax-optimized. Conflicts with --match."]
    #[arg(long, value_name = "BEFORE:AFTER")]
    pub loss_deferral: Option<String>,
    #[doc = r" When a replacement must still be held under --loss-deferral [default: acquired]."]
    #[arg(long, value_enum, value_name = "TEST")]
    pub replacement_held: Option<HeldArg>,
    #[doc = r" Holding period of a replacement under --loss-deferral [default: own]."]
    #[arg(long, value_enum, value_name = "PERIOD")]
    pub holding_period: Option<HoldingArg>,
    #[doc = r" Time zone of the policy's calendar days and periods: UTC, signed HH:MM or IANA name [default: UTC]."]
    #[arg(long, allow_hyphen_values = true, value_name = "ZONE")]
    pub tz: Option<String>,
}

impl GainsPolicyArgs {
    #[doc = r" Whether any building block was given."]
    pub(crate) fn any(&self) -> bool {
        self.any_non_tz() || self.tz.is_some()
    }

    #[doc = r" Whether any building block other than `--tz` was given."]
    pub(crate) fn any_non_tz(&self) -> bool {
        self.undesignated.is_some()
            || self.period.is_some()
            || self.long_term.is_some()
            || self.long_term_tax.is_some()
            || self.fee_policy.is_some()
            || self.scope.is_some()
            || !self.matching.is_empty()
            || self.loss_deferral.is_some()
            || self.replacement_held.is_some()
            || self.holding_period.is_some()
    }
}
