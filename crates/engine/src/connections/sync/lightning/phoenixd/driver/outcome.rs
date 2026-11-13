#![doc = "Outcome handling of a Phoenixd drive: refresh, failure and finish."]

use super::super::super::{DriveCompletion, preserve_refresh_error};
use super::super::map_error;
use super::PhoenixdDrive;
use crate::{
    Engine,
    connections::PhoenixdConnectionError,
    connections::sync::{model, prepare::SourceDrive, run::FamilyDriveOutcome},
};

impl PhoenixdDrive {
    pub(super) fn refresh(&mut self, engine: &Engine) -> Result<(), PhoenixdConnectionError> {
        self.status = engine
            .read()?
            .phoenixd_sync_status(self.connection_id)?
            .ok_or(PhoenixdConnectionError::StaleSession)?;
        Ok(())
    }

    pub(super) const fn failure(
        &mut self,
        error: &PhoenixdConnectionError,
        prior_stop: Option<crate::connections::SyncStop>,
    ) -> DriveCompletion {
        if let PhoenixdConnectionError::SyncAdmission(admission) = error
            && let Some(stop) = super::super::super::stop_from_error(admission)
        {
            self.stop = Some(stop);
            return DriveCompletion::new(model::ConnectionSyncStatus::Limited, None);
        }
        self.stop = prior_stop;
        DriveCompletion::new(model::ConnectionSyncStatus::Failed, Some(map_error(error)))
    }

    pub(super) fn finish(self, completion: &DriveCompletion) -> FamilyDriveOutcome {
        let outcome = super::super::super::base_outcome(
            completion.row_status,
            model::ConnectionSyncFamilyDetail::Phoenixd {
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
        access: Option<&crate::connections::PhoenixdRuntimeAccess>,
        source: &mut SourceDrive<'_, '_>,
    ) -> FamilyDriveOutcome {
        loop {
            if let Some(completion) = self.step(engine, access, source) {
                return self.finish(&completion);
            }
        }
    }
}
