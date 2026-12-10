#![doc = r" Per-call sandbox state: shared Wasmtime engine with an on-demand epoch ticker, memory and table bounds, cancellation, and stop classification."]

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use clams_journal::plugin::PluginId;
use clams_ledger::CancellationToken;
use wasmtime::{Config, Engine, ResourceLimiter, Trap};

use crate::error::{PluginError, redacted};
use crate::fetch::Fetchers;
use crate::limits::MAX_TABLE_ELEMENTS;

mod control;
pub use control::CallControl;

#[doc = r" Interval at which the on-demand epoch ticker advances running stores' epoch."]
const EPOCH_TICK: Duration = Duration::from_millis(25);

#[doc = r" Maximum retained bytes of unique outbound secrets recorded per plugin call."]
pub(crate) const MAX_RECORDED_SECRET_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy)]
struct TickerState {
    active_calls: usize,
    running: bool,
}

static TICKER: Mutex<TickerState> = Mutex::new(TickerState {
    active_calls: 0,
    running: false,
});

#[doc = r" Keeps the epoch ticker thread running while at least one WebAssembly store is active."]
pub(crate) struct ActiveCallGuard(());

impl ActiveCallGuard {
    pub(crate) fn enter(engine: &Engine) -> Result<Self, String> {
        let mut state = TICKER
            .lock()
            .or(Err("plugin epoch ticker lock poisoned".to_owned()))?;
        let next = state
            .active_calls
            .checked_add(1)
            .ok_or_else(|| "active plugin call count overflow".to_owned())?;
        state.active_calls = next;
        if !state.running {
            let ticker = engine.clone();
            match thread::Builder::new()
                .name("clams-plugin-epoch".to_owned())
                .spawn(move || run_epoch_ticker(&ticker))
            {
                Ok(_) => state.running = true,
                Err(error) => {
                    state.active_calls = state.active_calls.saturating_sub(1);
                    return Err(format!("could not start plugin epoch ticker: {error}"));
                }
            }
        }
        Ok(Self(()))
    }
}

impl Drop for ActiveCallGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = TICKER.lock() {
            state.active_calls = state.active_calls.saturating_sub(1);
        }
    }
}

fn run_epoch_ticker(engine: &Engine) {
    loop {
        thread::sleep(EPOCH_TICK);
        match TICKER.lock() {
            Ok(mut state) => {
                if state.active_calls == 0 {
                    state.running = false;
                    break;
                }
                drop(state);
                engine.increment_epoch();
            }
            Err(poisoned) => {
                drop(poisoned);
                break;
            }
        }
    }
}

#[doc = r" Why the sandbox stopped a call, recorded before the trap unwinds."]
#[derive(Clone)]
enum Stop {
    Memory,
    TableLimit,
    Origin(String),
    WallTime,
    Cancelled,
}

#[doc = r" Everything a plugin call's host side may touch: the approved origins and the bounds. No book data."]
pub(crate) struct CallState {
    fetchers: Fetchers,
    deadline: Instant,
    cancellation: CancellationToken,
    memory_bytes: usize,
    memory_used: usize,
    table_elements: usize,
    stop: Option<Stop>,
    secrets: BTreeSet<Vec<u8>>,
    secret_bytes: usize,
    _epoch_guard: ActiveCallGuard,
}

impl CallState {
    pub(crate) fn new(
        fetchers: Fetchers,
        wall_time: Duration,
        memory_bytes: usize,
        control: &CallControl,
        epoch_guard: ActiveCallGuard,
    ) -> Self {
        let wall_deadline = Instant::now()
            .checked_add(wall_time)
            .unwrap_or_else(Instant::now);
        let deadline = control
            .deadline()
            .map_or(wall_deadline, |caller| caller.min(wall_deadline));
        Self {
            fetchers,
            deadline,
            cancellation: control.cancellation().clone(),
            memory_bytes,
            memory_used: 0,
            table_elements: 0,
            stop: None,
            secrets: BTreeSet::new(),
            secret_bytes: 0,
            _epoch_guard: epoch_guard,
        }
    }

    pub(crate) const fn fetchers(&self) -> &Fetchers {
        &self.fetchers
    }

    pub(crate) const fn deadline(&self) -> Instant {
        self.deadline
    }

    pub(crate) const fn cancellation(&self) -> &CancellationToken {
        &self.cancellation
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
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

    pub(crate) fn record_secret_slices(&mut self, secrets: &[&[u8]]) {
        for &secret in secrets {
            if !secret.is_empty() && !self.secrets.contains(secret) {
                self.secrets.insert(secret.to_vec());
            }
        }
    }

    pub(crate) fn record_outbound_secrets(
        &mut self,
        secrets: Vec<Vec<u8>>,
    ) -> wasmtime::Result<()> {
        let limit = self.memory_bytes.min(MAX_RECORDED_SECRET_BYTES);
        for secret in secrets {
            if secret.is_empty() || self.secrets.contains(&secret) {
                continue;
            }
            let Some(next) = self
                .secret_bytes
                .checked_add(secret.len())
                .filter(|total| *total <= limit)
            else {
                self.stop = Some(Stop::Memory);
                return Err(wasmtime::Error::msg(
                    "the plugin exceeded its recorded secret memory bound",
                ));
            };
            self.secret_bytes = next;
            self.secrets.insert(secret);
        }
        Ok(())
    }

    pub(crate) fn take_secrets(&mut self) -> Vec<Vec<u8>> {
        self.secret_bytes = 0;
        std::mem::take(&mut self.secrets).into_iter().collect()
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
            Some(Stop::TableLimit) => PluginError::TableLimit {
                plugin,
                limit_elements: MAX_TABLE_ELEMENTS,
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
            None => {
                let slices: Vec<&[u8]> = self.secrets.iter().map(Vec::as_slice).collect();
                PluginError::Trap {
                    plugin,
                    message: redacted(&error.to_string(), &slices),
                }
            }
        }
    }

    fn refuse_memory_growth(&mut self) -> wasmtime::Result<bool> {
        self.stop = Some(Stop::Memory);
        Err(wasmtime::Error::msg("the plugin exceeded its memory bound"))
    }

    fn refuse_table_growth(&mut self) -> wasmtime::Result<bool> {
        self.stop = Some(Stop::TableLimit);
        Err(wasmtime::Error::msg(
            "the plugin exceeded its table element bound",
        ))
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
            None => self.refuse_memory_growth(),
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
            None => self.refuse_table_growth(),
        }
    }
}

#[doc = r" The single shared Wasmtime engine with epoch interruption enabled."]
pub(crate) fn shared_engine() -> Result<Engine, String> {
    static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let mut config = Config::new();
            config.epoch_interruption(true);
            Engine::new(&config).map_err(|error| error.to_string())
        })
        .clone()
}

