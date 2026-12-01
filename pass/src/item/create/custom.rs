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
    CustomItem, CustomSection, ExtraFieldKind, FolderId, ItemContent, ItemExtraField,
    ItemExtraFieldContent, ItemId, ItemType, ShareId, validate_totp,
};
use crate::permission::PermissionAction;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, bail};
use pass_derive::sdk_export;

#[sdk_export]
#[derive(Clone, Debug)]
pub struct CustomItemCreatePayload {
    pub title: String,
    pub note: Option<String>,
    pub sections: Vec<CustomSectionPayload>,
    #[sdk_export(default)]
    pub extra_fields: Vec<CustomFieldPayload>,
}

#[sdk_export]
#[derive(Clone, Debug)]
pub struct CustomSectionPayload {
    pub section_name: String,
    pub section_fields: Vec<CustomFieldPayload>,
}

#[sdk_export]
#[derive(Clone, Debug)]
pub struct CustomFieldPayload {
    pub field_name: String,
    pub content: CustomFieldContentPayload,
}

#[sdk_export]
#[derive(Clone, Debug)]
pub enum CustomFieldContentPayload {
    Text(String),
    Hidden(String),
    Totp(String),
    Timestamp(i64),
}

impl CustomFieldContentPayload {
    pub fn new(kind: ExtraFieldKind, value: String) -> Self {
        match kind {
            ExtraFieldKind::Text => Self::Text(value),
            ExtraFieldKind::Hidden => Self::Hidden(value),
            ExtraFieldKind::Totp => Self::Totp(value),
        }
    }
}

/// Validates a section name.
/// Section names must not be empty or whitespace-only after trimming.
fn validate_section_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        bail!("Section name cannot be empty or whitespace-only");
    }
    Ok(trimmed.to_string())
}

/// Validates a field name.
/// Field names must not be empty or whitespace-only after trimming.
fn validate_field_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        bail!("Field name cannot be empty or whitespace-only");
    }
    Ok(trimmed.to_string())
}

/// Trims and returns a string value.
fn trim_value(value: &str) -> String {
    value.trim().to_string()
}

impl CustomFieldPayload {
    /// Converts payload to domain model with validation and trimming.
    pub(crate) fn into_extra_field(self) -> Result<ItemExtraField> {
        let field_name = validate_field_name(&self.field_name)?;

        let content = match self.content {
            CustomFieldContentPayload::Text(value) => {
                ItemExtraFieldContent::Text(trim_value(&value))
            }
            CustomFieldContentPayload::Hidden(value) => {
                ItemExtraFieldContent::Hidden(trim_value(&value))
            }
            CustomFieldContentPayload::Totp(value) => {
                let value = trim_value(&value);
                validate_totp(&value)
                    .with_context(|| format!("Invalid TOTP value for field '{field_name}'"))?;
                ItemExtraFieldContent::Totp(value)
            }
            CustomFieldContentPayload::Timestamp(ts) => ItemExtraFieldContent::Timestamp(ts),
        };

        Ok(ItemExtraField {
            name: field_name,
            content,
        })
    }
}

pub(crate) fn into_extra_fields(fields: Vec<CustomFieldPayload>) -> Result<Vec<ItemExtraField>> {
    fields
        .into_iter()
        .map(|f| f.into_extra_field())
        .collect::<Result<Vec<_>>>()
        .context("Error validating extra fields")
}

