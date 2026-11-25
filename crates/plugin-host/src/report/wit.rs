#![doc = r" Host-side mirror of the `clams:report` WIT world in `wit/report.wit`: the shared shapes and output here, the input in its own module; wasmtime checks them against the plugin's export when it binds it."]

pub(crate) mod datasets;
pub(crate) mod input;
pub(crate) mod streaming;

use wasmtime::component::{ComponentType, Lift, Lower};

#[doc = r" `report.report-status`."]
#[derive(ComponentType, Lower, Clone, Copy)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum ReportStatus {
    #[component(name = "complete")]
    Complete,
    #[component(name = "incomplete")]
    Incomplete,
    #[component(name = "unknown")]
    Unknown,
}

#[doc = r" `report.leg`."]
#[derive(ComponentType, Lower, Clone, Copy)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum Leg {
    #[component(name = "principal")]
    Principal,
    #[component(name = "fee")]
    Fee,
}

#[doc = r" `report.amount`."]
#[derive(ComponentType, Lower)]
#[component(variant)]
pub(crate) enum Amount {
    #[component(name = "known")]
    Known(String),
    #[component(name = "unknown")]
    Unknown,
}

#[doc = r" `report.license`: a signed license and the current time."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct License {
    pub(crate) message: Vec<u8>,
    pub(crate) signature: Vec<u8>,
    pub(crate) now: i64,
}

#[doc = r" `report.file`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct File {
    pub(crate) name: String,
    #[component(name = "media-type")]
    pub(crate) media_type: String,
    pub(crate) contents: Vec<u8>,
}

#[doc = r" `report.field`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Field {
    pub(crate) label: String,
    pub(crate) value: String,
}

#[doc = r" `report.table`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Table {
    pub(crate) header: Vec<String>,
    pub(crate) rows: Vec<Vec<String>>,
}

#[doc = r" `report.block`."]
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum Block {
    #[component(name = "heading")]
    Heading(String),
    #[component(name = "paragraph")]
    Paragraph(String),
    #[component(name = "fields")]
    Fields(Vec<Field>),
    #[component(name = "table")]
    Table(Table),
}

#[doc = r" `report.section`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Section {
    pub(crate) heading: String,
    pub(crate) blocks: Vec<Block>,
}

#[doc = r" `report.document`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Document {
    pub(crate) title: String,
    pub(crate) sections: Vec<Section>,
}

#[doc = r" `report.report-output`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct ReportOutput {
    pub(crate) files: Vec<File>,
    pub(crate) document: Option<Document>,
}
