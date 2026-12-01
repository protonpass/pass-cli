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

use super::ItemCreatedEvent;
use crate::domain::{
    FolderId, ItemContent, ItemData, ItemExtraField, ItemExtraFieldContent, ItemId, ItemType,
    ShareId, SshKeyItem,
};
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result};
use pass_derive::sdk_export;

#[sdk_export]
#[derive(Clone, Debug)]
pub struct SshKeyItemCreatePayload {
    pub title: String,
    pub private_key: String,
    pub public_key: String,
    pub passphrase: Option<String>,
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    #[sdk_export]
    pub async fn create_ssh_key(
        &self,
        share_id: &ShareId,
        payload: SshKeyItemCreatePayload,
        folder_id: Option<&FolderId>,
    ) -> Result<ItemId> {
        let mut extra_fields = vec![];

        // If passphrase is provided, add it as a hidden field
        if let Some(passphrase) = payload.passphrase {
            extra_fields.push(ItemExtraField {
                name: "Passphrase".to_string(),
                content: ItemExtraFieldContent::Hidden(passphrase),
            });
        }

        let content = ItemData {
            title: payload.title.to_string(),
            note: String::new(),
            item_uuid: ItemData::generate_uuid(),
            content: ItemContent::SshKey(SshKeyItem {
                private_key: payload.private_key,
                public_key: payload.public_key,
                sections: vec![],
            }),
            extra_fields,
            platform_specific: None,
            custom_icon: None,
        };

        let req = self
            .create_item_request_from_data(share_id, content, folder_id)
            .await
            .context("Error creating item request")?;

        let item_id = self
            .send_create_item_request(share_id, req)
            .await
            .context("Error sending create item request")?;

        self.emit_telemetry(&ItemCreatedEvent {
            item_type: ItemType::SshKey,
        })
        .await;

        Ok(item_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_tools::*;

    use crate::domain::ItemData;
    use crate::domain::crypto::EncryptionTag;
    use crate::item::create::common::{CreateItemRequest, CreateItemResponse};
    use crate::item::list::ItemRevision;

    #[muon_test::test]
    async fn test_create_ssh_key_with_passphrase(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const ITEM_TITLE: &str = "MySSHKey";
        const PRIVATE_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\ntest_private_key\n-----END OPENSSH PRIVATE KEY-----";
        const PUBLIC_KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAITest test@example.com";
        const PASSPHRASE: &str = "MySecurePassphrase123!";
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(
            Method::POST,
            format!("/pass/v1/share/{SHARE_ID}/item"),
            move |_| {
                success(CreateItemResponse {
                    item: ItemRevision {
                        item_id: ITEM_ID.to_string(),
                        revision: 0,
                        content_format_version: 0,
                        key_rotation: 0,
                        content: "".to_string(),
                        item_key: None,
                        state: 0,
                        flags: 0,
                        alias_email: None,
                        pinned: false,
                        create_time: 0,
                        modify_time: 0,
                        last_use_time: None,
                        folder_id: None,
                    },
                })
            },
        );

        let recorder = api.new_recorder();
        let item_id = client
            .create_ssh_key(
                &share_id!(SHARE_ID),
                SshKeyItemCreatePayload {
                    title: ITEM_TITLE.to_string(),
                    private_key: PRIVATE_KEY.to_string(),
                    public_key: PUBLIC_KEY.to_string(),
                    passphrase: Some(PASSPHRASE.to_string()),
                },
                None,
            )
            .await
            .expect("Should be able to create the SSH key item");

        assert_hit!(handled);

        assert_eq!(ITEM_ID, item_id.value());

        let request: CreateItemRequest = last_request!(recorder);

        // Check item is properly encrypted and contains the right contents
        let decoded_encrypted_item_key = crate::utils::b64_decode(&request.item_key).unwrap();
        let decrypted_item_key = crate::domain::crypto::decrypt(
            &decoded_encrypted_item_key,
            &TEST_SHARE_KEY,
            EncryptionTag::ItemKey,
        )
        .expect("Should be able to decrypt item key");
        assert_eq!(32, decrypted_item_key.len());

        let decoded_item_content = crate::utils::b64_decode(&request.content).unwrap();
        let decrypted_item_content = crate::domain::crypto::decrypt(
            &decoded_item_content,
            &decrypted_item_key,
            EncryptionTag::ItemContent,
        )
        .expect("Should be able to decrypt item content");

        let parsed_item_content = ItemData::deserialize(&decrypted_item_content)
            .expect("Should be able to deserialize ItemData");
        assert_eq!(ITEM_TITLE, parsed_item_content.title);
        assert_eq!("", parsed_item_content.note);

        let ssh_key_item = match parsed_item_content.content {
            ItemContent::SshKey(ssh_key_item) => ssh_key_item,
            _ => panic!("Should be an SshKey item"),
        };

        assert_eq!(PRIVATE_KEY, ssh_key_item.private_key);
        assert_eq!(PUBLIC_KEY, ssh_key_item.public_key);

        // Verify passphrase is stored as an extra hidden field
        assert_eq!(1, parsed_item_content.extra_fields.len());
        let passphrase_field = &parsed_item_content.extra_fields[0];
        assert_eq!("Passphrase", passphrase_field.name);
        match &passphrase_field.content {
            ItemExtraFieldContent::Hidden(value) => {
                assert_eq!(PASSPHRASE, value);
            }
            _ => panic!("Passphrase should be a hidden field"),
        }
    }

    #[muon_test::test]
    async fn test_create_ssh_key_without_passphrase(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const ITEM_TITLE: &str = "MyUnprotectedSSHKey";
        const PRIVATE_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\ntest_private_key_no_pass\n-----END OPENSSH PRIVATE KEY-----";
        const PUBLIC_KEY: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAATest test@example.com";
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(
            Method::POST,
            format!("/pass/v1/share/{SHARE_ID}/item"),
            move |_| {
                success(CreateItemResponse {
                    item: ItemRevision {
                        item_id: ITEM_ID.to_string(),
                        revision: 0,
                        content_format_version: 0,
                        key_rotation: 0,
                        content: "".to_string(),
                        item_key: None,
                        state: 0,
                        flags: 0,
                        alias_email: None,
                        pinned: false,
                        create_time: 0,
                        modify_time: 0,
                        last_use_time: None,
                        folder_id: None,
                    },
                })
            },
        );

        let recorder = api.new_recorder();
        let item_id = client
            .create_ssh_key(
                &share_id!(SHARE_ID),
                SshKeyItemCreatePayload {
                    title: ITEM_TITLE.to_string(),
                    private_key: PRIVATE_KEY.to_string(),
                    public_key: PUBLIC_KEY.to_string(),
                    passphrase: None,
                },
                None,
            )
            .await
            .expect("Should be able to create the SSH key item");

        assert_hit!(handled);

        assert_eq!(ITEM_ID, item_id.value());

        let request: CreateItemRequest = last_request!(recorder);

        // Check item is properly encrypted and contains the right contents
        let decoded_encrypted_item_key = crate::utils::b64_decode(&request.item_key).unwrap();
        let decrypted_item_key = crate::domain::crypto::decrypt(
            &decoded_encrypted_item_key,
            &TEST_SHARE_KEY,
            EncryptionTag::ItemKey,
        )
        .expect("Should be able to decrypt item key");
        assert_eq!(32, decrypted_item_key.len());

        let decoded_item_content = crate::utils::b64_decode(&request.content).unwrap();
        let decrypted_item_content = crate::domain::crypto::decrypt(
            &decoded_item_content,
            &decrypted_item_key,
            EncryptionTag::ItemContent,
        )
        .expect("Should be able to decrypt item content");

        let parsed_item_content = ItemData::deserialize(&decrypted_item_content)
            .expect("Should be able to deserialize ItemData");
        assert_eq!(ITEM_TITLE, parsed_item_content.title);
        assert_eq!("", parsed_item_content.note);

        let ssh_key_item = match parsed_item_content.content {
            ItemContent::SshKey(ssh_key_item) => ssh_key_item,
            _ => panic!("Should be an SshKey item"),
        };

        assert_eq!(PRIVATE_KEY, ssh_key_item.private_key);
        assert_eq!(PUBLIC_KEY, ssh_key_item.public_key);

        // Verify no extra fields when passphrase is not provided
        assert_eq!(0, parsed_item_content.extra_fields.len());
    }
}
