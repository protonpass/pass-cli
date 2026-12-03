/*
 *  Copyright (c) 2026 Proton AG
 *  This file is part of Proton AG and Proton Pass.
 *
 *  Proton Pass is free software: you can redistribute it and/or modify
 *  it under the terms of the GNU General Public License as published by
 *  the Free Software Foundation, either version 3 of the License, or
 *  (at your option) any later version.
 *
 *  Proton Pass is distributed in the hope that it will be useful,
 *  but WITHOUT ANY WARRANTY; without even the implied warranty of
 *  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 *  GNU General Public License for more details.
 *
 *  You should have received a copy of the GNU General Public License
 *  along with Proton Pass.  If not, see <https://www.gnu.org/licenses/>.
 *
 */

use std::any::Any;

/// Holds a [`SessionLock`]. The lock is released when the guard is dropped.
pub struct SessionLockGuard(#[allow(dead_code)] Box<dyn Any + Send + Sync>);

impl SessionLockGuard {
    /// Wraps the value holding the lock. Its `Drop` must release the lock.
    pub fn new<T: Send + Sync + 'static>(holder: T) -> Self {
        Self(Box::new(holder))
    }
}

impl std::fmt::Debug for SessionLockGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionLockGuard").finish_non_exhaustive()
    }
}

/// A lock shared by every process using the same [`SessionStorage`](super::SessionStorage).
///
/// Exclusive holders may change the stored session; shared holders only read it.
/// Implementations should rely on locks the OS releases when the holder dies
/// (`flock`, `LockFileEx`), so a crashed process never leaves a stale lock.
///
/// Both futures must be cancel-safe: dropping one leaves no lock behind.
/// They should wait while the lock is busy, and only fail when the lock can
/// not be taken at all; the session store then continues without it.
#[async_trait::async_trait]
pub trait SessionLock: Send + Sync {
    async fn lock_shared(&self) -> anyhow::Result<SessionLockGuard>;
    async fn lock_exclusive(&self) -> anyhow::Result<SessionLockGuard>;
}
