//! Retained native workers; frame jobs borrow buffers and remain stack-owned.
use crate::error::{Error, Result};

#[derive(Default)]
pub(crate) struct Workers {
    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    pool: Option<std::panic::AssertUnwindSafe<rayon_core::ThreadPool>>,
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
            if self
                .pool
                .as_ref()
                .is_none_or(|p| p.current_num_threads() != threads)
            {
                let pool = rayon_core::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .map_err(|_| failure)?;
                // The caller restores/reset its owned arenas after a failed job.
                // Retain the pre-existing public sessions' unwind auto-traits.
                self.pool = Some(std::panic::AssertUnwindSafe(pool));
            }
            let pool = self.pool.as_ref().unwrap();
            return std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                pool.install(operation)
            }))
            .map_err(|_| failure)?;
        }
        #[cfg(any(not(feature = "std"), target_arch = "wasm32"))]
        let _ = (threads, failure);
        operation()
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
        contract::<crate::Encoder>();
        contract::<crate::Decoder>();
    }

    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    #[test]
    fn retained_workers_recover_after_failed_and_panicking_jobs() {
        use super::*;
        let mut workers = Workers::default();
        assert_eq!(
            workers.run(2, Error::InvalidBitstream, || Err::<(), _>(
                Error::BitstreamTooShort
            )),
            Err(Error::BitstreamTooShort)
        );
        assert_eq!(
            workers.run::<()>(2, Error::InvalidBitstream, || panic!(
                "worker recovery control"
            )),
            Err(Error::InvalidBitstream)
        );
        assert_eq!(
            workers.run(2, Error::InvalidBitstream, || Ok(join(|| 17, || 29))),
            Ok((17, 29))
        );
    }
}
