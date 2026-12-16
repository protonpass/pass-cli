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

use crate::auth::config::HOST_LOOKUP_APP_NAME;
use crate::auth::session_lock::{SessionLock, SessionLockGuard};
use crate::auth::storage::SessionStorage;
use crate::domain::crypto::EncryptionTag;
use crate::domain::{AccountType, LocalKeyProvider};
use anyhow::{Context, anyhow};
use futures::channel::oneshot;
use futures::task::{FutureObj, Spawn};
use muon::app::{AppName, AppVersion, SemVer};
use muon::auth::Auth;
use muon::common::Server;
use muon::cookie_store::StoredCookie;
use muon::env::{Env, Environment};
use muon::tls::pins::TlsPinSet;
use parking_lot::{Mutex, RwLock};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub enum CustomEnv {
    CustomUrl(String),
    Localhost,
}

impl Env for CustomEnv {
    fn servers(&self, _version: &AppVersion) -> Vec<Server> {
        match self {
            CustomEnv::CustomUrl(url) => {
                let server_url = if url.ends_with("/api") || url.contains("/api/") {
                    url.to_string()
                } else {
                    // Strip any trailing path and use /api
                    let base = url
                        .trim_start_matches("http://")
                        .trim_start_matches("https://");
                    if base.contains("/") {
                        warn!("Path in custom url is not used. /api will be used");
                    }
                    let host_port = base.split('/').next().unwrap_or(base);
                    let scheme = if url.starts_with("http://") {
                        "http"
                    } else {
                        "https"
                    };
                    format!("{scheme}://{host_port}/api")
                };
                let server: Server = server_url.parse().expect("error parsing server URL");
                vec![server]
            }
            CustomEnv::Localhost => {
                let server: Server = "https://localhost/api"
                    .parse()
                    .expect("error parsing localhost");
                vec![server]
            }
        }
    }

    fn ar_pins(&self) -> Option<&TlsPinSet> {
        None
    }

