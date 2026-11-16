#![doc = "Builds the SQL that finds journals and connections through the postings that name them."]

use rusqlite::types::Value;

#[doc = "The posting fact a member driver filters on."]
#[derive(Clone, Copy)]
pub(crate) enum MemberColumn {
    Account,
    Connection,
    Asset,
}

impl MemberColumn {
    fn predicate(self, parameter: usize) -> String {
        match self {
            Self::Account => format!("account_id=?{parameter}"),
            Self::Connection => of_connection("instrument_key", &format!("?{parameter}")),
            Self::Asset => format!("asset_id=?{parameter}"),
        }
    }
}

#[doc = "A predicate that holds when the posting instrument key `column` names an instrument of the"]
#[doc = "connection the SQL expression `id` gives. It seeks the connection's instruments, then the"]
#[doc = "postings index of each."]
pub(crate) fn of_connection(column: &str, id: &str) -> String {
    format!("{column} IN (SELECT instrument_key FROM instruments WHERE connection_id={id})")
}

#[doc = "A `WITH` item `ids(id)` naming once each connection whose instruments any posting names."]
#[doc = "It reads every instrument with one postings index seek each, never every posting."]
pub(crate) const POSTED_CONNECTIONS: &str = "ids(id) AS (SELECT DISTINCT i.connection_id FROM instruments i WHERE EXISTS(SELECT 1 FROM postings p WHERE p.instrument_key=i.instrument_key))";

#[doc = "How a member driver reaches the journals of its member."]
#[derive(Clone, Copy)]
pub(crate) enum MemberWalk {
    #[doc = "Collects the member's journals from the postings index, so a rare member never scans all"]
    #[doc = "journals. Every query reads the member's whole posting range."]
    Postings,
    #[doc = "Walks journals in time order from the query's own position and keeps each with a member"]
    #[doc = "posting, so a page stops once it is full. Pages that resume from a cursor use it: across a"]
    #[doc = "member's continuation pages it reads the journals after the first page once in total, where"]
    #[doc = "`Postings` would read the member's whole range again for every page."]
    Chronology,
}

impl MemberWalk {
    #[doc = "The walk for a page: `Chronology` when it resumes after an earlier page, else `Postings`."]
    pub(crate) const fn for_page(resumes: bool) -> Self {
        if resumes {
            Self::Chronology
        } else {
            Self::Postings
        }
    }
}

#[doc = "A `FROM` item that yields every journal `j` with a posting whose column equals the bound id, reached"]
#[doc = "by `walk`. Binds the id as the next parameter."]
pub(crate) fn member_driver(
    column: MemberColumn,
    id: [u8; 16],
    walk: MemberWalk,
    values: &mut Vec<Value>,
) -> String {
    values.push(Value::Blob(id.to_vec()));
    let predicate = column.predicate(values.len());
    match walk {
        MemberWalk::Postings => format!(
            "(SELECT * FROM journals WHERE journal_key IN (SELECT journal_key FROM postings WHERE {predicate})) j"
        ),
        MemberWalk::Chronology => format!(
            "(SELECT * FROM journals WHERE EXISTS(SELECT 1 FROM postings p WHERE p.journal_key=journals.journal_key AND p.{predicate})) j"
        ),
    }
}
