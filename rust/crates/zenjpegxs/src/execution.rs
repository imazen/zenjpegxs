//! Retained native workers; frame jobs borrow buffers and remain stack-owned.
use crate::error::{Error, Result};

#[derive(Default)]
pub(crate) struct Workers {
    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    pool: Option<std::panic::AssertUnwindSafe<native::Pool>>,
}
impl Workers {
    pub(crate) fn run<T: Send>(
        &mut self,
        threads: usize,
        failure: Error,
        operation: impl FnOnce() -> Result<T> + Send,
    ) -> Result<T> {
        #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
        if threads > 1 {
            // A host may put multiple codec stages in one bounded Rayon pool.
            // Reuse it when it fits this operation's maximum worker budget.
            if rayon_core::current_thread_index().is_some()
                && rayon_core::current_num_threads() <= threads
            {
                return std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation))
                    .map_err(|_| whereat::at!(failure))?;
            }
            if self
                .pool
                .as_ref()
                .is_none_or(|p| p.get().current_num_threads() != threads)
            {
                // Finish the previous pool before replacing its thread budget.
                drop(self.pool.take());
                let pool = native::Pool::new(threads, failure)?;
                // The caller restores/reset its owned arenas after a failed job.
                // Retain the pre-existing public sessions' unwind auto-traits.
                self.pool = Some(std::panic::AssertUnwindSafe(pool));
            }
            let pool = self.pool.as_ref().unwrap().get();
            return std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                pool.install(operation)
            }))
            .map_err(|_| whereat::at!(failure))?;
        }
        #[cfg(any(not(feature = "std"), target_arch = "wasm32"))]
        let _ = (threads, failure);
        operation()
    }
}

#[cfg(all(feature = "std", not(target_arch = "wasm32")))]
mod native {
    use super::{Error, Result};

    // Rayon signals shutdown on drop; retain join handles so session teardown
    // also waits for worker TLS destruction and epoch-collector finalization.
    pub(super) struct Pool {
        pool: Option<rayon_core::ThreadPool>,
        threads: Vec<std::thread::JoinHandle<()>>,
    }
    impl Pool {
        pub(super) fn new(count: usize, failure: Error) -> Result<Self> {
            let mut state = Self {
                pool: None,
                threads: Vec::new(),
            };
            state
                .threads
                .try_reserve_exact(count)
                .map_err(|_| whereat::at!(failure))?;
            let pool = rayon_core::ThreadPoolBuilder::new()
                .num_threads(count)
                .spawn_handler(|thread| {
                    let mut builder = std::thread::Builder::new();
                    if let Some(name) = thread.name() {
                        builder = builder.name(name.to_owned());
                    }
                    if let Some(size) = thread.stack_size() {
                        builder = builder.stack_size(size);
                    }
                    state.threads.push(builder.spawn(move || thread.run())?);
                    Ok(())
                })
                .build()
                .map_err(|_| whereat::at!(failure))?;
            // Every worker enters its scheduler before any frame can return.
            // This initializes the epoch/TLS state even on lightly loaded pools.
            pool.broadcast(|_| {
                let _ = rayon_core::yield_now();
            });
            state.pool = Some(pool);
            Ok(state)
        }
        pub(super) fn get(&self) -> &rayon_core::ThreadPool {
            self.pool.as_ref().unwrap()
        }
    }
    impl Drop for Pool {
        fn drop(&mut self) {
            // Drop the registry owner first so workers can finish their loops.
            drop(self.pool.take());
            for thread in self.threads.drain(..) {
                let _ = thread.join();
            }
        }
    }
}

pub(crate) fn join<A: Send, B: Send>(
    left: impl FnOnce() -> A + Send,
    right: impl FnOnce() -> B + Send,
) -> (A, B) {
    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    {
        rayon_core::join(left, right)
    }
    #[cfg(any(not(feature = "std"), target_arch = "wasm32"))]
    {
        (left(), right())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sessions_retain_send_sync_and_unwind_contracts() {
        fn contract<T: Send + Sync + core::panic::UnwindSafe + core::panic::RefUnwindSafe>() {}
        contract::<crate::EncoderSession>();
        contract::<crate::Decoder>();
    }

    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    #[test]
    fn caller_pool_is_reused_only_within_the_requested_budget() {
        let host = rayon_core::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        host.install(|| {
            let mut workers = super::Workers::default();
            assert_eq!(
                workers
                    .run(4, super::Error::BadParameter, || Ok(
                        rayon_core::current_num_threads()
                    ))
                    .unwrap(),
                2
            );
            assert!(workers.pool.is_none());
            let failure: crate::error::Result<()> =
                workers.run(4, super::Error::BadParameter, || {
                    panic!("host-pool job failure")
                });
            assert!(matches!(failure, Err(e) if matches!(e.error(), super::Error::BadParameter)));
            assert_eq!(
                workers
                    .run(4, super::Error::BadParameter, || Ok(17))
                    .unwrap(),
                17
            );
        });
        let host = rayon_core::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        host.install(|| {
            let mut workers = super::Workers::default();
            assert_eq!(
                workers
                    .run(2, super::Error::BadParameter, || Ok(
                        rayon_core::current_num_threads()
                    ))
                    .unwrap(),
                2
            );
            assert!(workers.pool.is_some());
        });
    }

    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    #[test]
    fn worker_tls_finishes_before_replacement_and_drop_return() {
        use super::*;
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        struct Finished(Arc<AtomicUsize>);
        impl Drop for Finished {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        std::thread_local! {
            static FINISHED: std::cell::RefCell<Option<Finished>> = const { std::cell::RefCell::new(None) };
        }
        let finished = Arc::new(AtomicUsize::new(0));
        let mut workers = Workers::default();
        for count in [2, 4] {
            workers
                .run(count, Error::InvalidBitstream, || {
                    rayon_core::broadcast(|_| {
                        FINISHED.with(|slot| {
                            assert!(slot.borrow().is_none());
                            *slot.borrow_mut() = Some(Finished(finished.clone()));
                        });
                    });
                    Ok(())
                })
                .unwrap();
            assert_eq!(
                finished.load(Ordering::SeqCst),
                if count == 2 { 0 } else { 2 }
            );
        }
        drop(workers);
        assert_eq!(finished.load(Ordering::SeqCst), 6);
    }

    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    #[test]
    fn retained_workers_recover_after_failed_and_panicking_jobs() {
        use super::*;
        let mut workers = Workers::default();
        assert_eq!(
            workers.run(2, Error::InvalidBitstream, || {
                Err::<(), _>(whereat::at!(Error::BitstreamTooShort))
            }),
            crate::error::located(Error::BitstreamTooShort)
        );
        assert_eq!(
            workers.run::<()>(2, Error::InvalidBitstream, || panic!(
                "worker recovery control"
            )),
            crate::error::located(Error::InvalidBitstream)
        );
        assert_eq!(
            workers.run(2, Error::InvalidBitstream, || Ok(join(|| 17, || 29))),
            Ok((17, 29))
        );
    }
}