impl CustomSectionPayload {
    /// Converts payload to domain model with validation and trimming.
    fn into_custom_section(self) -> Result<CustomSection> {
        let section_name = validate_section_name(&self.section_name)?;

        if self.section_fields.is_empty() {
            warn!("Section '{}' has no fields", section_name);
        }

        let section_fields: Result<Vec<ItemExtraField>> = self
            .section_fields
            .into_iter()
            .map(|f| f.into_extra_field())
            .collect();

        Ok(CustomSection {
            section_name,
            section_fields: section_fields?,
        })
    }
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    #[sdk_export]
    pub async fn create_custom(
        &self,
        share_id: &ShareId,
        payload: CustomItemCreatePayload,
        folder_id: Option<&FolderId>,
    ) -> Result<ItemId> {
        self.action_guard(PermissionAction::CreateCustomItem {
            share_id: share_id.clone(),
        })
        .await?;
        // Validate and convert sections
        let sections: Result<Vec<CustomSection>> = payload
            .sections
            .into_iter()
            .map(|s| s.into_custom_section())
            .collect();
        let sections = sections.context("Error validating custom item sections")?;
        let extra_fields = into_extra_fields(payload.extra_fields)?;

        let req = self
            .create_item_request(
                share_id,
                &payload.title,
                payload.note.as_deref().unwrap_or(""),
                ItemContent::Custom(CustomItem { sections }),
                extra_fields,
                folder_id,
            )
            .await
            .context("Error creating custom item request")?;

        let item_id = self.send_create_item_request(share_id, req).await?;

        self.emit_telemetry(&ItemCreatedEvent {
            item_type: ItemType::Custom,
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

    // Unit tests for validation functions
    #[test]
    fn test_validate_section_name_valid() {
        assert_eq!(validate_section_name("Section 1").unwrap(), "Section 1");
        assert_eq!(validate_section_name("  Section 1  ").unwrap(), "Section 1");
        assert_eq!(
            validate_section_name("My-Section_123").unwrap(),
            "My-Section_123"
        );
    }

    #[test]
    fn test_validate_section_name_invalid() {
        assert!(validate_section_name("").is_err());
        assert!(validate_section_name("   ").is_err());
        assert!(validate_section_name("\t\n").is_err());
    }

    #[test]
    fn test_validate_field_name_valid() {
        assert_eq!(validate_field_name("Field 1").unwrap(), "Field 1");
        assert_eq!(validate_field_name("  Field 1  ").unwrap(), "Field 1");
        assert_eq!(validate_field_name("My-Field_123").unwrap(), "My-Field_123");
    }

    #[test]
    fn test_validate_field_name_invalid() {
        assert!(validate_field_name("").is_err());
        assert!(validate_field_name("   ").is_err());
        assert!(validate_field_name("\t\n").is_err());
    }

    #[test]
    fn test_trim_value() {
        assert_eq!(trim_value("  value  "), "value");
        assert_eq!(trim_value("value"), "value");
        assert_eq!(trim_value("  "), "");
    }

    // Integration tests using muon test server
    #[test]
    fn test_into_extra_field_validates_totp() {
        let valid = CustomFieldPayload {
            field_name: "2FA".to_string(),
            content: CustomFieldContentPayload::Totp(
                " otpauth://totp/test?secret=JBSWY3DPEHPK3PXP ".to_string(),
            ),
        }
        .into_extra_field()
        .unwrap();
        assert_eq!(
            ItemExtraFieldContent::Totp("otpauth://totp/test?secret=JBSWY3DPEHPK3PXP".to_string()),
            valid.content
        );

        let invalid = CustomFieldPayload {
            field_name: "2FA".to_string(),
            content: CustomFieldContentPayload::Totp("otpauth://...".to_string()),
        }
        .into_extra_field()
        .unwrap_err();
        assert!(format!("{invalid:#}").contains("Invalid TOTP value for field '2FA'"));
    }

    #[test]
    fn test_content_payload_from_kind() {
        assert!(matches!(
            CustomFieldContentPayload::new(ExtraFieldKind::Text, "a".to_string()),
            CustomFieldContentPayload::Text(v) if v == "a"
        ));
        assert!(matches!(
            CustomFieldContentPayload::new(ExtraFieldKind::Hidden, "b".to_string()),
            CustomFieldContentPayload::Hidden(v) if v == "b"
        ));
        assert!(matches!(
            CustomFieldContentPayload::new(ExtraFieldKind::Totp, "c".to_string()),
            CustomFieldContentPayload::Totp(v) if v == "c"
        ));
    }

    #[muon_test::test]
    async fn test_create_custom_with_all_field_types(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const ITEM_TITLE: &str = "My Custom Item";
        const ITEM_NOTE: &str = "Custom note";
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Plus).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        let recorder = api.new_recorder();
        api.handler("/pass/v1/share/MyShareID/item", move |_| {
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
        });

        let item_id = client
            .create_custom(
                &share_id!(SHARE_ID),
                CustomItemCreatePayload {
                    title: ITEM_TITLE.to_string(),
                    note: Some(ITEM_NOTE.to_string()),
                    sections: vec![CustomSectionPayload {
                        section_name: "Section 1".to_string(),
                        section_fields: vec![
                            CustomFieldPayload {
                                field_name: "Text Field".to_string(),
                                content: CustomFieldContentPayload::Text("text value".to_string()),
                            },
                            CustomFieldPayload {
                                field_name: "Hidden Field".to_string(),
                                content: CustomFieldContentPayload::Hidden("secret".to_string()),
                            },
                            CustomFieldPayload {
                                field_name: "TOTP Field".to_string(),
                                content: CustomFieldContentPayload::Totp(
                                    "otpauth://totp/test?secret=JBSWY3DPEHPK3PXP".to_string(),
                                ),
                            },
                            CustomFieldPayload {
                                field_name: "Timestamp Field".to_string(),
                                content: CustomFieldContentPayload::Timestamp(1730000000),
                            },
                        ],
                    }],
                    extra_fields: vec![],
                },
                None,
            )
            .await
            .expect("Should be able to create the custom item");

        assert_eq!(ITEM_ID, item_id.value());

        let request: CreateItemRequest = last_request!(recorder);

        // Decrypt and verify the item content
        let decoded_encrypted_item_key = crate::utils::b64_decode(&request.item_key).unwrap();
        let decrypted_item_key = crate::domain::crypto::decrypt(
            &decoded_encrypted_item_key,
            &TEST_SHARE_KEY,
            EncryptionTag::ItemKey,
        )
        .expect("Should be able to decrypt item key");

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
        assert_eq!(ITEM_NOTE, parsed_item_content.note);

        match parsed_item_content.content {
            ItemContent::Custom(custom) => {
                assert_eq!(1, custom.sections.len());
                let section = &custom.sections[0];
                assert_eq!("Section 1", section.section_name);
                assert_eq!(4, section.section_fields.len());

                // Verify field types
                assert!(matches!(
                    &section.section_fields[0].content,
                    ItemExtraFieldContent::Text(_)
                ));
                assert!(matches!(
                    &section.section_fields[1].content,
                    ItemExtraFieldContent::Hidden(_)
                ));
                assert!(matches!(
                    &section.section_fields[2].content,
                    ItemExtraFieldContent::Totp(_)
                ));
                assert!(matches!(
                    &section.section_fields[3].content,
                    ItemExtraFieldContent::Timestamp(_)
                ));
            }
            _ => panic!("Should be a Custom item"),
        }
    }

    #[muon_test::test]
    async fn test_create_custom_empty_sections(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const ITEM_TITLE: &str = "Empty Custom Item";
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Plus).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        api.handler("/pass/v1/share/MyShareID/item", move |_| {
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
        });

        let item_id = client
            .create_custom(
                &share_id!(SHARE_ID),
                CustomItemCreatePayload {
                    title: ITEM_TITLE.to_string(),
                    note: None,
                    sections: vec![],
                    extra_fields: vec![],
                },
                None,
            )
            .await
            .expect("Should be able to create custom item with empty sections");

        assert_eq!(ITEM_ID, item_id.value());
    }

    #[muon_test::test]
    async fn test_create_custom_trimming(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const ITEM_TITLE: &str = "Trimming Test";
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Plus).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        let recorder = api.new_recorder();
        api.handler("/pass/v1/share/MyShareID/item", move |_| {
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
        });

        let item_id = client
            .create_custom(
                &share_id!(SHARE_ID),
                CustomItemCreatePayload {
                    title: ITEM_TITLE.to_string(),
                    note: None,
                    sections: vec![CustomSectionPayload {
                        section_name: "  Section Name  ".to_string(),
                        section_fields: vec![CustomFieldPayload {
                            field_name: "  Field Name  ".to_string(),
                            content: CustomFieldContentPayload::Text("  value  ".to_string()),
                        }],
                    }],
                    extra_fields: vec![],
                },
                None,
            )
            .await
            .expect("Should trim names and values");

        assert_eq!(ITEM_ID, item_id.value());

        let request: CreateItemRequest = last_request!(recorder);
        let decoded_encrypted_item_key = crate::utils::b64_decode(&request.item_key).unwrap();
        let decrypted_item_key = crate::domain::crypto::decrypt(
            &decoded_encrypted_item_key,
            &TEST_SHARE_KEY,
            EncryptionTag::ItemKey,
        )
        .unwrap();

        let decoded_item_content = crate::utils::b64_decode(&request.content).unwrap();
        let decrypted_item_content = crate::domain::crypto::decrypt(
            &decoded_item_content,
            &decrypted_item_key,
            EncryptionTag::ItemContent,
        )
        .unwrap();

        let parsed_item_content = ItemData::deserialize(&decrypted_item_content).unwrap();

        match parsed_item_content.content {
            ItemContent::Custom(custom) => {
                assert_eq!("Section Name", custom.sections[0].section_name);
                assert_eq!("Field Name", custom.sections[0].section_fields[0].name);
                if let ItemExtraFieldContent::Text(value) =
                    &custom.sections[0].section_fields[0].content
                {
                    assert_eq!("value", value);
                } else {
                    panic!("Expected Text field");
                }
            }
            _ => panic!("Should be a Custom item"),
        }
    }

