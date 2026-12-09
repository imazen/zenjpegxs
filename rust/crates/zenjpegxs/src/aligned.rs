//! Fallible aligned views over initialized Vec storage, without raw ownership.
use crate::{
    error::{Error, Result},
    unpack::zeros,
};
use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

pub(crate) trait Element: Default + Clone {}
impl Element for u16 {}
impl Element for i32 {}

pub(crate) struct Aligned<T: Element> {
    storage: Vec<T>,
    start: usize,
    len: usize,
}
impl<T: Element> Default for Aligned<T> {
    fn default() -> Self {
        Self {
            storage: Vec::new(),
            start: 0,
            len: 0,
        }
    }
}
impl<T: Element> Aligned<T> {
    pub(crate) fn zeroed(len: usize) -> Result<Self> {
        let size = core::mem::size_of::<T>();
        let extra = 64 / size - 1;
        let storage: Vec<T> = zeros(
            len.checked_add(extra)
                .ok_or_else(|| whereat::at!(Error::OutOfMemory))?,
        )?;
        let misalignment = storage.as_ptr().addr() % 64;
        let start = ((64 - misalignment) % 64) / size;
        Ok(Self {
            storage,
            start,
            len,
        })
    }
    pub(crate) fn resize_zeroed(&mut self, len: usize) -> Result<()> {
        if len <= self.storage.len().saturating_sub(self.start) {
            if len > self.len {
                self.storage[self.start + self.len..self.start + len].fill(T::default());
            }
            self.len = len;
        } else {
            let mut replacement = Self::zeroed(len)?;
            let copy = self.len.min(len);
            replacement[..copy].clone_from_slice(&self[..copy]);
            *self = replacement;
        }
        Ok(())
    }
}
impl<T: Element> Deref for Aligned<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.storage[self.start..self.start + self.len]
    }
}
impl<T: Element> DerefMut for Aligned<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.storage[self.start..self.start + self.len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn exercise<T: Element + PartialEq + core::fmt::Debug>(one: T) {
        for len in 0..=257 {
            let mut a = Aligned::<T>::zeroed(len).unwrap();
            assert_eq!(a.as_ptr().addr() % 64, 0);
            assert_eq!(a.len(), len);
            assert!(a.iter().all(|x| *x == T::default()));
            a.fill(one.clone());
            assert!(a.iter().all(|x| *x == one));
            assert!(a.storage[..a.start].iter().all(|x| *x == T::default()));
            assert!(
                a.storage[a.start + a.len..]
                    .iter()
                    .all(|x| *x == T::default())
            );
        }
        assert!(Aligned::<T>::zeroed(usize::MAX).is_err());
    }
    #[test]
    fn resizing_preserves_prefix_and_reinitializes_growth() {
        let mut a = Aligned::<u16>::zeroed(7).unwrap();
        a.fill(19);
        for len in [12, 4096, 3, 9, 8192] {
            let before = a.to_vec();
            a.resize_zeroed(len).unwrap();
            assert_eq!(a.as_ptr().addr() % 64, 0);
            assert_eq!(a.len(), len);
            let common = before.len().min(len);
            assert_eq!(a[..common], before[..common]);
            assert!(a[common..].iter().all(|&v| v == 0));
            a.fill(31);
        }
        let before = a.to_vec();
        assert!(a.resize_zeroed(usize::MAX).is_err());
        assert_eq!(&*a, before);
    }

    #[test]
    fn initialized_views_are_aligned_and_keep_padding_private() {
        exercise(1u16);
        exercise(-7i32);
    }
}