    fn api_pins(&self) -> Option<&TlsPinSet> {
        None
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub enum SerializedEnv {
    Prod,
    Atlas(Option<String>),
    Custom(CustomEnv),
}

impl From<SerializedEnv> for Environment {
    fn from(env: SerializedEnv) -> Self {
        match env {
            SerializedEnv::Prod => Environment::new_prod(),
            SerializedEnv::Atlas(None) => Environment::new_atlas(),
            SerializedEnv::Atlas(Some(name)) => Environment::new_atlas_name(name),
            SerializedEnv::Custom(env) => Environment::new_custom(env),
        }
    }
}

impl From<Environment> for SerializedEnv {
    fn from(env: Environment) -> Self {
        match env {
            Environment::Prod(_) => SerializedEnv::Prod,
            Environment::Atlas(_) => SerializedEnv::Atlas(None),
            Environment::Scientist(s) => {
                // AtlasScientist wraps a Scientist(String). Access via pattern.
                // We need the inner name - use the servers() call to extract host info
                let servers = s.servers(&AppVersion::Named {
                    name: AppName::from_str(HOST_LOOKUP_APP_NAME).expect("Invalid AppName"),
                    version: SemVer::from_str(env!("CARGO_PKG_VERSION")).expect("Invalid SemVer"),
                });
                debug!("SerializedEnv Servers: {servers:?}");
                let host_str = servers
                    .first()
                    .map(|srv| format!("{}", srv.host().name()))
                    .unwrap_or_default();
                debug!("SerializedEnv host_str: {host_str:?}");
                // host format is "{product}-api.{name}.proton.black" or "{name}.proton.black"
                // extract the scientist name
                let name = crate::auth::utils::extract_scientist_name(&host_str);
                debug!("SerializedEnv name: {host_str:?}");
                SerializedEnv::Atlas(Some(name))
            }
            Environment::Custom(env) => {
                let servers = env.servers(&AppVersion::Named {
                    name: AppName::from_str(HOST_LOOKUP_APP_NAME).expect("Invalid AppName"),
                    version: SemVer::from_str(env!("CARGO_PKG_VERSION")).expect("Invalid SemVer"),
                });
                let server = servers.first().cloned().expect("should have one server");
                let host_name = format!("{}", server.host().name());
                if host_name == "localhost" {
                    SerializedEnv::Custom(CustomEnv::Localhost)
                } else {
                    let scheme = server.scheme();
                    let port = server.port();
                    SerializedEnv::Custom(CustomEnv::CustomUrl(format!(
                        "{scheme}://{host_name}:{port}"
                    )))
                }
            }
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct SerializedStore {
    pub auth: Option<Auth>,
    pub env: SerializedEnv,
    #[serde(default = "default_account_type")]
    pub account_type: AccountType,
    #[serde(default = "default_lock_after_seconds")]
    pub session_lock_after_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cookies: Vec<StoredCookie>,
}

fn default_account_type() -> AccountType {
    AccountType::User
}

const fn default_lock_after_seconds() -> Option<u32> {
    None
}

#[derive(Debug, Default)]
struct SessionLockCache {
    after_seconds: Option<u32>,
    version: u64,
    persisted_version: u64,
}

/// Tracks the auth changes made by this process that are not persisted yet.
#[derive(Debug, Default)]
struct AuthState {
    version: u64,
    persisted_version: u64,
    /// Bumped by `remove_all_auth`, to void the write guards held at that moment.
    epoch: u64,
    /// The bytes last read from or written to the storage, to skip decrypting
    /// a session that did not change.
    synced_bytes: Option<Option<Vec<u8>>>,
}

impl AuthState {
    fn pending(&self) -> bool {
        self.version != self.persisted_version
    }
}

/// The write guard of a muon session store was voided by `remove_all_auth`.
#[derive(Debug)]
pub(crate) struct AuthRemoved;

#[derive(Clone)]
pub struct PassSessionStore {
    pub env: Environment,
    pub auth: Arc<Mutex<Option<Auth>>>,
    pub storage: Arc<dyn SessionStorage>,
    pub key_provider: Arc<dyn LocalKeyProvider>,
    pub account_type: AccountType,
    session_lock: Arc<RwLock<SessionLockCache>>,
    pub cookies: Arc<RwLock<Vec<StoredCookie>>>,
    executor: Arc<dyn futures::task::Spawn + Send + Sync>,
    persist_generation: Arc<AtomicU64>,
    persisted_generation: Arc<AtomicU64>,
    persist_lock: Arc<async_lock::Mutex<()>>,
    auth_state: Arc<Mutex<AuthState>>,
    cross_process_lock: Option<Arc<dyn SessionLock>>,
}

impl std::fmt::Debug for PassSessionStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassSessionStore")
            .field("env", &self.env)
            .field("account_type", &self.account_type)
            .field(
                "session_lock_after_seconds",
                &self.session_lock.read().after_seconds,
            )
            .field("cookies", &self.cookies.read().len())
            .finish()
    }
}

impl PassSessionStore {
    pub(crate) fn schedule_persist(&self) {
        self.persist_generation.fetch_add(1, Ordering::SeqCst);

        let store_clone = self.clone();
        let persist = FutureObj::new(Box::pin(async move {
            if let Err(e) = store_clone.flush().await {
                error!("Error serializing auth: {e:?}");
            }
        }));
        if let Err(e) = self.executor.spawn_obj(persist) {
            error!("Failed to schedule session persist: {e:?}");
        }
    }

    /// Persists the pending changes while `lock` is held, from a task of the
    /// executor, so the write completes even if the returned receiver is dropped.
    pub(crate) fn persist_holding(
        &self,
        lock: Arc<Option<SessionLockGuard>>,
    ) -> oneshot::Receiver<()> {
        self.persist_generation.fetch_add(1, Ordering::SeqCst);

        let (done, receiver) = oneshot::channel();
        let store_clone = self.clone();
        let persist = FutureObj::new(Box::pin(async move {
            if let Err(e) = store_clone.flush_locked().await {
                error!("Error serializing auth: {e:?}");
            }
            drop(lock);
            let _ = done.send(());
        }));
        if let Err(e) = self.executor.spawn_obj(persist) {
            error!("Failed to schedule session persist: {e:?}");
        }
        receiver
    }

    pub async fn flush(&self) -> anyhow::Result<()> {
        if !self.has_pending_changes() {
            return Ok(());
        }
        let _lock = self.lock_exclusive().await;
        self.flush_locked().await
    }

    fn has_pending_changes(&self) -> bool {
        self.persisted_generation.load(Ordering::SeqCst)
            != self.persist_generation.load(Ordering::SeqCst)
    }

    /// The cross-process lock, if any, must be taken before `persist_lock`.
    async fn flush_locked(&self) -> anyhow::Result<()> {
        let _guard = self.persist_lock.lock().await;

        let generation = self.persist_generation.load(Ordering::SeqCst);
        if self.persisted_generation.load(Ordering::SeqCst) == generation {
            return Ok(());
        }

        self.serialize().await?;
        self.persisted_generation
            .store(generation, Ordering::SeqCst);
        Ok(())
    }

    pub async fn persist_now(&self) -> anyhow::Result<()> {
        self.persist_generation.fetch_add(1, Ordering::SeqCst);
        self.flush().await
    }

    pub(crate) fn is_shared_between_processes(&self) -> bool {
        self.cross_process_lock.is_some()
    }

    /// Takes the cross-process lock as a writer. `None` if there is no such
    /// lock, or if it could not be taken: the store then works as if this
    /// process was the only one using the storage.
    pub(crate) async fn lock_exclusive(&self) -> Option<SessionLockGuard> {
        let lock = self.cross_process_lock.as_ref()?;
        match lock.lock_exclusive().await {
            Ok(guard) => Some(guard),
            Err(e) => {
                error!("Could not lock the session storage, continuing without the lock: {e:#}");
                None
            }
        }
    }

    /// Takes the cross-process lock as a reader, see [`Self::lock_exclusive`].
    pub(crate) async fn lock_shared(&self) -> Option<SessionLockGuard> {
        let lock = self.cross_process_lock.as_ref()?;
        match lock.lock_shared().await {
            Ok(guard) => Some(guard),
            Err(e) => {
                error!("Could not lock the session storage, continuing without the lock: {e:#}");
                None
            }
        }
    }

    pub(crate) fn current_auth(&self) -> Auth {
        self.auth.lock().clone().unwrap_or(Auth::None)
    }

    pub(crate) fn auth_epoch(&self) -> u64 {
        self.auth_state.lock().epoch
    }

    /// Replaces the in-memory auth, unless `remove_all_auth` ran since `epoch`.
    /// Returns the previous auth. The change still has to be persisted.
    pub(crate) fn commit_auth(
        &self,
        epoch: u64,
        auth: Option<Auth>,
    ) -> Result<Option<Auth>, AuthRemoved> {
        let mut state = self.auth_state.lock();
        if state.epoch != epoch {
            return Err(AuthRemoved);
        }
        state.version += 1;
        Ok(std::mem::replace(&mut *self.auth.lock(), normalize(auth)))
    }

    /// Removes the in-memory auth, and voids the write guards held now.
    pub(crate) fn remove_all_auth(&self) {
        let mut state = self.auth_state.lock();
        state.epoch += 1;
        state.version += 1;
        *self.auth.lock() = None;
    }

    /// Loads the auth that another process may have persisted. It keeps the
    /// in-memory auth when this process has changes not persisted yet, or when
    /// the storage can not be read.
    pub(crate) async fn reload_auth(&self) {
        if !self.is_shared_between_processes() {
            return;
        }
        let version = {
            let state = self.auth_state.lock();
            if state.pending() {
                return;
            }
            state.version
        };

        let contents = match self.storage.load().await {
            Ok(contents) => contents,
            Err(e) => {
                warn!("Could not reload the session, using the one in memory: {e:#}");
                return;
            }
        };
        if self.auth_state.lock().synced_bytes.as_ref() == Some(&contents) {
            return;
        }

        let auth = match &contents {
            None => None,
            Some(data) => match Self::decode(data, &self.key_provider).await {
                Ok(serialized) => serialized.auth,
                Err(GetStoreError::CannotDecrypt(e) | GetStoreError::Other(e)) => {
                    warn!("Could not reload the session, using the one in memory: {e:#}");
                    return;
                }
            },
        };

        let mut state = self.auth_state.lock();
        if state.version == version {
            *self.auth.lock() = normalize(auth);
            state.synced_bytes = Some(contents);
        }
    }
}

fn normalize(auth: Option<Auth>) -> Option<Auth> {
    auth.filter(|auth| !matches!(auth, Auth::None))
}

/// Error type for loading session store
pub enum GetStoreError {
    CannotDecrypt(anyhow::Error),
    Other(anyhow::Error),
}

impl PassSessionStore {
    pub fn new(
        env: Environment,
        storage: Arc<dyn SessionStorage>,
        key_provider: Arc<dyn LocalKeyProvider>,
        executor: Arc<dyn Spawn + Send + Sync>,
    ) -> Self {
        Self {
            auth: Arc::new(Mutex::new(None)),
            env,
            key_provider,
            account_type: AccountType::User, // Default to User for new stores
            session_lock: Arc::new(RwLock::new(SessionLockCache::default())),
            cookies: Arc::new(RwLock::new(Vec::new())),
            executor,
            persist_generation: Arc::new(AtomicU64::new(0)),
            persisted_generation: Arc::new(AtomicU64::new(0)),
            persist_lock: Arc::new(async_lock::Mutex::new(())),
            auth_state: Arc::new(Mutex::new(AuthState::default())),
            cross_process_lock: storage.cross_process_lock(),
            storage,
        }
    }

    pub fn set_account_type(&mut self, account_type: AccountType) {
        self.account_type = account_type;
    }

    pub fn account_type(&self) -> AccountType {
        self.account_type
    }

    async fn load_serialized(
        storage: &Arc<dyn SessionStorage>,
        key_provider: &Arc<dyn LocalKeyProvider>,
    ) -> Result<Option<SerializedStore>, GetStoreError> {
        let contents = match storage.load().await {
            Ok(Some(data)) => data,
            Ok(None) => return Ok(None),
            Err(e) => {
                return Err(GetStoreError::Other(anyhow!(
                    "Error loading from storage: {e}"
                )));
            }
        };

        Self::decode(&contents, key_provider).await.map(Some)
    }

    async fn decode(
        contents: &[u8],
        key_provider: &Arc<dyn LocalKeyProvider>,
    ) -> Result<SerializedStore, GetStoreError> {
        let local_key = match key_provider.get_key().await {
            Ok(k) => k,
            Err(e) => {
                return Err(GetStoreError::Other(anyhow!(
                    "Error getting local key: {e}"
                )));
            }
        };

        let decrypted = match crate::domain::crypto::decrypt(
            contents,
            local_key.as_ref(),
            EncryptionTag::Unknown,
        ) {
            Ok(decrypted) => decrypted,
            Err(e) => {
                return Err(GetStoreError::CannotDecrypt(anyhow!(
                    "Error decrypting session: {e}"
                )));
            }
        };

        match serde_json::from_slice(&decrypted) {
            Ok(s) => Ok(s),
            Err(e) => Err(GetStoreError::Other(anyhow!(
                "Error deserializing json: {e}"
            ))),
        }
    }

    pub async fn get_from_local(
        storage: Arc<dyn SessionStorage>,
        key_provider: Arc<dyn LocalKeyProvider>,
        executor: Arc<dyn Spawn + Send + Sync>,
    ) -> Result<Option<PassSessionStore>, GetStoreError> {
        let Some(deserialized) = Self::load_serialized(&storage, &key_provider).await? else {
            return Ok(None);
        };

        Ok(Some(PassSessionStore {
            env: Environment::from(deserialized.env),
            auth: Arc::new(Mutex::new(normalize(deserialized.auth))),
            key_provider,
            account_type: deserialized.account_type,
            session_lock: Arc::new(RwLock::new(SessionLockCache {
                after_seconds: deserialized.session_lock_after_seconds,
                ..SessionLockCache::default()
            })),
            cookies: Arc::new(RwLock::new(deserialized.cookies)),
            executor,
            persist_generation: Arc::new(AtomicU64::new(0)),
            persisted_generation: Arc::new(AtomicU64::new(0)),
            persist_lock: Arc::new(async_lock::Mutex::new(())),
            auth_state: Arc::new(Mutex::new(AuthState::default())),
            cross_process_lock: storage.cross_process_lock(),
            storage,
        }))
    }

    fn session_lock_to_persist(
        &self,
        existing: Option<&SerializedStore>,
    ) -> (Option<u32>, Option<u64>) {
        let mut cache = self.session_lock.write();
        if cache.version != cache.persisted_version {
            return (cache.after_seconds, Some(cache.version));
        }
        match existing {
            Some(existing) => {
                cache.after_seconds = existing.session_lock_after_seconds;
                (existing.session_lock_after_seconds, None)
            }
            None => (cache.after_seconds, None),
        }
    }

    /// The auth to write: the in-memory one if this process changed it, else
    /// the stored one, which another process may have changed.
    fn auth_to_persist(&self, stored: Option<Option<Auth>>) -> (Option<Auth>, Option<u64>) {
        let state = self.auth_state.lock();
        let mut auth = self.auth.lock();
        if state.pending() {
            return (auth.clone(), Some(state.version));
        }
        if let Some(stored) = stored
            && self.is_shared_between_processes()
        {
            *auth = normalize(stored);
        }
        (auth.clone(), None)
    }

    /// Must be called with the cross-process lock held, see [`Self::flush`].
    pub async fn serialize(&self) -> anyhow::Result<()> {
        let existing = match Self::load_serialized(&self.storage, &self.key_provider).await {
            Ok(existing) => Some(existing),
            Err(GetStoreError::CannotDecrypt(e) | GetStoreError::Other(e)) => {
                debug!("[STORE] Could not read the stored session: {e:#}");
                None
            }
        };
        let (session_lock_after_seconds, written_version) =
            self.session_lock_to_persist(existing.as_ref().and_then(Option::as_ref));
        let (auth, written_auth_version) =
            self.auth_to_persist(existing.map(|existing| existing.and_then(|e| e.auth)));
        let serialized = SerializedStore {
            env: SerializedEnv::from(self.env.clone()),
            auth,
            account_type: self.account_type,
            session_lock_after_seconds,
            cookies: self.cookies.read().clone(),
        };

        debug!("[STORE] Storing session");

        let as_str = serde_json::to_string(&serialized).context("Error serializing json")?;

        let local_key = self
            .key_provider
            .get_key()
            .await
            .context("Error getting local key")?;

        let encrypted = match crate::domain::crypto::encrypt(
            as_str.as_bytes(),
            local_key.as_ref(),
            EncryptionTag::Unknown,
        ) {
            Ok(encrypted) => encrypted,
            Err(e) => {
                return Err(anyhow!("Error encrypting session: {}", e));
            }
        };

        // Delegate to the storage implementation
        self.storage
            .save(&encrypted)
            .await
            .context("Error saving session to storage")?;

        if let Some(version) = written_version {
            let mut cache = self.session_lock.write();
            cache.persisted_version = cache.persisted_version.max(version);
        }
        {
            let mut state = self.auth_state.lock();
            if let Some(version) = written_auth_version {
                state.persisted_version = state.persisted_version.max(version);
            }
            state.synced_bytes = (!state.pending()).then_some(Some(encrypted));
        }

        debug!("[STORE] Stored session");

        Ok(())
    }

    pub fn needs_extra_password(&self) -> bool {
        let auth = self.auth.lock();
        if let Some(ref auth) = *auth {
            !auth.has_scope("pass")
        } else {
            false
        }
    }

    pub fn get_session_lock_after_seconds(&self) -> Option<u32> {
        self.session_lock.read().after_seconds
    }

    pub fn set_session_lock_after_seconds(&mut self, lock_time: Option<u32>) {
        {
            let mut cache = self.session_lock.write();
            cache.after_seconds = lock_time;
            cache.version += 1;
        }
        self.schedule_persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muon::cookie_store::{CookieExpiration, UnixTimestamp};

    fn cookie(name: &str) -> StoredCookie {
        StoredCookie {
            name: name.to_owned(),
            value: "value".to_owned(),
            secure: false,
            http_only: false,
            origin_url: "https://proton.me/".parse().unwrap(),
            domain_attribute: None,
            path_attribute: Some("/".to_owned()),
            expiration: CookieExpiration::AtUtc(UnixTimestamp::from_secs(1_900_000_000)),
        }
    }

    #[test]
    fn session_without_cookies_still_deserializes() {
        let json =
            r#"{"auth":null,"env":"Prod","account_type":"User","session_lock_after_seconds":null}"#;

        let store: SerializedStore = serde_json::from_str(json).expect("old session must load");

        assert!(store.cookies.is_empty());
        assert_eq!(store.account_type, AccountType::User);
    }

    #[test]
    fn cookies_round_trip() {
        let store = SerializedStore {
            auth: None,
            env: SerializedEnv::Prod,
            account_type: AccountType::User,
            session_lock_after_seconds: None,
            cookies: vec![cookie("Session-Id")],
        };

        let json = serde_json::to_string(&store).unwrap();
        let read: SerializedStore = serde_json::from_str(&json).unwrap();

        assert_eq!(read.cookies, store.cookies);
    }

    #[derive(Default)]
    struct MemoryStorage {
        contents: Mutex<Option<Vec<u8>>>,
    }

    #[async_trait::async_trait]
    impl SessionStorage for MemoryStorage {
        async fn load(&self) -> anyhow::Result<Option<Vec<u8>>> {
            Ok(self.contents.lock().clone())
        }
        async fn save(&self, data: &[u8]) -> anyhow::Result<()> {
            *self.contents.lock() = Some(data.to_vec());
            Ok(())
        }
        async fn exists(&self) -> bool {
            self.contents.lock().is_some()
        }
        async fn delete(&self) -> anyhow::Result<()> {
            *self.contents.lock() = None;
            Ok(())
        }
    }

    struct FixedKeyProvider(Vec<u8>);

    #[async_trait::async_trait]
    impl LocalKeyProvider for FixedKeyProvider {
        async fn get_key(&self) -> anyhow::Result<crate::domain::LocalKey> {
            Ok(crate::domain::LocalKey::new(self.0.clone()))
        }
        async fn remove_key(&self) -> anyhow::Result<()> {
            Ok(())
        }
    }

    fn key_provider() -> Arc<dyn LocalKeyProvider> {
        Arc::new(FixedKeyProvider(
            crate::domain::crypto::generate_encryption_key(),
        ))
    }

    struct TestExecutor;

    impl Spawn for TestExecutor {
        fn spawn_obj(
            &self,
            future: FutureObj<'static, ()>,
        ) -> Result<(), futures::task::SpawnError> {
            tokio::spawn(future);
            Ok(())
        }
    }

    fn executor() -> Arc<dyn Spawn + Send + Sync> {
        Arc::new(TestExecutor)
    }

    #[tokio::test]
    async fn cookies_survive_a_save_load_round_trip() {
        let storage = Arc::new(MemoryStorage::default());
        let key_provider = key_provider();

        let store = PassSessionStore::new(
            Environment::new_prod(),
            storage.clone(),
            key_provider.clone(),
            executor(),
        );
        store.cookies.write().push(cookie("Session-Id"));
        store.persist_now().await.expect("session must be written");

        let loaded = match PassSessionStore::get_from_local(storage, key_provider, executor()).await
        {
            Ok(Some(store)) => store,
            Ok(None) => panic!("a session was written, so one must be loaded"),
            Err(GetStoreError::CannotDecrypt(e)) => panic!("session must decrypt: {e:#}"),
            Err(GetStoreError::Other(e)) => panic!("session must load: {e:#}"),
        };

        assert_eq!(loaded.cookies.read().as_slice(), [cookie("Session-Id")]);
    }

    struct IdleExecutor;

    impl Spawn for IdleExecutor {
        fn spawn_obj(
            &self,
            _future: FutureObj<'static, ()>,
        ) -> Result<(), futures::task::SpawnError> {
            Ok(())
        }
    }

    fn idle_store(storage: Arc<MemoryStorage>) -> PassSessionStore {
        PassSessionStore::new(
            Environment::new_prod(),
            storage,
            key_provider(),
            Arc::new(IdleExecutor),
        )
    }

    #[tokio::test]
    async fn flush_without_changes_does_not_write() {
        let storage = Arc::new(MemoryStorage::default());
        let store = idle_store(storage.clone());

        store.flush().await.unwrap();

        assert!(storage.contents.lock().is_none());
    }

    #[tokio::test]
    async fn flush_writes_pending_changes_once() {
        let storage = Arc::new(MemoryStorage::default());
        let store = idle_store(storage.clone());

        store.schedule_persist();
        store.schedule_persist();
        store.flush().await.unwrap();
        assert!(storage.contents.lock().take().is_some());

        store.flush().await.unwrap();
        assert!(storage.contents.lock().is_none());
    }

    fn muon_store(store: PassSessionStore) -> crate::auth::PassMuonSessionStore {
        crate::auth::PassMuonSessionStore::new(Arc::new(RwLock::new(store)))
    }

    fn active_store(storage: Arc<MemoryStorage>) -> PassSessionStore {
        PassSessionStore::new(Environment::new_prod(), storage, key_provider(), executor())
    }

    #[tokio::test]
    async fn muon_session_store_writes_through_to_pass_store() {
        use muon::store::{SessionRead, SessionStore, SessionWrite};

        let storage = Arc::new(MemoryStorage::default());
        let store = active_store(storage.clone());
        let auth_mirror = store.auth.clone();
        let muon_store = muon_store(store);

        {
            let mut guard = muon_store.write(&()).await;
            guard
                .replace(Auth::external("user", "uid-1"))
                .await
                .unwrap();
        }
        assert_eq!(
            auth_mirror
                .lock()
                .as_ref()
                .and_then(|a| a.uid().map(str::to_owned)),
            Some("uid-1".to_owned())
        );
        assert!(storage.contents.lock().is_some());
        assert_eq!(muon_store.keys().await.len(), 1);
        {
            let guard = muon_store.read(&()).await;
            assert_eq!(guard.auth().uid(), Some("uid-1"));
        }

        {
            let mut guard = muon_store.write(&()).await;
            assert!(guard.remove().await.is_some());
        }
        assert!(auth_mirror.lock().is_none());
        assert!(muon_store.keys().await.is_empty());
    }

    #[tokio::test]
    async fn muon_session_store_loads_existing_session() {
        use muon::store::{SessionRead, SessionStore};

        let store = idle_store(Arc::new(MemoryStorage::default()));
        *store.auth.lock() = Some(Auth::external("user", "uid-2"));

        let muon_store = muon_store(store);

        let guard = muon_store.read(&()).await;
        assert_eq!(guard.auth().uid(), Some("uid-2"));
    }

    #[derive(Default)]
    struct SharedMemoryStorage {
        contents: Arc<MemoryStorage>,
        lock: Arc<TestLock>,
    }

    #[derive(Default)]
    struct TestLock(Arc<async_lock::RwLock<()>>);

    #[async_trait::async_trait]
    impl SessionLock for TestLock {
        async fn lock_shared(&self) -> anyhow::Result<SessionLockGuard> {
            Ok(SessionLockGuard::new(self.0.read_arc().await))
        }
        async fn lock_exclusive(&self) -> anyhow::Result<SessionLockGuard> {
            Ok(SessionLockGuard::new(self.0.write_arc().await))
        }
    }

    #[async_trait::async_trait]
    impl SessionStorage for SharedMemoryStorage {
        async fn load(&self) -> anyhow::Result<Option<Vec<u8>>> {
            self.contents.load().await
        }
        async fn save(&self, data: &[u8]) -> anyhow::Result<()> {
            self.contents.save(data).await
        }
        async fn exists(&self) -> bool {
            self.contents.exists().await
        }
        async fn delete(&self) -> anyhow::Result<()> {
            self.contents.delete().await
        }
        fn cross_process_lock(&self) -> Option<Arc<dyn SessionLock>> {
            Some(self.lock.clone())
        }
    }

    struct UnavailableLock {
        attempts: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl SessionLock for UnavailableLock {
        async fn lock_shared(&self) -> anyhow::Result<SessionLockGuard> {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            Err(anyhow!("lock unavailable"))
        }
        async fn lock_exclusive(&self) -> anyhow::Result<SessionLockGuard> {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            Err(anyhow!("lock unavailable"))
        }
    }

    #[tokio::test]
    async fn flush_without_changes_does_not_take_the_lock() {
        let lock = Arc::new(UnavailableLock {
            attempts: Default::default(),
        });
        let mut store = idle_store(Arc::new(MemoryStorage::default()));
        store.cross_process_lock = Some(lock.clone());

        store.flush().await.unwrap();

        assert_eq!(lock.attempts.load(Ordering::SeqCst), 0);
    }

    /// Two stores over the same storage and lock, as two processes would see them.
    fn two_processes() -> (
        crate::auth::PassMuonSessionStore,
        crate::auth::PassMuonSessionStore,
    ) {
        let storage = Arc::new(SharedMemoryStorage::default());
        let key_provider = key_provider();
        let process = || {
            muon_store(PassSessionStore::new(
                Environment::new_prod(),
                storage.clone(),
                key_provider.clone(),
                executor(),
            ))
        };
        (process(), process())
    }

    #[tokio::test]
    async fn write_guard_loads_auth_refreshed_by_another_process() {
        use muon::store::{SessionRead, SessionStore, SessionWrite};

        let (first, second) = two_processes();
        first
            .write(&())
            .await
            .replace(Auth::external("user", "uid-1"))
            .await
            .unwrap();
        assert_eq!(second.read(&()).await.auth().uid(), Some("uid-1"));

        second
            .write(&())
            .await
            .replace(Auth::external("user", "uid-2"))
            .await
            .unwrap();

        assert_eq!(first.write(&()).await.auth().uid(), Some("uid-2"));
        assert_eq!(first.keys().await.len(), 1);
    }

    #[tokio::test]
    async fn stale_process_persisting_cookies_keeps_the_newer_auth() {
        use muon::store::{SessionRead, SessionStore, SessionWrite};

        let (first, second) = two_processes();
        first
            .write(&())
            .await
            .replace(Auth::external("user", "uid-1"))
            .await
            .unwrap();
        second.read(&()).await;
        first
            .write(&())
            .await
            .replace(Auth::external("user", "uid-2"))
            .await
            .unwrap();

        let stale = second.snapshot_for_tests();
        stale.cookies.write().push(cookie("Session-Id"));
        stale.persist_now().await.unwrap();

        assert_eq!(first.read(&()).await.auth().uid(), Some("uid-2"));
        assert_eq!(second.read(&()).await.auth().uid(), Some("uid-2"));
    }

    #[tokio::test]
    async fn logout_by_another_process_is_seen() {
        use muon::store::{SessionRead, SessionStore, SessionWrite};

        let (first, second) = two_processes();
        first
            .write(&())
            .await
            .replace(Auth::external("user", "uid-1"))
            .await
            .unwrap();
        assert_eq!(second.keys().await.len(), 1);

        assert!(first.write(&()).await.remove().await.is_some());

        assert!(second.keys().await.is_empty());
        assert!(matches!(second.read(&()).await.auth(), Auth::None));
    }

    #[tokio::test]
    async fn remove_all_voids_the_held_write_guard() {
        use muon::store::{ReplaceError, SessionStore, SessionWrite};

        let store = muon_store(active_store(Arc::new(MemoryStorage::default())));
        let mut guard = store.write(&()).await;

        store.remove_all().await;

        assert!(matches!(
            guard.replace(Auth::external("user", "uid-1")).await,
            Err(ReplaceError::Removed)
        ));
        assert!(guard.remove().await.is_none());
        drop(guard);
        assert!(store.keys().await.is_empty());
    }

    #[tokio::test]
    async fn write_guard_holds_the_cross_process_lock() {
        use muon::store::SessionStore;

        let (first, second) = two_processes();
        let guard = first.write(&()).await;

        let blocked =
            tokio::time::timeout(std::time::Duration::from_millis(50), second.read(&())).await;
        assert!(blocked.is_err());

        drop(guard);
        second.read(&()).await;
    }

    fn load(
        storage: Arc<MemoryStorage>,
        key_provider: Arc<dyn LocalKeyProvider>,
    ) -> SerializedStore {
        let data = storage
            .contents
            .lock()
            .clone()
            .expect("session must be written");
        let key = futures::executor::block_on(key_provider.get_key()).unwrap();
        let decrypted =
            crate::domain::crypto::decrypt(&data, key.as_ref(), EncryptionTag::Unknown).unwrap();
        serde_json::from_slice(&decrypted).unwrap()
    }

    fn store_with(
        storage: Arc<MemoryStorage>,
        key_provider: Arc<dyn LocalKeyProvider>,
    ) -> PassSessionStore {
        PassSessionStore::new(
            Environment::new_prod(),
            storage,
            key_provider,
            Arc::new(IdleExecutor),
        )
    }

    #[tokio::test]
    async fn stale_store_does_not_clear_lock_written_by_another_process() {
        let storage = Arc::new(MemoryStorage::default());
        let key_provider = key_provider();
        let stale = store_with(storage.clone(), key_provider.clone());

        let mut locker = store_with(storage.clone(), key_provider.clone());
        locker.set_session_lock_after_seconds(Some(600));
        locker.persist_now().await.unwrap();

        *stale.auth.lock() = Some(Auth::external("user", "uid-refreshed"));
        stale.persist_now().await.unwrap();

        let written = load(storage, key_provider);
        assert_eq!(written.session_lock_after_seconds, Some(600));
        assert_eq!(
            written
                .auth
                .as_ref()
                .and_then(|a| a.uid().map(str::to_owned)),
            Some("uid-refreshed".to_owned())
        );
    }

    #[tokio::test]
    async fn stale_store_does_not_restore_lock_removed_by_another_process() {
        let storage = Arc::new(MemoryStorage::default());
        let key_provider = key_provider();

        let mut locker = store_with(storage.clone(), key_provider.clone());
        locker.set_session_lock_after_seconds(Some(600));
        locker.persist_now().await.unwrap();

        let stale = match PassSessionStore::get_from_local(
            storage.clone(),
            key_provider.clone(),
            Arc::new(IdleExecutor),
        )
        .await
        {
            Ok(Some(store)) => store,
            _ => panic!("session must load"),
        };
        assert_eq!(stale.get_session_lock_after_seconds(), Some(600));

        let mut remover = store_with(storage.clone(), key_provider.clone());
        remover.set_session_lock_after_seconds(None);
        remover.persist_now().await.unwrap();

        stale.persist_now().await.unwrap();

        assert_eq!(load(storage, key_provider).session_lock_after_seconds, None);
    }

    #[tokio::test]
    async fn store_that_changed_the_lock_writes_its_own_value() {
        let storage = Arc::new(MemoryStorage::default());
        let key_provider = key_provider();

        let mut first = store_with(storage.clone(), key_provider.clone());
        first.set_session_lock_after_seconds(Some(600));
        first.persist_now().await.unwrap();

        first.set_session_lock_after_seconds(None);
        first.persist_now().await.unwrap();

        assert_eq!(load(storage, key_provider).session_lock_after_seconds, None);
    }

    #[tokio::test]
    async fn store_stops_owning_lock_once_written() {
        let storage = Arc::new(MemoryStorage::default());
        let key_provider = key_provider();

        let mut daemon = store_with(storage.clone(), key_provider.clone());
        daemon.set_session_lock_after_seconds(Some(300));
        daemon.persist_now().await.unwrap();

        let mut other = store_with(storage.clone(), key_provider.clone());
        other.set_session_lock_after_seconds(None);
        other.persist_now().await.unwrap();

        *daemon.auth.lock() = Some(Auth::external("user", "uid-refreshed"));
        daemon.persist_now().await.unwrap();

        assert_eq!(load(storage, key_provider).session_lock_after_seconds, None);
        assert_eq!(daemon.get_session_lock_after_seconds(), None);
    }

    #[tokio::test]
    async fn clones_share_the_lock_value() {
        let storage = Arc::new(MemoryStorage::default());
        let mut store = store_with(storage.clone(), key_provider());
        let earlier_clone = store.clone();

        store.set_session_lock_after_seconds(Some(600));

        assert_eq!(earlier_clone.get_session_lock_after_seconds(), Some(600));
    }

    #[test]
    fn empty_cookies_are_not_serialized() {
        let store = SerializedStore {
            auth: None,
            env: SerializedEnv::Prod,
            account_type: AccountType::User,
            session_lock_after_seconds: None,
            cookies: Vec::new(),
        };

        let json = serde_json::to_string(&store).unwrap();

        assert!(
            !json.contains("cookies"),
            "an empty jar must not add noise to the session file: {json}"
        );
    }
}
