#![doc = "Execution and identity of one selected source over the original invocation."]

use super::super::model::ConnectionSyncInvocation;
use crate::connections::{ConnectionId, SyncExecution};

#[doc = " Execution and identity of one selected source over the original invocation."]
pub(in crate::connections::sync) struct SourceDrive<'a, 'cancel> {
    execution: &'a mut SyncExecution<'cancel>,
    connection_id: ConnectionId,
    invocation: ConnectionSyncInvocation,
}

impl<'a, 'cancel> SourceDrive<'a, 'cancel> {
    #[doc = " Selects this source in the caller's original execution."]
    pub(in crate::connections::sync) fn begin(
        execution: &'a mut SyncExecution<'cancel>,
        connection_id: ConnectionId,
        invocation: ConnectionSyncInvocation,
    ) -> Self {
        execution.begin_source(connection_id);
        Self {
            execution,
            connection_id,
            invocation,
        }
    }

    pub(in crate::connections::sync) const fn execution(&mut self) -> &mut SyncExecution<'cancel> {
        self.execution
    }

    pub(in crate::connections::sync) const fn connection_id(&self) -> ConnectionId {
        self.connection_id
    }

    pub(in crate::connections::sync) const fn invocation(&self) -> ConnectionSyncInvocation {
        self.invocation
    }
}