    #[muon_test::test]
    async fn test_create_custom_invalid_empty_section_name(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const SHARE_ID: &str = "MyShareID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Plus).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        let result = client
            .create_custom(
                &share_id!(SHARE_ID),
                CustomItemCreatePayload {
                    title: "Test".to_string(),
                    note: None,
                    sections: vec![CustomSectionPayload {
                        section_name: "   ".to_string(),
                        section_fields: vec![],
                    }],
                    extra_fields: vec![],
                },
                None,
            )
            .await;

        assert!(result.is_err());
        let err_string = result.unwrap_err().to_string();
        assert!(
            err_string.contains("Section name")
                || err_string.contains("empty")
                || err_string.contains("validating"),
            "Error should be related to validation, got: {}",
            err_string
        );
    }

    #[muon_test::test]
    async fn test_create_custom_invalid_empty_field_name(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const SHARE_ID: &str = "MyShareID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Plus).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        let result = client
            .create_custom(
                &share_id!(SHARE_ID),
                CustomItemCreatePayload {
                    title: "Test".to_string(),
                    note: None,
                    sections: vec![CustomSectionPayload {
                        section_name: "Section".to_string(),
                        section_fields: vec![CustomFieldPayload {
                            field_name: "   ".to_string(),
                            content: CustomFieldContentPayload::Text("value".to_string()),
                        }],
                    }],
                    extra_fields: vec![],
                },
                None,
            )
            .await;

        assert!(result.is_err());
        let err_string = result.unwrap_err().to_string();
        assert!(
            err_string.contains("Field name")
                || err_string.contains("empty")
                || err_string.contains("validating"),
            "Error should be related to validation, got: {}",
            err_string
        );
    }

