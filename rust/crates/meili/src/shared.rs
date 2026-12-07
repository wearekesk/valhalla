//! [`Shared`]: the C++ references between the matcher's parts (cost models -> state container,
//! transition model -> top-k origins, enlarged models -> removed origins).
//!
//! It behaves like `Rc<RefCell<T>>` (shared ownership, runtime-checked borrows that panic on a
//! conflict instead of blocking) but is `Send + Sync`, so a matcher can move between threads.
//! Borrows never block: they use `try_read`/`try_write`.

use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError};

#[derive(Debug, Default)]
pub struct Shared<T>(Arc<RwLock<T>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(RwLock::new(value)))
    }

    /// Shared borrow; panics if the value is mutably borrowed.
    pub fn borrow(&self) -> RwLockReadGuard<'_, T> {
        match self.0.try_read() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => panic!("meili: value already mutably borrowed"),
        }
    }

    /// Exclusive borrow; panics if the value is borrowed.
    pub fn borrow_mut(&self) -> RwLockWriteGuard<'_, T> {
        match self.0.try_write() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => panic!("meili: value already borrowed"),
        }
    }

    /// Whether both handles share one value (C++ `&a == &b`).
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
