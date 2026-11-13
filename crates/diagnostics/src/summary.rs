#![doc = r" Capture summary aggregated from span and resource records."]
use serde::{Deserialize, Serialize};

use crate::{
    CaptureKind, CaptureState, CollectionReason, Operation, Outcome, Provider, Reason, Record,
    RunId, SampleSource, Stage,
};

#[doc = r" A single bounded aggregate row for a typed operation span."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpanSummary {
    #[doc = r" The allowlisted operation label."]
    pub operation: Operation,
    #[doc = r" The allowlisted stage label."]
    pub stage: Stage,
    #[doc = r" The bounded result classification."]
    pub outcome: Outcome,
    #[doc = r" The optional statically allowlisted provider."]
    pub provider: Option<Provider>,
    #[doc = r" Number of closed spans in this row."]
    pub count: u64,
    #[doc = r" Number of spans that supplied a work-item count."]
    pub work_items_observed: u64,
    #[doc = r" Sum of supplied work-item counts, absent when none were supplied."]
    pub work_items_total: Option<u64>,
    #[doc = r" Saturating sum of inclusive elapsed span durations in nanoseconds."]
    pub duration_ns_total: u64,
    #[doc = r" Maximum inclusive elapsed span duration in nanoseconds."]
    pub duration_ns_max: u64,
}

#[doc = r" Bounded CPU and resident-memory maxima for one sampled process role."]
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceRoleSummary {
    #[doc = r" Number of resource samples observed for this process role."]
    pub sample_count: u64,
    #[doc = r" Number of samples that included a CPU value."]
    pub cpu_sample_count: u64,
    #[doc = r" Maximum finite nonnegative CPU percentage reported by the sampler."]
    pub max_cpu_percent: Option<f32>,
    #[doc = r" Maximum resident-memory sample in bytes."]
    pub max_resident_bytes: Option<u64>,
}

#[doc = r" Resource aggregates for the target child and the sampling wrapper."]
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceSummary {
    #[doc = r" Aggregates for the child process being measured."]
    pub target: ResourceRoleSummary,
    #[doc = r" Aggregates for the local sampling wrapper."]
    pub wrapper: ResourceRoleSummary,
}

#[doc = r" The bounded summary written after one diagnostic stream finishes."]
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureSummary {
    #[doc = r" Version of this fixed summary schema."]
    pub schema_version: u8,
    #[doc = r" Number of records accepted by the writer for aggregation."]
    pub record_count: u64,
    #[doc = r" Bounded aggregation rows derived from span-close records."]
    pub span_rows: Vec<SpanSummary>,
    #[doc = r" Resource aggregates for resource-sampling captures."]
    pub resource: Option<ResourceSummary>,
}

impl CaptureSummary {
    pub(crate) const fn new(capture_kind: CaptureKind) -> Self {
        Self {
            schema_version: 1,
            record_count: 0,
            span_rows: Vec::new(),
            resource: match capture_kind {
                CaptureKind::Trace => None,
                CaptureKind::ResourceSampling => Some(ResourceSummary {
                    target: ResourceRoleSummary {
                        sample_count: 0,
                        cpu_sample_count: 0,
                        max_cpu_percent: None,
                        max_resident_bytes: None,
                    },
                    wrapper: ResourceRoleSummary {
                        sample_count: 0,
                        cpu_sample_count: 0,
                        max_cpu_percent: None,
                        max_resident_bytes: None,
                    },
                }),
            },
        }
    }

