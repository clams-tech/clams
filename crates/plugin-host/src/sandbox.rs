#![doc = r" Per-call sandbox state: shared Wasmtime engine with a single periodic epoch ticker, memory and table bounds, cancellation, and stop classification."]

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use clams_journal::plugin::PluginId;
use wasmtime::{Config, Engine, ResourceLimiter, Trap};

use crate::error::PluginError;
use crate::fetch::Fetchers;
use crate::limits::MAX_TABLE_ELEMENTS;

#[doc = r" Interval at which the single shared epoch ticker advances every running store's epoch."]
const EPOCH_TICK: Duration = Duration::from_millis(25);

#[doc = r" Shared cancellation check invoked on epoch ticks and before HTTP requests."]
type CancelCheck = Arc<dyn Fn() -> bool + Send + Sync>;

#[doc = r" Caller-supplied cancellation and deadline control for one plugin call."]
#[derive(Clone, Default)]
pub struct CallControl {
    #[doc = r" Optional absolute deadline; the call stops at the earlier of this and its wall-time bound."]
    pub deadline: Option<Instant>,
    cancelled: Option<CancelCheck>,
}

impl CallControl {
    #[doc = r" Creates call control with an optional deadline and cancellation predicate."]
    #[must_use]
    pub fn new(
        deadline: Option<Instant>,
        cancelled: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    ) -> Self {
        Self {
            deadline,
            cancelled,
        }
    }
}

impl fmt::Debug for CallControl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CallControl")
            .field("deadline", &self.deadline)
            .field("has_cancellation", &self.cancelled.is_some())
            .finish()
    }
}

#[doc = r" Why the sandbox stopped a call, recorded before the trap unwinds."]
#[derive(Clone)]
enum Stop {
    Memory,
    Origin(String),
    WallTime,
    Cancelled,
}

#[doc = r" Everything a plugin call's host side may touch: the approved origins and the bounds. No book data."]
pub(crate) struct CallState {
    fetchers: Fetchers,
    deadline: Instant,
    cancelled: Option<CancelCheck>,
    memory_bytes: usize,
    memory_used: usize,
    table_elements: usize,
    stop: Option<Stop>,
}

impl CallState {
    pub(crate) fn new(
        fetchers: Fetchers,
        wall_time: Duration,
        memory_bytes: usize,
        control: &CallControl,
    ) -> Self {
        let wall_deadline = Instant::now()
            .checked_add(wall_time)
            .unwrap_or_else(Instant::now);
        let deadline = control
            .deadline
            .map_or(wall_deadline, |caller| caller.min(wall_deadline));
        Self {
            fetchers,
            deadline,
            cancelled: control.cancelled.clone(),
            memory_bytes,
            memory_used: 0,
            table_elements: 0,
            stop: None,
        }
    }

    pub(crate) const fn fetchers(&self) -> &Fetchers {
        &self.fetchers
    }

    pub(crate) const fn deadline(&self) -> Instant {
        self.deadline
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.as_ref().is_some_and(|check| check())
    }

    pub(crate) fn mark_cancelled(&mut self) {
        self.stop = Some(Stop::Cancelled);
    }

    pub(crate) fn mark_wall_time(&mut self) {
        self.stop = Some(Stop::WallTime);
    }

    pub(crate) fn refuse_origin(&mut self, origin: String) {
        self.stop = Some(Stop::Origin(origin));
    }

    #[doc = r" Names why a call that failed with `error` was stopped."]
    pub(crate) fn classify(
        &self,
        plugin: &PluginId,
        wall_time: Duration,
        error: &wasmtime::Error,
    ) -> PluginError {
        let plugin = plugin.clone();
        match self.stop.clone() {
            Some(Stop::Memory) => PluginError::Memory {
                plugin,
                limit_bytes: self.memory_bytes,
            },
            Some(Stop::Origin(origin)) => PluginError::OriginRefused { plugin, origin },
            Some(Stop::Cancelled) => PluginError::Cancelled { plugin },
            Some(Stop::WallTime) => PluginError::WallTime {
                plugin,
                limit: wall_time,
            },
            None if error.downcast_ref::<Trap>() == Some(&Trap::Interrupt) => {
                PluginError::WallTime {
                    plugin,
                    limit: wall_time,
                }
            }
            None => PluginError::Trap {
                plugin,
                message: error.to_string(),
            },
        }
    }

    fn refuse_growth(&mut self) -> wasmtime::Result<bool> {
        self.stop = Some(Stop::Memory);
        Err(wasmtime::Error::msg("the plugin exceeded its memory bound"))
    }
}

#[doc = r" The total across every memory or table after one grows from `current` to `desired`,"]
#[doc = r" or `None` past `bound`."]
fn grown_total(total: usize, current: usize, desired: usize, bound: usize) -> Option<usize> {
    total
        .checked_sub(current)
        .and_then(|others| others.checked_add(desired))
        .filter(|grown| *grown <= bound)
}

impl ResourceLimiter for CallState {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if maximum.is_some_and(|maximum| desired > maximum) {
            return Ok(false);
        }
        match grown_total(self.memory_used, current, desired, self.memory_bytes) {
            Some(total) => {
                self.memory_used = total;
                Ok(true)
            }
            None => self.refuse_growth(),
        }
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if maximum.is_some_and(|maximum| desired > maximum) {
            return Ok(false);
        }
        match grown_total(self.table_elements, current, desired, MAX_TABLE_ELEMENTS) {
            Some(total) => {
                self.table_elements = total;
                Ok(true)
            }
            None => self.refuse_growth(),
        }
    }
}

#[doc = r" The single shared Wasmtime engine with epoch interruption driven by one background ticker thread."]
pub(crate) fn shared_engine() -> Result<Engine, String> {
    static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let mut config = Config::new();
            config.epoch_interruption(true);
            let engine = Engine::new(&config).map_err(|error| error.to_string())?;
            let ticker = engine.clone();
            thread::Builder::new()
                .name("clams-plugin-epoch".to_owned())
                .spawn(move || {
                    loop {
                        thread::sleep(EPOCH_TICK);
                        ticker.increment_epoch();
                    }
                })
                .map_err(|error| format!("could not start plugin epoch ticker: {error}"))?;
            Ok(engine)
        })
        .clone()
}
