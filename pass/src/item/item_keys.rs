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

use crate::domain::{FolderId, ItemId, ShareId, ShareType, crypto};
use crate::share::{EncryptedShareKey, ShareKey};
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, anyhow};
use bytes::Bytes;
use muon::GET;
use std::collections::HashMap;
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Clone, Debug)]
pub(crate) struct ItemKeys {
    keys: Vec<ItemKey>,
    folder_id: Option<FolderId>,
}

impl ItemKeys {
    pub fn new(keys: Vec<ItemKey>, folder_id: Option<FolderId>) -> Self {
        Self { keys, folder_id }
    }
}

#[derive(Clone, Debug, Zeroize, ZeroizeOnDrop)]
pub(crate) struct EncryptedItemKey(pub(crate) Vec<u8>);

impl AsRef<[u8]> for EncryptedItemKey {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Clone, Debug, ZeroizeOnDrop)]
pub(crate) struct ItemKey {
    pub(crate) key: EncryptedItemKey,
    pub(crate) key_rotation: u8,
}

impl ItemKey {
    pub fn new(key: Vec<u8>, key_rotation: u8) -> Self {
        Self {
            key: EncryptedItemKey(key),
            key_rotation,
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, Zeroize, ZeroizeOnDrop)]
pub(crate) struct DecryptedItemKey(pub(crate) Vec<u8>);

impl DecryptedItemKey {
    pub fn value(self) -> Vec<u8> {
        self.0.clone()
    }
}

impl AsRef<[u8]> for DecryptedItemKey {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, ZeroizeOnDrop)]
pub(crate) struct OpenedItemKey {
    pub(crate) key: DecryptedItemKey,
    pub(crate) key_rotation: u8,
}

impl OpenedItemKey {
    pub fn new(key: Vec<u8>, key_rotation: u8) -> Self {
        Self {
            key: DecryptedItemKey(key),
            key_rotation,
        }
    }
}

pub(crate) struct OpenedItemKeys {
    pub(crate) keys: Vec<OpenedItemKey>,
}

impl OpenedItemKeys {
    pub fn new(keys: Vec<OpenedItemKey>) -> Self {
        Self { keys }
    }

    pub fn latest(&self) -> Option<&OpenedItemKey> {
        self.keys.iter().max_by_key(|key| key.key_rotation)
    }

    pub fn latest_or_err(&self) -> Result<&OpenedItemKey> {
        self.latest()
            .ok_or(anyhow!("Could not get latest item key"))
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
struct GetItemKeysResponse {
    #[serde(rename = "Code")]
    pub code: i32,
    #[serde(rename = "Keys")]
    pub keys: ItemKeysResponse,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
struct ItemKeysResponse {
    #[serde(rename = "Keys")]
    pub keys: Vec<ItemKeyResponse>,
    #[serde(rename = "Total")]
    pub total: u32,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
struct ItemKeyResponse {
    #[serde(rename = "KeyRotation")]
    pub key_rotation: u8,
    #[serde(rename = "Key")]
    pub key: String,
}

impl<C: PassClientContext> PassClient<C> {
    pub(crate) async fn get_item_keys(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
    ) -> Result<ItemKeys> {
        let share = self
            .get_share(share_id)
            .await
            .context("Error getting share")?;

        match share.share_type {
            // If share is of type vault or folder, we request the item keys
            ShareType::Vault { .. } | ShareType::Folder { .. } => {
                let res = self
                    .send(GET!("/pass/v1/share/{share_id}/item/{item_id}/key"))
                    .await
                    .context("Error sending get item keys request")?;

                let response: GetItemKeysResponse = assert_response!(res);

                let mut res = Vec::new();
                for key in response.keys.keys {
                    let decoded =
                        crate::utils::b64_decode(&key.key).context("Error decoding item key")?;
                    res.push(ItemKey::new(decoded, key.key_rotation));
                }

                let folder_id = self
                    .fetch_item_revision(share_id, item_id)
                    .await
                    .context("Error fetching item revision")?
                    .folder_id
                    .map(FolderId::new);

                Ok(ItemKeys::new(res, folder_id))
            }

            // If share is of type item, share keys are directly user keys
            ShareType::Item { .. } => {
                let share_keys = self
                    .get_share_keys(share_id)
                    .await
                    .context("Error getting share keys")?;

                let mut res = Vec::new();
                for key in share_keys.keys {
                    res.push(ItemKey::new(key.key.clone().value(), key.key_rotation));
                }

                Ok(ItemKeys::new(res, None))
            }
        }
    }

    pub(crate) async fn open_item_keys(
        &self,
        share_id: &ShareId,
        item_keys: ItemKeys,
    ) -> Result<Vec<OpenedItemKey>> {
        let share = self
            .get_share(share_id)
            .await
            .context("Error getting share")?;

        match share.share_type {
            ShareType::Vault { .. } | ShareType::Folder { .. } => self
                .open_item_keys_with_vault_share(share_id, item_keys)
                .await
                .context("Error opening item keys with vault share"),
            ShareType::Item { .. } => self
                .open_item_keys_with_item_share(share_id, item_keys)
                .await
                .context("Error opening item keys with item share"),
        }
    }

    async fn open_item_keys_with_vault_share(
        &self,
        share_id: &ShareId,
        item_keys: ItemKeys,
    ) -> Result<Vec<OpenedItemKey>> {
        let mut res = Vec::with_capacity(item_keys.keys.len());
        let mut cache: HashMap<u8, Bytes> = HashMap::new();
        let folder_id = item_keys.folder_id;
        for key in item_keys.keys {
            let opened_share_key = if let Some(key) = cache.get(&key.key_rotation) {
                key.clone()
            } else {
                let opened_key = match &folder_id {
                    Some(folder_id) => Bytes::from(
                        self.get_opened_folder_key(share_id, folder_id, key.key_rotation)
                            .await
                            .context("Error getting opened folder key")?
                            .value(),
                    ),
                    // Use the optimized method that checks DB first before fetching from API
                    None => Bytes::from(
                        self.get_opened_share_key_by_rotation(share_id, key.key_rotation)
                            .await
                            .context("Error getting opened share key")?
                            .value(),
                    ),
                };

                cache.insert(key.key_rotation, opened_key.clone());
                opened_key
            };

            let decrypted_item_key = crypto::decrypt(
                &key.key.0,
                opened_share_key.as_ref(),
                crypto::EncryptionTag::ItemKey,
            )
            .map_err(|e| {
                error!("Error decrypting item key: {e:#}");
                anyhow!("Error decrypting item key")
            })?;

            res.push(OpenedItemKey {
                key: DecryptedItemKey(decrypted_item_key),
                key_rotation: key.key_rotation,
            });
        }

        Ok(res)
    }

    async fn open_item_keys_with_item_share(
        &self,
        share_id: &ShareId,
        item_keys: ItemKeys,
    ) -> Result<Vec<OpenedItemKey>> {
        let mut res = Vec::with_capacity(item_keys.keys.len());

        for key in item_keys.keys {
            let opened = self
                .open_share_key_for_share_id(
                    share_id,
                    ShareKey {
                        key_rotation: key.key_rotation,
                        key: EncryptedShareKey(key.key.0.clone()),
                    },
                )
                .await
                .context("Error opening item key")?;

            res.push(OpenedItemKey {
                key: DecryptedItemKey(opened.value()),
                key_rotation: key.key_rotation,
            })
        }

        Ok(res)
    }
}
