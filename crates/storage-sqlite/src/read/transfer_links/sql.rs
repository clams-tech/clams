#![doc = "The source-fact projection and active transfer account overlay shared by journal SQL reads."]

pub(super) fn facts_cte() -> &'static str {
    "WITH link_endpoints AS (
        SELECT id,0 direction,from_journal journal_id,from_line line_id FROM main.transfer_links WHERE (?1 IS NULL OR id>=?1) AND (?2 IS NULL OR id<=?2)
        UNION ALL SELECT id,1,to_journal,to_line FROM main.transfer_links WHERE (?1 IS NULL OR id>=?1) AND (?2 IS NULL OR id<=?2)
    ), link_facts AS (
        SELECT e.id,e.direction,p.journal_key,e.line_id,
            COALESCE(a.account_id,p.account_id) account_id,i.connection_id,i.kind instrument_kind,i.provider_key,p.asset_id,p.side,
            p.amount_mantissa,p.precision,p.role ledger_role,COALESCE(m.excluded,0) excluded,
            a.line_id IS NOT NULL overridden,j.unit_kind,j.timestamp_seconds,j.timestamp_nanos,
            g.network,COALESCE(ca.account_id,c.account_id) custody_account,ci.connection_id custody_connection,
            EXISTS(SELECT 1 FROM journals peer WHERE peer.unit_kind=j.unit_kind
                AND substr(peer.unit_key,-16)=substr(j.unit_key,-16)
                AND peer.unit_key=j.unit_key AND peer.journal_key<>j.journal_key) unit_has_peers,config.record_json,
            source.network reported_network,p.account_id raw_account_id,j.link_key IS NOT NULL linked
        FROM link_endpoints e LEFT JOIN journals j ON j.journal_id=e.journal_id
        LEFT JOIN posting_lines l ON l.line_id=e.line_id
        LEFT JOIN postings p ON p.journal_key=j.journal_key AND p.line_key=l.line_key
        LEFT JOIN instruments i ON i.instrument_key=p.instrument_key
        LEFT JOIN main.event_metadata m ON m.event_id=j.canonical_entity_id
        LEFT JOIN main.journal_account_adjustments a ON a.event_id=j.canonical_entity_id
            AND a.journal_id=j.journal_id AND a.line_id=e.line_id
        LEFT JOIN generation_sources g ON g.connection_id=i.connection_id
        LEFT JOIN main.catalogue_connection_configurations config ON config.id=i.connection_id
        LEFT JOIN main.connections source ON source.id=i.connection_id
        LEFT JOIN postings c ON c.journal_key=j.journal_key AND c.asset_id=p.asset_id AND c.side<>p.side
        LEFT JOIN instruments ci ON ci.instrument_key=c.instrument_key
        LEFT JOIN posting_lines cl ON cl.line_key=c.line_key
        LEFT JOIN main.journal_account_adjustments ca ON ca.event_id=j.canonical_entity_id
            AND ca.journal_id=j.journal_id AND ca.line_id=cl.line_id
    )"
}

pub(crate) fn adjustments_cte(
    links: &[crate::api::transfer_links::ResolvedTransferLink],
) -> String {
    use clams_journal::decisions::TransferLinkStatus;
    let values = links
        .iter()
        .filter_map(|resolved| match resolved.status {
            TransferLinkStatus::Active(terms) => Some(format!(
                "(X'{}',X'{}')",
                resolved.link.id.simple(),
                terms.clearing_account.into_uuid().simple()
            )),
            TransferLinkStatus::Inactive(_) => None,
        })
        .collect::<Vec<_>>();
    let values = if values.is_empty() {
        "SELECT NULL,NULL WHERE 0".to_owned()
    } else {
        format!("VALUES {}", values.join(","))
    };
    format!("resolved_links(id,account_id) AS ({values}),
    link_endpoints AS (
        SELECT r.account_id,l.from_journal journal_id,l.from_line line_id FROM resolved_links r JOIN main.transfer_links l ON l.id=r.id
        UNION ALL SELECT r.account_id,l.to_journal,l.to_line FROM resolved_links r JOIN main.transfer_links l ON l.id=r.id
    ), link_accounts AS (
        SELECT j.canonical_entity_id event_id,e.journal_id,e.line_id,e.account_id
        FROM link_endpoints e JOIN journals j ON j.journal_id=e.journal_id
        JOIN posting_lines l ON l.line_id=e.line_id
        JOIN postings p ON p.journal_key=j.journal_key AND p.line_key=l.line_key
    ), effective_adjustments AS (
        SELECT event_id,journal_id,line_id,account_id FROM main.journal_account_adjustments
        UNION SELECT event_id,journal_id,line_id,account_id FROM link_accounts
    )")
}
