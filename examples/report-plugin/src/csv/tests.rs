use super::*;
use crate::bindings::exports::clams::report::report::{
    Acquisition, Connection, NetworkGains, ReportStatus, TaxYear,
};

fn row(acquisition: Option<Acquisition>, matched_by: MatchedBy) -> GainRow {
    GainRow {
        disposal_id: "disposal-1".to_owned(),
        term: acquisition.as_ref().map(|_| "long".to_owned()),
        acquisition,
        asset: "BTC".to_owned(),
        quantity: "50000000.000".to_owned(),
        quantity_precision: 3,
        disposed_at: 1_741_996_800,
        disposed_date: "2025-03-15".to_owned(),
        leg: Leg::Principal,
        proceeds: Amount::Known("41000.00".to_owned()),
        cost_basis: Amount::Known("15000.00".to_owned()),
        gain: Amount::Known("26000.00".to_owned()),
        matched_by,
        designated_at: None,
        status: "complete".to_owned(),
        settlement: Settlement::Final,
        connections: vec![Connection {
            id: "conn-1".to_owned(),
            label: "Cold storage, \"vault\"".to_owned(),
        }],
        disallowed_loss: None,
        gross_proceeds: Amount::Known("41000.00".to_owned()),
        selling_expense: None,
        basis_adjustment: None,
        holding_period_start: None,
        holding_period_start_date: None,
        treatment: "taxable".to_owned(),
        grandfathered: false,
        activity_kind: "trade".to_owned(),
        note: None,
        rate_price: None,
        rate_source: None,
        portfolio: None,
        cost_method: "fifo".to_owned(),
        disposal_evidence: "journal:sell-1".to_owned(),
        tags: Vec::new(),
    }
}

fn input(rows: Vec<GainRow>) -> ReportInput {
    ReportInput {
        tax_year: TaxYear {
            year: 2025,
            first_day: "2025-01-01".to_owned(),
            last_day: "2025-12-31".to_owned(),
            start: 1_735_689_600,
            end: 1_767_225_600,
            time_zone: "UTC".to_owned(),
        },
        currency: "USD".to_owned(),
        precision: 2,
        cost_methods: vec!["fifo".to_owned()],
        options: Vec::new(),
        networks: vec![NetworkGains {
            network: "bitcoin".to_owned(),
            status: ReportStatus::Complete,
            rows,
            fee_cost: "0.00".to_owned(),
            disallowed_loss: "0.00".to_owned(),
            rate_gap_disposals: 0,
            provisional_disposals: 0,
            history_gaps: 0,
            asset: "BTC".to_owned(),
            quantity_precision: 3,
            opening_quantity: "50000000.000".to_owned(),
            opening_basis: Amount::Known("15000.00".to_owned()),
            acquired_quantity: "0.000".to_owned(),
            acquired_basis: Amount::Known("0.00".to_owned()),
            closing_quantity: "0.000".to_owned(),
            closing_basis: Amount::Known("0.00".to_owned()),
            unused_designations: Vec::new(),
        }],
        license: None,
        holdings: None,
        balance_sheet: None,
        journal_entries: None,
        lightning_pnl: None,
    }
}

const HEADER_LINE: &str = "network,disposal_id,disposed_date,leg,asset,quantity,acquisition_id,acquired_date,holding_period,matched_by,designated_at,proceeds,cost_basis,gain,status,settlement,connections\r\n";

#[test]
fn a_lot_row_is_written_with_its_acquisition_and_holding_period() {
    let lot = Acquisition {
        id: "lot-7".to_owned(),
        acquired_at: 1_672_531_200,
        acquired_date: "2023-01-01".to_owned(),
        evidence: "journal:buy-1".to_owned(),
    };
    let designated = GainRow {
        designated_at: Some(1_741_910_400),
        ..row(Some(lot), MatchedBy::Designation)
    };
    assert_eq!(
        render(&input(vec![designated])),
        format!(
            "{HEADER_LINE}bitcoin,disposal-1,2025-03-15,principal,BTC,50000000.000,lot-7,2023-01-01,long,designation,1741910400,41000.00,15000.00,26000.00,complete,final,\"Cold storage, \"\"vault\"\"\"\r\n"
        )
    );
}

#[test]
fn a_pooled_row_has_no_acquisition_or_holding_period_and_an_unknown_amount_is_empty() {
    let pooled = GainRow {
        leg: Leg::Fee,
        proceeds: Amount::Unknown,
        gain: Amount::Unknown,
        status: "missing_rate".to_owned(),
        settlement: Settlement::Provisional,
        connections: Vec::new(),
        ..row(None, MatchedBy::Pool)
    };
    assert_eq!(
        render(&input(vec![pooled])),
        format!(
            "{HEADER_LINE}bitcoin,disposal-1,2025-03-15,fee,BTC,50000000.000,,,,pool,,,15000.00,,missing_rate,provisional,\r\n"
        )
    );
}

#[test]
fn a_year_without_disposals_is_the_header_alone() {
    assert_eq!(render(&input(Vec::new())), HEADER_LINE);
}