    #[muon_test::test]
    async fn test_create_custom_multiple_sections(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        const ITEM_TITLE: &str = "Multi-Section Item";
        const SHARE_ID: &str = "MyShareID";
        const ITEM_ID: &str = "MyItemID";

        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Plus).await;
        setup_share_keys(&api, SHARE_ID);
        setup_vault_share(&api, SHARE_ID);

        let recorder = api.new_recorder();
        api.handler("/pass/v1/share/MyShareID/item", move |_| {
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
        });

        let item_id = client
            .create_custom(
                &share_id!(SHARE_ID),
                CustomItemCreatePayload {
                    title: ITEM_TITLE.to_string(),
                    note: None,
                    sections: vec![
                        CustomSectionPayload {
                            section_name: "Section 1".to_string(),
                            section_fields: vec![CustomFieldPayload {
                                field_name: "Field 1".to_string(),
                                content: CustomFieldContentPayload::Text("value1".to_string()),
                            }],
                        },
                        CustomSectionPayload {
                            section_name: "Section 2".to_string(),
                            section_fields: vec![CustomFieldPayload {
                                field_name: "Field 2".to_string(),
                                content: CustomFieldContentPayload::Hidden("secret".to_string()),
                            }],
                        },
                    ],
                    extra_fields: vec![],
                },
                None,
            )
            .await
            .expect("Should create item with multiple sections");

        assert_eq!(ITEM_ID, item_id.value());

        let request: CreateItemRequest = last_request!(recorder);
        let decoded_encrypted_item_key = crate::utils::b64_decode(&request.item_key).unwrap();
        let decrypted_item_key = crate::domain::crypto::decrypt(
            &decoded_encrypted_item_key,
            &TEST_SHARE_KEY,
            EncryptionTag::ItemKey,
        )
        .unwrap();

        let decoded_item_content = crate::utils::b64_decode(&request.content).unwrap();
        let decrypted_item_content = crate::domain::crypto::decrypt(
            &decoded_item_content,
            &decrypted_item_key,
            EncryptionTag::ItemContent,
        )
        .unwrap();

        let parsed_item_content = ItemData::deserialize(&decrypted_item_content).unwrap();

        match parsed_item_content.content {
            ItemContent::Custom(custom) => {
                assert_eq!(2, custom.sections.len());
                assert_eq!("Section 1", custom.sections[0].section_name);
                assert_eq!("Section 2", custom.sections[1].section_name);
            }
            _ => panic!("Should be a Custom item"),
        }
    }
}
