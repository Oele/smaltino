//! Ending a call before it is done, by whoever asked for it.
//!
//! Dropping a call of the core ends its work, but not every caller can: a call from the web is
//! a promise by then, and Swift's bindings wait for its answer whatever becomes of the task
//! that asked. Nor does it tell whether it came in time, where a call does something at its end
//! that is not to be left halfway. Such a call is given a [`Stopper`].

use std::sync::{Mutex, MutexGuard, PoisonError};

use futures_util::future::{AbortHandle, AbortRegistration, Abortable};

use crate::{Error, Result};

/// Stops one call, given to it before it begins.
#[derive(Debug)]
pub struct Stopper {
    stop: AbortHandle,
    until: Mutex<Option<AbortRegistration>>,
    came: Mutex<Came>,
}

/// What came first: that it was stopped, or that what can be stopped was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    Neither,
    Stopped,
    Done,
}

impl Default for Stopper {
    fn default() -> Self {
        let (stop, until) = AbortHandle::new_pair();
        Self {
            stop,
            until: Mutex::new(Some(until)),
            came: Mutex::new(Came::Neither),
        }
    }
}

impl Stopper {
    fn came(&self) -> MutexGuard<'_, Came> {
        self.came.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the call, or has it end as it begins. False where that comes too late: the call is
    /// done, or writes by now what it is not to leave half written, and goes on to its end.
    pub fn stop(&self) -> bool {
        let mut came = self.came();
        if *came == Came::Done {
            return false;
        }
        *came = Came::Stopped;
        self.stop.abort();
        true
    }

    /// What `call` gives, unless it is stopped before that: then it is dropped there and then,
    /// with all it had under way, and this is [`Error::Stopped`]. Once this has given something,
    /// [`stop`](Self::stop) says that it comes too late.
    pub async fn unless_stopped<T>(&self, call: impl Future<Output = Result<T>>) -> Result<T> {
        let until = self
            .until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        // (Given to another call before: that one it stops.)
        let until = until.ok_or(Error::Stopped)?;
        let given = Abortable::new(call, until)
            .await
            .unwrap_or(Err(Error::Stopped))?;
        let mut came = self.came();
        // (Stopped while the call gave its answer: whoever stopped it was told that it was.)
        if *came == Came::Stopped {
            return Err(Error::Stopped);
        }
        *came = Came::Done;
        Ok(given)
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use super::*;

    #[tokio::test]
    async fn a_call_that_is_stopped_ends_there_and_lets_go() {
        let held = Arc::new(());
        let stopper = Arc::new(Stopper::default());
        let (begun, has_begun) = tokio::sync::oneshot::channel();
        let call = {
            let (held, stopper) = (Arc::clone(&held), Arc::clone(&stopper));
            tokio::spawn(async move {
                let long = async move {
                    begun.send(()).unwrap();
                    tokio::time::sleep(Duration::from_secs(3600)).await;
                    drop(held);
                    Ok(())
                };
                stopper.unless_stopped(long).await
            })
        };
        has_begun.await.unwrap();
        assert_eq!(Arc::strong_count(&held), 2);
        assert!(stopper.stop());
        assert!(matches!(call.await.unwrap(), Err(Error::Stopped)));
        assert_eq!(Arc::strong_count(&held), 1);

        // Stopped before it begins, it does nothing at all; and one that is done is done.
        let stopper = Stopper::default();
        assert!(stopper.stop());
        let never = stopper.unless_stopped(async { panic!("it was stopped") });
        assert!(matches!(never.await, Err::<(), _>(Error::Stopped)));
        let stopper = Stopper::default();
        assert_eq!(stopper.unless_stopped(async { Ok(7) }).await.unwrap(), 7);
        assert!(!stopper.stop());
    }

    /// Whoever stops it is told the truth, also at the last moment: either it was stopped and
    /// gives nothing, or it was done.
    #[tokio::test]
    async fn stopped_as_it_ends_it_gives_nothing_and_never_both() {
        let stopper = Stopper::default();
        let last = stopper.unless_stopped(async {
            assert!(stopper.stop(), "as the last of it is done");
            Ok(7)
        });
        assert!(matches!(last.await, Err(Error::Stopped)));
        assert!(stopper.stop(), "it was, and stays so");

        // One that went wrong by itself has done nothing that could not be stopped.
        let stopper = Stopper::default();
        let wrong = stopper.unless_stopped(async { Err::<(), _>(Error::BadEmojiZip) });
        assert!(matches!(wrong.await, Err(Error::BadEmojiZip)));
        assert!(stopper.stop());
    }
}
