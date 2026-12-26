//! Ending a call before it is done, by whoever asked for it.
//!
//! Dropping a call of the core ends its work, but not every caller can: a call from the web is
//! a promise by then, and Swift's bindings wait for its answer whatever becomes of the task
//! that asked. Such a caller gives the call a [`Stopper`].

use std::sync::{Mutex, PoisonError};

use futures_util::future::{AbortHandle, AbortRegistration, Abortable};

use crate::{Error, Result};

/// Stops one call, given to it before it begins.
#[derive(Debug)]
pub struct Stopper {
    stop: AbortHandle,
    until: Mutex<Option<AbortRegistration>>,
}

impl Default for Stopper {
    fn default() -> Self {
        let (stop, until) = AbortHandle::new_pair();
        Self {
            stop,
            until: Mutex::new(Some(until)),
        }
    }
}

impl Stopper {
    /// Ends the call, or has it end as it begins.
    pub fn stop(&self) {
        self.stop.abort();
    }

    /// What `call` gives, unless it is stopped before that: then it is dropped there and then,
    /// with all it had under way, and this is [`Error::Stopped`].
    pub async fn unless_stopped<T>(&self, call: impl Future<Output = Result<T>>) -> Result<T> {
        let until = self
            .until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        // (Given to another call before: that one it stops.)
        let until = until.ok_or(Error::Stopped)?;
        Abortable::new(call, until)
            .await
            .unwrap_or(Err(Error::Stopped))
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
        stopper.stop();
        assert!(matches!(call.await.unwrap(), Err(Error::Stopped)));
        assert_eq!(Arc::strong_count(&held), 1);

        // Stopped before it begins, it does nothing at all; and one that is done is done.
        let stopper = Stopper::default();
        stopper.stop();
        let never = stopper.unless_stopped(async { panic!("it was stopped") });
        assert!(matches!(never.await, Err::<(), _>(Error::Stopped)));
        let stopper = Stopper::default();
        assert_eq!(stopper.unless_stopped(async { Ok(7) }).await.unwrap(), 7);
        stopper.stop();
    }
}
