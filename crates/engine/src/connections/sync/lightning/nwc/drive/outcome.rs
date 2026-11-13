#![doc = "Outcome handling of an NWC drive: refresh, failure and finish."]

use super::super::super::{DriveCompletion, preserve_refresh_error};
use super::NwcDrive;
use crate::{
    Engine,
    connections::sync::{model, prepare::SourceDrive, run::FamilyDriveOutcome},
    connections::{NwcConnectionError, SyncStop},
};

impl NwcDrive {
    pub(super) fn refresh(&mut self, engine: &Engine) -> Result<(), NwcConnectionError> {
        self.status = engine
            .read()?
            .nwc_sync_status(self.connection_id)?
            .ok_or(NwcConnectionError::StaleSession)?;
        Ok(())
    }

    pub(super) const fn failure(
        &mut self,
        error: &NwcConnectionError,
        prior_stop: Option<SyncStop>,
    ) -> DriveCompletion {
        if let NwcConnectionError::SyncAdmission(admission) = error
            && let Some(stop) = super::super::super::stop_from_error(admission)
        {
            self.stop = Some(stop);
            return DriveCompletion::new(model::ConnectionSyncStatus::Limited, None);
        }
        self.stop = prior_stop;
        DriveCompletion::new(
            model::ConnectionSyncStatus::Failed,
            Some(super::super::map_error(error)),
        )
    }

    pub(super) fn finish(self, completion: &DriveCompletion) -> FamilyDriveOutcome {
        let outcome = super::super::super::base_outcome(
            completion.row_status,
            model::ConnectionSyncFamilyDetail::Nwc {
                status: self.status,
                progress: self.progress,
            },
            self.stop,
            completion.error_code,
        );
        preserve_refresh_error(outcome, completion.refresh_error)
    }

    pub(super) fn run_steps(
        mut self,
        engine: &mut Engine,
        source: &mut SourceDrive<'_, '_>,
    ) -> FamilyDriveOutcome {
        loop {
            if let Some(completion) = self.step(engine, source) {
                return self.finish(&completion);
            }
        }
    }
}
