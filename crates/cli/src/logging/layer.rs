#![doc = r" The tracing layer that writes each event as one redacted plain-text line."]
#![doc = r""]
#![doc = r" A line reads `TIMESTAMP LEVEL run=RUN SPAN{fields}:SPAN: message field=value ...`. The"]
#![doc = r" message and every field pass through [`super::fields`] and [`super::scrub`] before they"]
#![doc = r" are written. Call sites record values with `%` (Display) or as plain strings and numbers,"]
#![doc = r" never with `?`, so a line never carries `Debug` output."]

use std::{
    error::Error,
    fmt,
    io::{self, Write as _},
    sync::Mutex,
    time::SystemTime,
};

use chrono::{DateTime, NaiveDate, Utc};
use tracing::{
    Event, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record},
};
use tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};

use super::{
    fields::{Treatment, treatment},
    files::DailyLog,
    level::LogLevel,
    mask::Masker,
    scrub::scrub,
};

#[doc = r" Where the layer writes and what it lets through."]
pub(super) struct LogLayer {
    run: String,
    level: LogLevel,
    masker: Masker,
    file: Option<Mutex<DailyLog>>,
    mirror: bool,
    failure: std::sync::Arc<Mutex<Option<io::Error>>>,
}

#[doc = r" The formatted fields of an open span."]
struct SpanFields(String);

impl LogLayer {
    pub(super) fn new(
        run: String,
        level: LogLevel,
        masker: Masker,
        file: Option<DailyLog>,
        mirror: bool,
    ) -> Self {
        Self {
            run,
            level,
            masker,
            file: file.map(Mutex::new),
            mirror,
            failure: std::sync::Arc::default(),
        }
    }

    #[doc = r" The first write failure, shared so the session can report it when the command ends."]
    pub(super) fn failure(&self) -> std::sync::Arc<Mutex<Option<io::Error>>> {
        std::sync::Arc::clone(&self.failure)
    }

    fn allows(&self, metadata: &Metadata<'_>) -> bool {
        if *metadata.level() == tracing::Level::TRACE {
            return false;
        }
        let threshold = if metadata.target().starts_with("clams") {
            self.level
        } else {
            self.level.max(LogLevel::Warn)
        };
        LogLevel::of(*metadata.level()) >= threshold
    }

    fn write(&self, day: NaiveDate, line: &str) {
        let mut result = Ok(());
        if let Some(file) = &self.file {
            let mut file = match file.lock() {
                Ok(file) => file,
                Err(poisoned) => poisoned.into_inner(),
            };
            result = file.append(day, line);
        }
        if self.mirror {
            let mirrored = io::stderr().lock().write_all(line.as_bytes());
            result = result.and(mirrored);
        }
        if let Err(error) = result {
            let mut failure = match self.failure.lock() {
                Ok(failure) => failure,
                Err(poisoned) => poisoned.into_inner(),
            };
            failure.get_or_insert(error);
        }
    }
}

impl<S> Layer<S> for LogLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn enabled(&self, metadata: &Metadata<'_>, _context: Context<'_, S>) -> bool {
        self.allows(metadata)
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let mut visitor = LineVisitor::new(&self.masker);
        attributes.record(&mut visitor);
        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(SpanFields(visitor.fields));
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let mut visitor = LineVisitor::new(&self.masker);
        values.record(&mut visitor);
        if let Some(span) = context.span(id)
            && let Some(fields) = span.extensions_mut().get_mut::<SpanFields>()
        {
            fields.0.push_str(&visitor.fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let now = DateTime::<Utc>::from(SystemTime::now());
        let timestamp = now.format("%Y-%m-%dT%H:%M:%S%.3fZ");
        let level = LogLevel::of(*event.metadata().level()).as_str();
        let mut line = format!("{timestamp} {level:<5} run={} ", self.run);
        if let Some(scope) = context.event_scope(event) {
            for span in scope.from_root() {
                line.push_str(span.name());
                if let Some(fields) = span.extensions().get::<SpanFields>()
                    && !fields.0.is_empty()
                {
                    line.push('{');
                    line.push_str(fields.0.trim_start());
                    line.push('}');
                }
                line.push(':');
            }
            line.push(' ');
        }
        let mut visitor = LineVisitor::new(&self.masker);
        event.record(&mut visitor);
        line.push_str(&visitor.message);
        line.push_str(&visitor.fields);
        line.push('\n');
        self.write(now.date_naive(), &line);
    }
}

#[doc = r" Collects an event's message and its redacted `name=value` fields."]
struct LineVisitor<'masker> {
    masker: &'masker Masker,
    message: String,
    fields: String,
}

impl<'masker> LineVisitor<'masker> {
    const fn new(masker: &'masker Masker) -> Self {
        Self {
            masker,
            message: String::new(),
            fields: String::new(),
        }
    }

    fn push(&mut self, name: &str, text: &str) {
        if name == "message" {
            self.message = one_line(&scrub(text, self.masker));
            return;
        }
        let value = match treatment(name) {
            Treatment::Visible => text.to_owned(),
            Treatment::Mask(kind) => self.masker.mask(kind, text),
            Treatment::Withhold => "<withheld>".to_owned(),
            Treatment::Scrub => scrub(text, self.masker),
        };
        self.fields.push(' ');
        self.fields.push_str(name);
        self.fields.push('=');
        self.fields.push_str(&quoted(&value));
    }
}

impl Visit for LineVisitor<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.push(field.name(), value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.push(field.name(), &value.to_string());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.push(field.name(), &value.to_string());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.push(field.name(), if value { "true" } else { "false" });
    }

    fn record_error(&mut self, field: &Field, value: &(dyn Error + 'static)) {
        self.push(field.name(), &error_chain(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.push(field.name(), &Rendered(value).to_string());
    }
}

#[doc = r" Renders a value recorded with `%`, whose `Debug` implementation is its `Display`."]
struct Rendered<'value>(&'value dyn fmt::Debug);

impl fmt::Display for Rendered<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.0, formatter)
    }
}

#[doc = r" Renders an error and each of its sources, outermost first, joined by `: `."]
pub(crate) fn error_chain(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.ends_with(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

fn one_line(text: &str) -> String {
    text.replace('\r', "\\r").replace('\n', "\\n")
}

fn quoted(value: &str) -> String {
    let single = one_line(value);
    if !single.is_empty()
        && !single
            .chars()
            .any(|character| character.is_whitespace() || matches!(character, '"' | '='))
    {
        return single;
    }
    format!("\"{}\"", single.replace('"', "\\\""))
}
