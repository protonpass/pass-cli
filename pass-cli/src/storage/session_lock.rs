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

use anyhow::{Context, Result};
use pass::auth::{SessionLock, SessionLockGuard};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MIN_RETRY_DELAY: Duration = Duration::from_millis(2);
const MAX_RETRY_DELAY: Duration = Duration::from_millis(100);
const FIRST_WAIT_WARNING: Duration = Duration::from_secs(10);
const WAIT_WARNING_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
enum Mode {
    Shared,
    Exclusive,
}

pub struct FileSessionLock {
    path: PathBuf,
}

impl FileSessionLock {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    async fn acquire(&self, mode: Mode) -> Result<SessionLockGuard> {
        let started = Instant::now();
        let mut next_warning = FIRST_WAIT_WARNING;
        let mut delay = MIN_RETRY_DELAY;
        let mut file = open_lock_file(&self.path)?;

        loop {
            match try_lock(&file, mode) {
                Ok(()) => {
                    let locked = LockedFile(file);
                    if is_current(&locked.0, &self.path) {
                        return Ok(SessionLockGuard::new(locked));
                    }
                    // The lock file was removed or replaced while we waited for it
                    // (for example by a logout): lock the one now at the path.
                    drop(locked);
                    file = open_lock_file(&self.path)?;
                    continue;
                }
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(TryLockError::Error(e)) => {
                    return Err(e).with_context(|| {
                        format!("Error locking session lock file {}", self.path.display())
                    });
                }
            }

            let waited = started.elapsed();
            if waited >= next_warning {
                warn!(
                    "Waited {}s for another pass-cli process to release the session lock ({:?})",
                    waited.as_secs(),
                    mode
                );
                next_warning += WAIT_WARNING_INTERVAL;
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(MAX_RETRY_DELAY);
        }
    }
}

#[async_trait::async_trait]
impl SessionLock for FileSessionLock {
    async fn lock_shared(&self) -> Result<SessionLockGuard> {
        self.acquire(Mode::Shared).await
    }

    async fn lock_exclusive(&self) -> Result<SessionLockGuard> {
        self.acquire(Mode::Exclusive).await
    }
}

struct LockedFile(File);

impl Drop for LockedFile {
    fn drop(&mut self) {
        if let Err(e) = self.0.unlock() {
            warn!("Error releasing the session lock: {e}");
        }
    }
}

fn try_lock(file: &File, mode: Mode) -> Result<(), TryLockError> {
    match mode {
        Mode::Shared => file.try_lock_shared(),
        Mode::Exclusive => file.try_lock(),
    }
}

fn open_lock_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }

    options
        .open(path)
        .with_context(|| format!("Error opening session lock file {}", path.display()))
}

/// Whether `file` is still the lock file at `path`. A lock taken on a file
/// that was unlinked meanwhile would not exclude the processes using the new one.
#[cfg(unix)]
fn is_current(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (file.metadata(), std::fs::symlink_metadata(path)) {
        (Ok(locked), Ok(current)) => locked.dev() == current.dev() && locked.ino() == current.ino(),
        _ => false,
    }
}

/// Windows has no stable file identity in std; the file at the path is only
/// checked to still exist.
#[cfg(not(unix))]
fn is_current(_file: &File, path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock_in(dir: &Path) -> FileSessionLock {
        FileSessionLock::new(dir.join("session.lock"))
    }

    async fn is_locked_out(lock: &FileSessionLock, mode: Mode) -> bool {
        tokio::time::timeout(Duration::from_millis(50), lock.acquire(mode))
            .await
            .is_err()
    }

    #[tokio::test]
    async fn exclusive_lock_excludes_every_other_holder() {
        let dir = tempfile::tempdir().unwrap();
        let first = lock_in(dir.path());
        let second = lock_in(dir.path());

        let guard = first.lock_exclusive().await.unwrap();
        assert!(is_locked_out(&second, Mode::Exclusive).await);
        assert!(is_locked_out(&second, Mode::Shared).await);

        drop(guard);
        second.lock_exclusive().await.unwrap();
    }

    #[tokio::test]
    async fn shared_locks_coexist_but_exclude_writers() {
        let dir = tempfile::tempdir().unwrap();
        let first = lock_in(dir.path());
        let second = lock_in(dir.path());

        let _first_guard = first.lock_shared().await.unwrap();
        let _second_guard = second.lock_shared().await.unwrap();

        assert!(is_locked_out(&lock_in(dir.path()), Mode::Exclusive).await);
    }

    #[tokio::test]
    async fn waiter_gets_the_lock_once_released() {
        let dir = tempfile::tempdir().unwrap();
        let first = lock_in(dir.path());
        let guard = first.lock_exclusive().await.unwrap();

        let path = dir.path().to_path_buf();
        let waiter = tokio::spawn(async move { lock_in(&path).lock_exclusive().await.is_ok() });
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(guard);

        assert!(waiter.await.unwrap());
    }

    #[tokio::test]
    async fn lock_on_a_removed_file_is_retaken_on_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.lock");
        let stale = open_lock_file(&path).unwrap();
        std::fs::remove_file(&path).unwrap();

        assert!(!is_current(&stale, &path));
        let _guard = lock_in(dir.path()).lock_exclusive().await.unwrap();
        assert!(is_current(&open_lock_file(&path).unwrap(), &path));
    }

    #[tokio::test]
    async fn missing_directory_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let lock = lock_in(&dir.path().join("missing"));

        assert!(lock.lock_exclusive().await.is_err());
    }
}
