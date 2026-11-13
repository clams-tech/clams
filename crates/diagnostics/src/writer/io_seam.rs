#![doc = r" Injectable file flush and sync operations for the event writer."]
use std::fs::File;
use std::io::{self, Write};

use super::finalization::FinalizationStage;
use crate::RunId;

#[doc = "Seam over the event-file durability calls and finalization progress of one capture."]
pub(crate) trait WriterIo: Send + Sync {
    #[doc = "Flushes buffered event bytes."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the flush failure."]
    fn flush_events(&self, events: &mut File) -> io::Result<()> {
        events.flush()
    }

    #[doc = "Makes the event file durable."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the synchronization failure."]
    fn sync_events(&self, events: &File) -> io::Result<()> {
        events.sync_all()
    }

    #[doc = "Observes that the writer reached a finalization stage."]
    fn finalization_stage(&self, _stage: FinalizationStage, _run_id: &RunId) {}
}

pub(crate) struct SystemIo;

impl WriterIo for SystemIo {}
