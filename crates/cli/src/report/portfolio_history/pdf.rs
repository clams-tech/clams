#![doc = "Portfolio history as PDF sections: the calendar and metric, then each network's fiat, lot method, coverage and samples."]

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
use clams_reports::document::Section;

use super::human::{ROW_HEADINGS, row};
use super::selection;
use crate::{
    args::report::PortfolioHistoryArgs,
    report::document::{fields, section, table},
};

#[doc = "The document title of a portfolio history PDF."]
pub(super) const TITLE: &str = "Bitcoin portfolio history";

#[doc = "The sections of a portfolio history PDF."]
pub(super) fn sections(
    receipts: &[PortfolioHistoryReceipt],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
) -> Vec<Section> {
    let mut sections = vec![section(
        "Calendar",
        vec![fields([
            ("Metric", selection::metric_name(args.metric).to_owned()),
            ("From (inclusive)", request.from.to_rfc3339()),
            ("To (inclusive)", request.to.to_rfc3339()),
            ("Interval", request.interval.as_str().to_owned()),
            ("Timezone", request.timezone.to_string()),
        ])],
    )];
    sections.extend(receipts.iter().map(|receipt| {
        let rows = receipt
            .report
            .samples
            .iter()
            .map(|sample| row(sample, receipt, args))
            .collect();
        section(
            format!("Network: {}", receipt.network),
            vec![
                fields([
                    ("Fiat", receipt.fiat.as_str().to_owned()),
                    ("Lot method", receipt.method.as_str().to_owned()),
                    (
                        "Source coverage",
                        receipt.generation.coverage.as_str().to_owned(),
                    ),
                ]),
                table(&ROW_HEADINGS, rows),
            ],
        )
    }));
    sections
}
