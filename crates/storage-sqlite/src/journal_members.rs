#![doc = "Builds the journal driver that lists the journals holding a posting of one account, connection or asset."]

use rusqlite::types::Value;

#[doc = "The posting column a member driver filters on."]
#[derive(Clone, Copy)]
pub(crate) enum MemberColumn {
    Account,
    Connection,
    Asset,
}

impl MemberColumn {
    const fn name(self) -> &'static str {
        match self {
            Self::Account => "account_id",
            Self::Connection => "connection_id",
            Self::Asset => "asset_id",
        }
    }
}

#[doc = "A `FROM` item that yields every journal `j` with a posting whose column equals the bound id, driven"]
#[doc = "from the postings index so a rare member never scans all journals. Binds the id as the next parameter."]
pub(crate) fn member_driver(column: MemberColumn, id: [u8; 16], values: &mut Vec<Value>) -> String {
    values.push(Value::Blob(id.to_vec()));
    format!(
        "(SELECT DISTINCT journal_key FROM postings WHERE {}=?{}) d JOIN journals j ON j.journal_key=d.journal_key",
        column.name(),
        values.len()
    )
}
