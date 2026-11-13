#![doc = r" The tracing layer that records diagnostic spans."]

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Instant;

use super::fields::{
    ATTEMPT_FIELD, OPERATION_FIELD, OUTCOME_FIELD, PROVIDER_FIELD, ParsedFields, STAGE_FIELD,
    WORK_ITEMS_FIELD, accepts_metadata, valid_metadata_fields, valid_optional_fields,
};
use clams_diagnostics::{
    CollectionReason, Operation, Outcome, Provider, Reason, Record, Recorder, Stage,
};
use tracing::{
    Id, Metadata,
    span::{Attributes, Record as SpanRecord},
    subscriber::Interest,
};
use tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};

const MAX_OPEN_SPANS: usize = 256;

#[derive(Clone)]
pub(super) struct DiagnosticLayer {
    state: Arc<LayerState>,
}

struct LayerState {
    recorder: Recorder,
    open_spans: Arc<AtomicUsize>,
    span_limit_marked: AtomicBool,
}

#[derive(Clone)]
pub(super) struct OpenSpanCount(Arc<AtomicUsize>);

impl OpenSpanCount {
    pub(super) fn get(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

struct SpanState {
    span_id: u64,
    parent_id: Option<u64>,
    operation: Operation,
    stage: Stage,
    outcome: Option<Outcome>,
    provider: Option<Provider>,
    work_items: Option<u64>,
    attempt: Option<u32>,
    started: Instant,
    invalid: bool,
}

impl DiagnosticLayer {
    pub(super) fn new(recorder: Recorder) -> Self {
        Self {
            state: Arc::new(LayerState {
                recorder,
                open_spans: Arc::new(AtomicUsize::new(0)),
                span_limit_marked: AtomicBool::new(false),
            }),
        }
    }

    pub(super) fn open_span_count(&self) -> OpenSpanCount {
        OpenSpanCount(Arc::clone(&self.state.open_spans))
    }

    fn mark_incomplete(&self, reason: Reason) {
        self.state.recorder.mark_incomplete(reason);
    }

    fn admit_span(&self) -> bool {
        self.state
            .open_spans
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_add(1).filter(|next| *next <= MAX_OPEN_SPANS)
            })
            .is_ok()
    }

    fn reject_at_span_limit(&self) {
        if !self.state.span_limit_marked.swap(true, Ordering::AcqRel) {
            self.mark_incomplete(Reason::Collection(CollectionReason::SpanLimitReached));
        }
    }
}

impl<S> Layer<S> for DiagnosticLayer
where
    S: tracing::Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if accepts_metadata(metadata) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>, _ctx: Context<'_, S>) -> bool {
        accepts_metadata(metadata)
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let metadata = attributes.metadata();
        if !valid_metadata_fields(metadata) {
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            return;
        }

        let mut parsed = ParsedFields::default();
        attributes.record(&mut parsed);
        let (Some(operation), Some(stage)) = (parsed.operation, parsed.stage) else {
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            return;
        };
        if parsed.is_invalid() || !valid_optional_fields(operation, stage, &parsed) {
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            return;
        }
        if !self.admit_span() {
            self.reject_at_span_limit();
            return;
        }

        let parent_id = attributes
            .parent()
            .cloned()
            .or_else(|| ctx.current_span().id().cloned());
        let parent_id = parent_id.and_then(|parent| {
            ctx.span(&parent)
                .filter(|span| span.extensions().get::<SpanState>().is_some())
                .map(|span| span.id().into_u64())
        });
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanState {
                span_id: id.clone().into_u64(),
                parent_id,
                operation,
                stage,
                outcome: parsed.outcome,
                provider: parsed.provider,
                work_items: parsed.work_items,
                attempt: parsed.attempt,
                started: Instant::now(),
                invalid: false,
            });
        } else {
            self.state.open_spans.fetch_sub(1, Ordering::AcqRel);
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
        }
    }

    fn on_record(&self, id: &Id, values: &SpanRecord<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            return;
        };
        let mut extensions = span.extensions_mut();
        let Some(state) = extensions.get_mut::<SpanState>() else {
            return;
        };
        let mut parsed = ParsedFields::default();
        values.record(&mut parsed);
        if parsed.is_invalid()
            || parsed.seen & (OPERATION_FIELD | STAGE_FIELD) != 0
            || !valid_optional_fields(state.operation, state.stage, &parsed)
        {
            state.invalid = true;
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            return;
        }
        if parsed.seen & OUTCOME_FIELD != 0 {
            state.outcome = parsed.outcome;
        }
        if parsed.seen & PROVIDER_FIELD != 0 {
            state.provider = parsed.provider;
        }
        if parsed.seen & WORK_ITEMS_FIELD != 0 {
            state.work_items = parsed.work_items;
        }
        if parsed.seen & ATTEMPT_FIELD != 0 {
            state.attempt = parsed.attempt;
        }
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else {
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            return;
        };
        let state = span.extensions_mut().remove::<SpanState>();
        let Some(state) = state else {
            return;
        };
        self.state.open_spans.fetch_sub(1, Ordering::AcqRel);

        let outcome = if state.invalid {
            Outcome::Incomplete
        } else if let Some(outcome) = state.outcome {
            outcome
        } else {
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            Outcome::Incomplete
        };
        let duration_ns = u64::try_from(state.started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let record = Record::SpanClosed {
            span_id: state.span_id,
            parent_id: state.parent_id,
            operation: state.operation,
            stage: state.stage,
            outcome,
            end_elapsed_ns: self.state.recorder.elapsed_ns(),
            duration_ns,
            work_items: state.work_items,
            attempt: state.attempt,
            provider: state.provider,
        };
        if !self.state.recorder.try_record(record) {
            self.mark_incomplete(Reason::Collection(CollectionReason::QueueFull));
        }
    }
}
