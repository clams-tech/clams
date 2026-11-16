#![doc = r" Per-call sandbox state: the total memory and table bounds, the wall-time watchdog, and the classification of a stopped call."]

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use clams_journal::plugin::PluginId;
use wasmtime::{Engine, ResourceLimiter, Trap};

use crate::error::PluginError;
use crate::fetch::OriginFetcher;
use crate::limits::MAX_TABLE_ELEMENTS;

#[doc = r" Why the sandbox stopped a call, recorded before the trap unwinds."]
#[derive(Clone)]
enum Stop {
    Memory,
    Origin(String),
}

#[doc = r" Everything a plugin call's host side may touch: the approved origins and the bounds. No book data."]
pub(crate) struct CallState {
    fetchers: Arc<[OriginFetcher]>,
    deadline: Instant,
    memory_bytes: usize,
    memory_used: usize,
    table_elements: usize,
    stop: Option<Stop>,
}

impl CallState {
    pub(crate) fn new(
        fetchers: Arc<[OriginFetcher]>,
        wall_time: Duration,
        memory_bytes: usize,
    ) -> Self {
        Self {
            fetchers,
            deadline: Instant::now()
                .checked_add(wall_time)
                .unwrap_or_else(Instant::now),
            memory_bytes,
            memory_used: 0,
            table_elements: 0,
            stop: None,
        }
    }

    pub(crate) fn fetchers(&self) -> &[OriginFetcher] {
        &self.fetchers
    }

    pub(crate) const fn deadline(&self) -> Instant {
        self.deadline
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

#[doc = r" Interrupts every running call of `engine` once `wall_time` passes; dropping the returned"]
#[doc = r" sender first disarms it."]
pub(crate) fn arm_watchdog(engine: &Engine, wall_time: Duration) -> mpsc::Sender<()> {
    let (disarm, disarmed) = mpsc::channel::<()>();
    let engine = engine.clone();
    thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) = disarmed.recv_timeout(wall_time) {
            engine.increment_epoch();
        }
    });
    disarm
}
