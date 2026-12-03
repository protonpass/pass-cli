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

use crate::auth::session_lock::SessionLockGuard;
use crate::auth::store::PassSessionStore;
use crate::client::PassSessionKeyType;
use async_lock::{RwLock as AsyncRwLock, RwLockReadGuard, RwLockWriteGuard};
use muon::auth::Auth;
use muon::store::{ReplaceError, SessionRead, SessionStore, SessionWrite};
use parking_lot::RwLock;
use std::sync::Arc;

/// The muon [`SessionStore`] of a [`PassSessionStore`].
///
/// Guards are serialized in this process by an async lock, and between
/// processes by the storage's [`SessionLock`](crate::auth::SessionLock), if it
/// has one. With a cross-process lock, the guards reload the auth from the
/// storage once they hold it, and the write guards keep it until their change
/// is persisted.
pub struct PassMuonSessionStore {
    store: Arc<RwLock<PassSessionStore>>,
    lock: AsyncRwLock<()>,
}

impl PassMuonSessionStore {
    pub fn new(store: Arc<RwLock<PassSessionStore>>) -> Self {
        Self {
            store,
            lock: AsyncRwLock::new(()),
        }
    }

    fn snapshot(&self) -> PassSessionStore {
        self.store.read().clone()
    }

    #[cfg(test)]
    pub(crate) fn snapshot_for_tests(&self) -> PassSessionStore {
        self.snapshot()
    }
}

// The sessions are not printed on purpose, they hold tokens.
impl std::fmt::Debug for PassMuonSessionStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassMuonSessionStore")
            .finish_non_exhaustive()
    }
}

pub struct PassSessionReadGuard<'a> {
    auth: Auth,
    _guard: RwLockReadGuard<'a, ()>,
}

impl SessionRead for PassSessionReadGuard<'_> {
    fn auth(&self) -> &Auth {
        &self.auth
    }
}

pub struct PassSessionWriteGuard<'a> {
    owner: &'a PassMuonSessionStore,
    auth: Auth,
    epoch: u64,
    /// Shared with the persistence task, so it is only released once the
    /// change is stored, even if this guard is dropped before.
    file_lock: Arc<Option<SessionLockGuard>>,
    _guard: RwLockWriteGuard<'a, ()>,
}

impl SessionRead for PassSessionWriteGuard<'_> {
    fn auth(&self) -> &Auth {
        &self.auth
    }
}

impl SessionWrite for PassSessionWriteGuard<'_> {
    async fn replace(&mut self, auth: Auth) -> Result<(), ReplaceError> {
        if matches!(auth, Auth::None) {
            self.remove().await;
            return Ok(());
        }

        let store = self.owner.snapshot();
        store
            .commit_auth(self.epoch, Some(auth.clone()))
            .map_err(|_| ReplaceError::Removed)?;
        self.auth = auth;

        let _ = store.persist_holding(self.file_lock.clone()).await;
        Ok(())
    }

    async fn remove(&mut self) -> Option<Auth> {
        let store = self.owner.snapshot();
        let removed = store.commit_auth(self.epoch, None).ok()??;
        self.auth = Auth::None;

        let _ = store.persist_holding(self.file_lock.clone()).await;
        Some(removed)
    }
}

impl SessionStore for PassMuonSessionStore {
    type Key = PassSessionKeyType;

    type ReadGuard<'a> = PassSessionReadGuard<'a>;

    type WriteGuard<'a> = PassSessionWriteGuard<'a>;

    async fn read(&self, _key: &PassSessionKeyType) -> Self::ReadGuard<'_> {
        let guard = self.lock.read().await;
        let store = self.snapshot();
        if store.is_shared_between_processes() {
            let _file_lock = store.lock_shared().await;
            store.reload_auth().await;
        }
        PassSessionReadGuard {
            auth: store.current_auth(),
            _guard: guard,
        }
    }

    async fn write(&self, _key: &PassSessionKeyType) -> Self::WriteGuard<'_> {
        let guard = self.lock.write().await;
        let store = self.snapshot();
        let file_lock = store.lock_exclusive().await;
        store.reload_auth().await;
        PassSessionWriteGuard {
            owner: self,
            auth: store.current_auth(),
            epoch: store.auth_epoch(),
            file_lock: Arc::new(file_lock),
            _guard: guard,
        }
    }

    async fn keys(&self) -> Vec<PassSessionKeyType> {
        let store = self.snapshot();
        // The storage is replaced atomically, so it can be read without the lock.
        store.reload_auth().await;
        match store.current_auth() {
            Auth::None => Vec::new(),
            _ => vec![()],
        }
    }

    async fn remove_all(&self) {
        let store = self.snapshot();
        store.remove_all_auth();
        store.schedule_persist();
    }
}
