#![doc = r" Interrupt signal handling."]

use std::{
    io::{self, Write as _},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

#[doc = r" Installs the one process interrupt handler."]
#[doc = r""]
#[doc = r" A sync command cancels at the next safe boundary on the first interrupt and"]
#[doc = r" exits on the second. Every other command exits on the first interrupt."]
pub(crate) fn install(
    syncing: bool,
    cancellation: &clams_engine::CancellationToken,
    notice_lost: &Arc<AtomicBool>,
) -> Result<(), ctrlc::Error> {
    let hits = Arc::new(AtomicU8::new(0));
    let cancel = cancellation.clone();
    let lost = Arc::clone(notice_lost);
    ctrlc::set_handler(move || on_interrupt(syncing, &hits, &cancel, &lost))
}

fn on_interrupt(
    syncing: bool,
    hits: &AtomicU8,
    cancellation: &clams_engine::CancellationToken,
    notice_lost: &AtomicBool,
) {
    let hit = hits.fetch_add(1, Ordering::SeqCst);
    if syncing && hit == 0 {
        cancellation.cancel();
        let mut stderr = io::stderr();
        let wrote = writeln!(
            stderr,
            "Interrupt received; stopping at the next safe boundary. Press Ctrl-C again to exit now."
        );
        if wrote.is_err() {
            notice_lost.store(true, Ordering::SeqCst);
        }
        return;
    }
    crate::presentation::restore_terminal();
    let _wrote = writeln!(io::stderr(), "Interrupted.");
    std::process::exit(130);
}
