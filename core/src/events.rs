//! Event bus from the core to the UI layer. Events are JSON strings drained by
//! the UI through `nextEvent`. Never put tokens or secrets in events.

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::Value;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

struct Bus {
    tx: Sender<String>,
    rx: Mutex<Receiver<String>>,
}

static BUS: Lazy<Bus> = Lazy::new(|| {
    let (tx, rx) = channel();
    Bus { tx, rx: Mutex::new(rx) }
});

pub fn emit(event: Value) {
    let _ = BUS.tx.send(event.to_string());
}

/// Block up to `timeout_ms` for the next event.
pub fn next(timeout_ms: u64) -> Option<String> {
    let rx = BUS.rx.lock();
    match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
        Ok(e) => Some(e),
        Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => None,
    }
}
