#![doc = "The source-fact projection and active transfer account overlay shared by journal SQL reads."]

pub(super) fn endpoint_fact_columns(line_expr: &str) -> String {
    format!(
        "p.journal_key,{line_expr}, \
        COALESCE(a.account_id,p.account_id) account_id,i.connection_id,i.kind instrument_kind,i.provider_key,p.asset_id,p.side, \
        p.amount_mantissa,p.precision,p.role ledger_role,COALESCE(m.excluded,0) excluded, \
        a.line_id IS NOT NULL overridden,j.unit_kind,j.timestamp_seconds,j.timestamp_nanos, \
        g.network,COALESCE(ca.account_id,m.custody_asset_account,c.account_id) custody_account,ci.connection_id custody_connection, \
        EXISTS(SELECT 1 FROM journals peer WHERE peer.unit_kind=j.unit_kind \
            AND peer.unit_key=j.unit_key AND peer.journal_key<>j.journal_key) unit_has_peers,config.record_json, \
        source.network reported_network,p.account_id raw_account_id,j.link_key IS NOT NULL linked,asset.code asset_code"
    )
}

pub(super) fn endpoint_fact_tail_joins(line_expr: &str) -> String {
    format!(
        "LEFT JOIN main.event_metadata m ON m.event_id=j.canonical_entity_id \
        LEFT JOIN main.journal_account_adjustments a ON a.event_id=j.canonical_entity_id \
            AND a.journal_id=j.journal_id AND a.line_id={line_expr} \
        LEFT JOIN generation_sources g ON g.connection_id=i.connection_id \
        LEFT JOIN main.catalogue_connection_configurations config ON config.id=i.connection_id \
        LEFT JOIN main.connections source ON source.id=i.connection_id \
        LEFT JOIN postings c ON c.journal_key=j.journal_key AND c.asset_id=p.asset_id AND c.side<>p.side \
        LEFT JOIN instruments ci ON ci.instrument_key=c.instrument_key \
        LEFT JOIN posting_lines cl ON cl.line_key=c.line_key \
        LEFT JOIN main.journal_account_adjustments ca ON ca.event_id=j.canonical_entity_id \
            AND ca.journal_id=j.journal_id AND ca.line_id=cl.line_id \
        LEFT JOIN main.catalogue_assets asset ON asset.id=p.asset_id"
    )
}

pub(super) fn facts_cte() -> String {
    let columns = endpoint_fact_columns("e.line_id");
    let tail_joins = endpoint_fact_tail_joins("e.line_id");
    format!(
        "WITH link_endpoints AS (
            SELECT id,0 direction,from_journal journal_id,from_line line_id FROM main.transfer_links WHERE (?1 IS NULL OR id>=?1) AND (?2 IS NULL OR id<=?2)
            UNION ALL SELECT id,1,to_journal,to_line FROM main.transfer_links WHERE (?1 IS NULL OR id>=?1) AND (?2 IS NULL OR id<=?2)
        ), link_facts AS (
            SELECT e.id,e.direction,{columns}
            FROM link_endpoints e LEFT JOIN journals j ON j.journal_id=e.journal_id
            LEFT JOIN posting_lines l ON l.line_id=e.line_id
            LEFT JOIN postings p ON p.journal_key=j.journal_key AND p.line_key=l.line_key
            LEFT JOIN instruments i ON i.instrument_key=p.instrument_key
            {tail_joins}
        )"
    )
}

fn sql_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len().saturating_add(2));
    out.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            out.push('\'');
        }
        out.push(ch);
    }
    out.push('\'');
    out
}

pub(crate) fn adjustments_cte(
    links: &[crate::api::transfer_links::ResolvedTransferLink],
    custody_overlays: &[crate::custody::CustodyLineOverlay],
) -> String {
    use clams_journal::decisions::TransferLinkStatus;
    let link_values = links
        .iter()
        .filter_map(|resolved| match resolved.status {
            TransferLinkStatus::Active(terms) => Some(format!(
                "(X'{}',X'{}')",
                crate::codec::hex_lower(resolved.link.id.to_bytes()),
                crate::codec::hex_lower(terms.clearing_account.to_bytes())
            )),
            TransferLinkStatus::Inactive(_) => None,
        })
        .collect::<Vec<_>>();
    let link_values = if link_values.is_empty() {
        "SELECT NULL,NULL WHERE 0".to_owned()
    } else {
        format!("VALUES {}", link_values.join(","))
    };
    let custody_values = custody_overlays
        .iter()
        .map(|overlay| {
            format!(
                "({},{},{},X'{}')",
                sql_text(&overlay.event),
                sql_text(overlay.journal.as_str()),
                sql_text(overlay.line.as_str()),
                crate::codec::hex_lower(overlay.account.to_bytes())
            )
        })
        .collect::<Vec<_>>();
    let custody_values = if custody_values.is_empty() {
        "SELECT NULL,NULL,NULL,NULL WHERE 0".to_owned()
    } else {
        format!("VALUES {}", custody_values.join(","))
    };
    format!("resolved_links(id,account_id) AS ({link_values}),
    link_endpoints AS (
        SELECT r.account_id,l.from_journal journal_id,l.from_line line_id FROM resolved_links r CROSS JOIN main.transfer_links l ON l.id=r.id
        UNION ALL SELECT r.account_id,l.to_journal,l.to_line FROM resolved_links r CROSS JOIN main.transfer_links l ON l.id=r.id
    ), link_accounts AS (
        SELECT j.canonical_entity_id event_id,e.journal_id,e.line_id,e.account_id
        FROM link_endpoints e CROSS JOIN journals j ON j.journal_id=e.journal_id
        CROSS JOIN posting_lines l ON l.line_id=e.line_id
        CROSS JOIN postings p ON p.journal_key=j.journal_key AND p.line_key=l.line_key
    ), custody_accounts(event_id,journal_id,line_id,account_id) AS ({custody_values}),
    live_manual AS (
        SELECT a.event_id,a.journal_id,a.line_id,a.account_id
        FROM main.journal_account_adjustments a
        CROSS JOIN journals j ON j.journal_id=a.journal_id AND j.canonical_entity_id=a.event_id
        CROSS JOIN posting_lines l ON l.line_id=a.line_id
        CROSS JOIN postings p ON p.journal_key=j.journal_key AND p.line_key=l.line_key
    ), effective_adjustments AS (
        SELECT event_id,journal_id,line_id,account_id FROM live_manual
        UNION ALL
        SELECT c.event_id,c.journal_id,c.line_id,c.account_id FROM custody_accounts c
        WHERE NOT EXISTS (
            SELECT 1 FROM live_manual m
            WHERE m.event_id=c.event_id AND m.journal_id=c.journal_id AND m.line_id=c.line_id
        )
        UNION ALL
        SELECT l.event_id,l.journal_id,l.line_id,l.account_id FROM link_accounts l
        WHERE NOT EXISTS (
            SELECT 1 FROM live_manual m
            WHERE m.event_id=l.event_id AND m.journal_id=l.journal_id AND m.line_id=l.line_id
        )
        AND NOT EXISTS (
            SELECT 1 FROM custody_accounts c
            WHERE c.event_id=l.event_id AND c.journal_id=l.journal_id AND c.line_id=l.line_id
        )
    )")
}
