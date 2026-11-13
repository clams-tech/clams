#![doc = "One step of an NWC drive and its progress completion."]

use super::super::super::{DriveCompletion, begin_step};
use super::super::map_error;
use super::NwcDrive;
use crate::{
    Engine,
    connections::sync::{model, prepare::SourceDrive},
    connections::{NativeSyncProgress, SyncStop},
};

impl NwcDrive {
    pub(super) fn step(
        &mut self,
        engine: &mut Engine,
        source: &mut SourceDrive<'_, '_>,
    ) -> Option<DriveCompletion> {
        let slot = match begin_step(source, &mut self.stop) {
            Ok(slot) => slot,
            Err(completion) => return Some(*completion),
        };
        match self
            .session
            .step(engine, slot.completed_at, source.execution())
        {
            Ok(actual) => {
                self.progress = Some(actual);
                if let Err(error) = self.refresh(engine) {
                    let prior_stop = self.stop;
                    return Some(self.failure(&error, prior_stop));
                }
                Self::progress_completion(&mut self.stop, actual)
            }
            Err(failure) => {
                let refresh_error = self.refresh(engine).err().map(|error| map_error(&error));
                let prior_stop = self.stop;
                let mut completion = self.failure(&failure, prior_stop);
                completion.refresh_error = refresh_error;
                Some(completion)
            }
        }
    }

    fn progress_completion(
        stop: &mut Option<SyncStop>,
        progress: NativeSyncProgress,
    ) -> Option<DriveCompletion> {
        match progress {
            NativeSyncProgress::Advanced => None,
            NativeSyncProgress::TraversedPartial => Some(DriveCompletion::new(
                model::ConnectionSyncStatus::Completed,
                None,
            )),
            NativeSyncProgress::NetworkRequired => Some(DriveCompletion::new(
                model::ConnectionSyncStatus::Limited,
                Some(model::ConnectionSyncError::RuntimeAccessRequired),
            )),
            NativeSyncProgress::Cancelled => {
                *stop = Some(SyncStop::Cancelled);
                Some(DriveCompletion::new(
                    model::ConnectionSyncStatus::Limited,
                    None,
                ))
            }
        }
    }
}
