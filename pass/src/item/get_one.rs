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

use crate::domain::{
    AttachmentChunk, AttachmentId, Item, ItemAttachment, ItemAttachmentContent, ItemFlag, ItemId,
    ShareId, crypto,
};
use crate::item::item_keys::OpenedItemKey;
use crate::item::list::ItemRevision;
use crate::pagination::SincePagination;
use crate::utils::debug_response;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, anyhow};
use muon::GET;
use pass_derive::sdk_export;

#[sdk_export]
#[derive(Clone, Debug, serde::Serialize)]
pub struct ItemDetails {
    pub item: Item,
    pub attachments: Vec<ItemAttachment>,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct GetItemResponse {
    #[serde(rename = "Item")]
    pub item: ItemRevision,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
struct GetAttachmentsResponse {
    #[serde(rename = "Files")]
    pub files: AttachmentsResponse,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
struct AttachmentsResponse {
    #[serde(rename = "Files")]
    pub files: Vec<AttachmentResponse>,
    #[serde(rename = "LastID")]
    pub last_id: Option<String>,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
struct AttachmentResponse {
    #[serde(rename = "FileID")]
    pub file_id: String,
    #[serde(rename = "Size")]
    pub size: u64,
    #[serde(rename = "Metadata")]
    pub metadata: String,
    #[serde(rename = "FileKey")]
    pub file_key: String,
    #[serde(rename = "Chunks")]
    pub chunks: Vec<ChunkResponse>,
    #[serde(rename = "EncryptionVersion")]
    pub encryption_version: u8,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
struct ChunkResponse {
    #[serde(rename = "ChunkID")]
    pub chunk_id: String,
    #[serde(rename = "Index")]
    pub index: usize,
    #[serde(rename = "Size")]
    pub size: usize,
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    /// Fetches and decrypts an item, along with its attachments' metadata.
    #[sdk_export]
    pub async fn view_item(&self, share_id: &ShareId, item_id: &ItemId) -> Result<ItemDetails> {
        let item_revision = self
            .fetch_item_revision(share_id, item_id)
            .await
            .context("Error fetching item")?;

        let opened = self
            .open_items(share_id, vec![item_revision])
            .await
            .context("Error opening item")?;
        let (item, item_key) = match opened.first().cloned() {
            Some(item) => (item.item, item.item_key),
            None => return Err(anyhow!("Item not found")),
        };

        let attachments = self
            .retrieve_attachments(&item, item_key)
            .await
            .context("Error fetching attachments")?;

        Ok(ItemDetails { item, attachments })
    }

    #[sdk_export]
    pub async fn list_attachments(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
    ) -> Result<Vec<ItemAttachment>> {
        Ok(self.view_item(share_id, item_id).await?.attachments)
    }

    async fn retrieve_attachments(
        &self,
        item: &Item,
        item_key: OpenedItemKey,
    ) -> Result<Vec<ItemAttachment>> {
        if !item.flags.contains(&ItemFlag::ItemHasFiles) {
            debug!("Item does not have files, not fetching attachments");
            return Ok(Vec::new());
        }

        let attachments = self
            .fetch_attachments(&item.share_id, &item.id)
            .await
            .context("Error fetching attachments")?;

        let mut res = Vec::with_capacity(attachments.len());

        for attachment in attachments {
            let decoded_attachment_key = crate::utils::b64_decode(&attachment.file_key)
                .context("Error decoding attachment key")?;
            let decrypted_attachment_key = crypto::decrypt(
                &decoded_attachment_key,
                item_key.key.as_ref(),
                crypto::EncryptionTag::FileKey,
            )
            .map_err(|e| {
                error!("Error decrypting file key: {e:#}");
                anyhow!("Error decrypting file key")
            })?;

            let decoded_metadata = crate::utils::b64_decode(&attachment.metadata)
                .context("Error decoding attachment metadata")?;
            let decrypted_metadata = match attachment.encryption_version {
                1 => crypto::decrypt(
                    &decoded_metadata,
                    &decrypted_attachment_key,
                    crypto::EncryptionTag::FileData,
                ),
                2 => crypto::decrypt(
                    &decoded_metadata,
                    &decrypted_attachment_key,
                    crypto::EncryptionTag::FileMetadata,
                ),
                _ => {
                    return Err(anyhow!(
                        "Unsupported file encryption version {}",
                        attachment.encryption_version
                    ));
                }
            }
            .map_err(|e| {
                error!("Error decrypting file metadata: {e:#}");
                anyhow!("Error decrypting file metadata")
            })?;

            let content = ItemAttachmentContent::deserialize(&decrypted_metadata)
                .context("Error parsing attachment metadata")?;

            let chunks = attachment
                .chunks
                .into_iter()
                .map(|chunk| AttachmentChunk {
                    chunk_id: chunk.chunk_id,
                    index: chunk.index as u64,
                    size: chunk.size as u64,
                })
                .collect();

            res.push(ItemAttachment {
                id: AttachmentId::new(attachment.file_id),
                size: attachment.size,
                encryption_version: attachment.encryption_version,
                encrypted_file_key: crate::utils::b64_decode(&attachment.file_key)
                    .context("Error decoding attachment key")?,
                content,
                chunks,
            })
        }

        Ok(res)
    }

    async fn fetch_attachments(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
    ) -> Result<Vec<AttachmentResponse>> {
        let mut attachments = Vec::new();
        let mut pagination = SincePagination::default();
        loop {
            let mut req = GET!(
                "/pass/v1/share/{share_id}/item/{item_id}/files",
                share_id = share_id.value(),
                item_id = item_id.value()
            )
            .query(("PageSize".to_string(), format!("{}", pagination.page_size)));

            if let Some(ref since) = pagination.since {
                req = req.query(("Since".to_string(), since.to_string()));
            }

            let res = self.send(req).await.context("Error fetching items page")?;

            if !res.status().is_success() {
                debug_response(&res);
                return Err(anyhow!("Error fetching items"));
            }

            let response: GetAttachmentsResponse =
                res.body_json().context("Unable to parse response")?;
            let response_content = response.files;
            let files = response_content.files;

            debug!("Retrieved {} attachments", files.len());
            if !files.is_empty() {
                let retrieved_size = files.len();
                attachments.extend(files);
                if retrieved_size < pagination.page_size {
                    break;
                }

                match pagination.next(response_content.last_id) {
                    Some(p) => pagination = p,
                    None => break,
                }
            } else {
                break;
            }
        }

        debug!(
            "Finished item attachment retrieval process. Retrieved {} attachments",
            attachments.len()
        );

        Ok(attachments)
    }

    pub(crate) async fn fetch_item_revision(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
    ) -> Result<ItemRevision> {
        let res = self
            .send(GET!(
                "/pass/v1/share/{share_id}/item/{item_id}",
                share_id = share_id,
                item_id = item_id
            ))
            .await
            .context("Error fetching item")?;
        if !res.status().is_success() {
            debug_response(&res);
            return Err(anyhow!("Invalid status code: {}", res.status()));
        }
        let response: GetItemResponse = res.body_json().context("Error parsing item response")?;

        Ok(response.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_tools::*;
    use crate::utils::b64_encode;

    use crate::domain::{
        CustomItem, CustomSection, ItemContent, ItemData, ItemExtraField, ItemExtraFieldContent,
        ItemFlag,
    };

    #[muon_test::test]
    async fn test_fetch_item_revision(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;

        let content = random_string(10);
        let revision = ItemRevisionBuilder::new(ITEM_ID.to_string())
            .with_content(content.clone())
            .build();
        let handled = setup_item_revision(&api, SHARE_ID, ITEM_ID, revision.clone());

        let recorder = api.new_recorder();
        let revision = client
            .fetch_item_revision(&share_id!(SHARE_ID), &item_id!(ITEM_ID))
            .await
            .expect("Should be able to get the item");

        assert_hit!(handled);
        let requests = recorder.read();
        assert_eq!(1, requests.len());

        assert_eq!(ITEM_ID, revision.item_id);
        assert_eq!(content, revision.content);
    }

    #[muon_test::test]
    async fn test_view_item(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";
        const ITEM_TITLE: &str = "My item";
        const ITEM_NOTE: &str = "Item note";
        const ITEM_UUID: &str = "1234567890";
        const ITEM_SECTION_NAME: &str = "Section name";
        const ITEM_SECTION_FIELD_TITLE: &str = "Section field title";
        const ITEM_SECTION_FIELD_VALUE: &str = "Section field value";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);
        setup_share_keys(&api, SHARE_ID);

        let data = ItemData::new(
            ITEM_TITLE.to_string(),
            ITEM_NOTE.to_string(),
            ITEM_UUID.to_string(),
            ItemContent::Custom(CustomItem {
                sections: vec![CustomSection {
                    section_name: ITEM_SECTION_NAME.to_string(),
                    section_fields: vec![ItemExtraField {
                        name: ITEM_SECTION_FIELD_TITLE.to_string(),
                        content: ItemExtraFieldContent::Text(ITEM_SECTION_FIELD_VALUE.to_string()),
                    }],
                }],
            }),
            vec![],
        )
        .expect("Error creating item data");

        let encrypted_data = encrypt_item_contents(data.clone());
        let encoded_data = b64_encode(&encrypted_data.encrypted_contents);
        let revision = ItemRevisionBuilder::new(ITEM_ID.to_string())
            .with_content(encoded_data.clone())
            .with_item_key(Some(b64_encode(encrypted_data.encrypted_item_key.clone())))
            .build();
        let handled = setup_item_revision(&api, SHARE_ID, ITEM_ID, revision.clone());

        let recorder = api.new_recorder();
        let details = client
            .view_item(&share_id!(SHARE_ID), &item_id!(ITEM_ID))
            .await
            .expect("Should be able to view the item");

        assert_hit!(handled);
        let requests = recorder.read();

        assert_eq!(4, requests.len());

        assert_eq!(ITEM_ID, details.item.id.value());
        assert_eq!(data, details.item.content);
    }

    #[muon_test::test]
    async fn test_view_item_fetches_attachments(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);
        setup_share_keys(&api, SHARE_ID);

        let data = create_random_item();
        let encrypted_data = encrypt_item_contents(data.clone());
        let encoded_data = b64_encode(&encrypted_data.encrypted_contents);
        let revision = ItemRevisionBuilder::new(ITEM_ID.to_string())
            .with_content(encoded_data.clone())
            .with_item_key(Some(b64_encode(encrypted_data.encrypted_item_key.clone())))
            .with_flags(ItemFlag::ItemHasFiles as u64)
            .build();
        setup_item_revision(&api, SHARE_ID, ITEM_ID, revision.clone());

        // TODO: Add test that has attachments to check they can be decrypted
        let handled = api.handler_with_method(
            Method::GET,
            format!("/pass/v1/share/{SHARE_ID}/item/{ITEM_ID}/files"),
            move |_| {
                success(GetAttachmentsResponse {
                    files: AttachmentsResponse {
                        files: vec![],
                        last_id: None,
                    },
                })
            },
        );

        let recorder = api.new_recorder();
        client
            .view_item(&share_id!(SHARE_ID), &item_id!(ITEM_ID))
            .await
            .expect("Should be able to view the item");

        assert_hit!(handled);

        let requests = recorder.read();
        assert_eq!(5, requests.len());
    }

    fn encrypted_attachment(
        item_key: &[u8],
        file_id: &str,
        name: &str,
        size: u64,
        encryption_version: u8,
    ) -> AttachmentResponse {
        let file_key = crypto::generate_encryption_key();
        let metadata = ItemAttachmentContent {
            name: name.to_string(),
            mime_type: "text/plain".to_string(),
        }
        .serialize()
        .unwrap();
        let metadata_tag = match encryption_version {
            1 => crypto::EncryptionTag::FileData,
            _ => crypto::EncryptionTag::FileMetadata,
        };
        AttachmentResponse {
            file_id: file_id.to_string(),
            size,
            metadata: b64_encode(crypto::encrypt(&metadata, &file_key, metadata_tag).unwrap()),
            file_key: b64_encode(
                crypto::encrypt(&file_key, item_key, crypto::EncryptionTag::FileKey).unwrap(),
            ),
            chunks: vec![ChunkResponse {
                chunk_id: format!("{file_id}_CHUNK"),
                index: 0,
                size: size as usize,
            }],
            encryption_version,
        }
    }

    fn setup_item_with_flags(
        api: &ProtonAPI,
        share_id: &str,
        item_id: &str,
        flags: u64,
    ) -> Vec<u8> {
        let encrypted_data = encrypt_item_contents(create_random_item());
        let revision = ItemRevisionBuilder::new(item_id.to_string())
            .with_content(b64_encode(&encrypted_data.encrypted_contents))
            .with_item_key(Some(b64_encode(encrypted_data.encrypted_item_key.clone())))
            .with_flags(flags)
            .build();
        setup_item_revision(api, share_id, item_id, revision);
        encrypted_data.item_key.value()
    }

    #[muon_test::test]
    async fn test_list_attachments_decrypts_metadata(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);
        setup_share_keys(&api, SHARE_ID);
        let item_key =
            setup_item_with_flags(&api, SHARE_ID, ITEM_ID, ItemFlag::ItemHasFiles as u64);

        let response = serde_json::to_value(GetAttachmentsResponse {
            files: AttachmentsResponse {
                files: vec![
                    encrypted_attachment(&item_key, "FILE_A", "a.txt", 12, 1),
                    encrypted_attachment(&item_key, "FILE_B", "b.pdf", 3456, 2),
                ],
                last_id: None,
            },
        })
        .unwrap();
        api.handler_with_method(
            Method::GET,
            format!("/pass/v1/share/{SHARE_ID}/item/{ITEM_ID}/files"),
            move |_| success(response.clone()),
        );

        let attachments = client
            .list_attachments(&share_id!(SHARE_ID), &item_id!(ITEM_ID))
            .await
            .expect("Should be able to list attachments");

        assert_eq!(2, attachments.len());
        assert_eq!("FILE_A", attachments[0].id.value());
        assert_eq!("a.txt", attachments[0].content.name);
        assert_eq!(12, attachments[0].size);
        assert_eq!("FILE_B", attachments[1].id.value());
        assert_eq!("b.pdf", attachments[1].content.name);
        assert_eq!("text/plain", attachments[1].content.mime_type);
        assert_eq!(3456, attachments[1].size);
        assert_eq!(1, attachments[1].chunks.len());
    }

    #[muon_test::test]
    async fn test_list_attachments_skips_fetch_without_files(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);
        setup_share_keys(&api, SHARE_ID);
        setup_item_with_flags(&api, SHARE_ID, ITEM_ID, 0);

        let recorder = api.new_recorder();
        let attachments = client
            .list_attachments(&share_id!(SHARE_ID), &item_id!(ITEM_ID))
            .await
            .expect("Should be able to list attachments");

        assert!(attachments.is_empty());
        assert!(
            recorder
                .read()
                .iter()
                .all(|r| !r.uri().path().ends_with("/files"))
        );
    }
}
