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

use crate::auth::session_lock::SessionLock;
use anyhow::Result;
use std::sync::Arc;

#[async_trait::async_trait]
pub trait SessionStorage: Send + Sync {
    async fn load(&self) -> Result<Option<Vec<u8>>>;
    async fn save(&self, data: &[u8]) -> Result<()>;
    async fn exists(&self) -> bool;
    async fn delete(&self) -> Result<()>;

    /// The lock shared with the other processes using this storage, if any.
    ///
    /// `None` means that this process is the only one using it, so the session
    /// kept in memory is always the latest one.
    fn cross_process_lock(&self) -> Option<Arc<dyn SessionLock>> {
        None
    }
}