    pub(crate) fn add_record(&mut self, record: &Record) -> Result<(), Reason> {
        let mut overflow = false;
        saturating_add_assign(&mut self.record_count, 1, &mut overflow);
        match record {
            Record::SpanClosed {
                operation,
                stage,
                outcome,
                provider,
                duration_ns,
                work_items,
                ..
            } => {
                let row_index = self.span_rows.iter().position(|row| {
                    row.operation == *operation
                        && row.stage == *stage
                        && row.outcome == *outcome
                        && row.provider == *provider
                });
                let row_index = match row_index {
                    Some(index) => index,
                    None if self.span_rows.len() < 128 => {
                        self.span_rows.push(SpanSummary {
                            operation: *operation,
                            stage: *stage,
                            outcome: *outcome,
                            provider: *provider,
                            count: 0,
                            work_items_observed: 0,
                            work_items_total: None,
                            duration_ns_total: 0,
                            duration_ns_max: 0,
                        });
                        self.span_rows.len().saturating_sub(1)
                    }
                    None => return Err(Reason::Collection(CollectionReason::SummaryLimitReached)),
                };
                let Some(row) = self.span_rows.get_mut(row_index) else {
                    return Err(Reason::Collection(CollectionReason::CounterOverflow));
                };
                saturating_add_assign(&mut row.count, 1, &mut overflow);
                saturating_add_assign(&mut row.duration_ns_total, *duration_ns, &mut overflow);
                row.duration_ns_max = row.duration_ns_max.max(*duration_ns);
                if let Some(work_items) = work_items {
                    saturating_add_assign(&mut row.work_items_observed, 1, &mut overflow);
                    let mut total = row.work_items_total.unwrap_or(0);
                    saturating_add_assign(&mut total, *work_items, &mut overflow);
                    row.work_items_total = Some(total);
                }
            }
            Record::ResourceSample {
                source,
                cpu_percent,
                resident_bytes,
                ..
            } => {
                let Some(resource) = self.resource.as_mut() else {
                    return Err(Reason::Collection(CollectionReason::InvalidRecord));
                };
                let role = match source {
                    SampleSource::Target => &mut resource.target,
                    SampleSource::Wrapper => &mut resource.wrapper,
                };
                saturating_add_assign(&mut role.sample_count, 1, &mut overflow);
                if let Some(cpu_percent) = cpu_percent {
                    if !cpu_percent.is_finite() || *cpu_percent < 0.0 {
                        return Err(Reason::Collection(CollectionReason::InvalidRecord));
                    }
                    saturating_add_assign(&mut role.cpu_sample_count, 1, &mut overflow);
                    role.max_cpu_percent = Some(
                        role.max_cpu_percent
                            .map_or(*cpu_percent, |maximum| maximum.max(*cpu_percent)),
                    );
                }
                if let Some(resident_bytes) = resident_bytes {
                    role.max_resident_bytes = Some(
                        role.max_resident_bytes
                            .map_or(*resident_bytes, |maximum| maximum.max(*resident_bytes)),
                    );
                }
            }
        }
        if overflow {
            Err(Reason::Collection(CollectionReason::CounterOverflow))
        } else {
            Ok(())
        }
    }
}

fn saturating_add_assign(left: &mut u64, right: u64, overflow: &mut bool) {
    if let Some(total) = left.checked_add(right) {
        *left = total;
    } else {
        *left = u64::MAX;
        *overflow = true;
    }
}

#[doc = r" A safe, bounded view of the latest status and summary for one run."]
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureStatus {
    #[doc = r" The requested run identity."]
    pub run_id: RunId,
    #[doc = r" The capture kind recorded in the manifest, if available."]
    pub capture_kind: Option<CaptureKind>,
    #[doc = r" Current collection status; unavailable is never an empty success."]
    pub state: CaptureState,
    #[doc = r" Bounded safe reason codes; no filesystem errors or paths are exposed."]
    pub reasons: Vec<Reason>,
    #[doc = r" Number of records lost to queue or artifact limits."]
    pub dropped_records: u64,
    #[doc = r" Bytes currently reserved against retention for this run."]
    pub reserved_bytes: u64,
    #[doc = r" Event and summary artifact bytes recorded for this run."]
    pub artifact_bytes: u64,
    #[doc = r" Parsed bounded summary when a valid summary artifact is available."]
    pub summary: Option<CaptureSummary>,
}

impl CaptureStatus {
    pub(crate) fn unavailable(run_id: RunId, reason: Reason) -> Self {
        Self {
            run_id,
            capture_kind: None,
            state: CaptureState::Unavailable,
            reasons: vec![reason],
            dropped_records: 0,
            reserved_bytes: 0,
            artifact_bytes: 0,
            summary: None,
        }
    }
}
