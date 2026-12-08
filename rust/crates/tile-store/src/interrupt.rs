//! Request-scoped interrupts for remote transfers.
//!
//! C++ gives every worker thread its own `GraphReader`, so `GraphReader::SetInterrupt` only ever
//! affects that worker's request. Rust readers are shared between requests, so the interrupt is
//! kept per calling thread: a request installs it on the thread it runs on, and
//! [`crate::blocking::BlockingAdapter`] carries it into the IO task that performs the fetch.

use std::cell::RefCell;
use std::future::Future;

use crate::config::Interrupt;

thread_local! {
    static CURRENT: RefCell<Option<Interrupt>> = const { RefCell::new(None) };
}

tokio::task_local! {
    static TASK: Option<Interrupt>;
}

/// Installs `interrupt` for fetches made from the calling thread (`None` clears it).
pub fn set_current(interrupt: Option<Interrupt>) {
    CURRENT.with(|c| *c.borrow_mut() = interrupt);
}

/// The interrupt installed on the calling thread.
#[must_use]
pub fn current() -> Option<Interrupt> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Runs `fut` with `interrupt` as the interrupt seen by [`task_current`].
pub fn scope<F: Future>(interrupt: Option<Interrupt>, fut: F) -> impl Future<Output = F::Output> {
    TASK.scope(interrupt, fut)
}

/// The interrupt of the request a remote transfer runs for: the task's scope when inside one,
/// else the calling thread's.
#[must_use]
pub fn task_current() -> Option<Interrupt> {
    TASK.try_with(Clone::clone).unwrap_or_else(|_| current())
}

/// Resolves once `interrupt` returns true (polled every 10 ms).
pub async fn wait(interrupt: Interrupt) {
    loop {
        if interrupt() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}
