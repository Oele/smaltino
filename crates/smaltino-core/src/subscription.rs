use std::future::Future;

use matrix_sdk::{SendOutsideWasm, executor::JoinHandle};

/// A function the core calls with fresh data. Native targets call it from a runtime thread,
/// so there it must be thread-safe; in the browser everything runs on one thread.
#[cfg(not(target_family = "wasm"))]
pub type Callback<T> = Box<dyn Fn(T) + Send + Sync>;
#[cfg(target_family = "wasm")]
pub type Callback<T> = Box<dyn Fn(T)>;

/// Keeps a stream of updates flowing to a [`Callback`]; dropping it stops them.
#[derive(Debug)]
pub struct Subscription(JoinHandle<()>);

impl Subscription {
    pub(crate) fn spawn(task: impl Future<Output = ()> + SendOutsideWasm + 'static) -> Self {
        Self(matrix_sdk::executor::spawn(task))
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.0.abort();
    }
}
