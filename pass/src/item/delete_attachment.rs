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

use crate::domain::{AttachmentId, ItemId, ShareId};
use crate::permission::PermissionAction;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, bail};
use pass_derive::sdk_export;

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    /// Deletes attachments from an item.
    ///
    /// The attachments are unlinked from the item's latest revision, in batches of up to
    /// [`crate::item::upload_attachment::LINK_FILES_REMOVE_BATCH`] per request.
    #[sdk_export]
    pub async fn delete_attachments(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
        attachment_ids: Vec<AttachmentId>,
    ) -> Result<()> {
        if attachment_ids.is_empty() {
            bail!("No attachments to delete");
        }
        self.action_guard(PermissionAction::UpdateItem {
            share_id: share_id.clone(),
            item_id: item_id.clone(),
        })
        .await?;

        let item = self
            .fetch_item_revision(share_id, item_id)
            .await
            .context("Error fetching item revision")?;
        self.link_attachments(share_id, item_id, &item, &[], &attachment_ids)
            .await
            .context("Error unlinking attachments from item")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlanType;
    use crate::domain::ItemState;
    use crate::item::get_one::GetItemResponse;
    use crate::test_tools::*;

    const SHARE_ID: &str = "TEST_SHARE_ID";
    const ITEM_ID: &str = "TEST_ITEM_ID";
    const REVISION: u64 = 3;

    #[derive(serde::Deserialize)]
    struct LinkBody {
        #[serde(rename = "ItemRevision")]
        item_revision: u64,
        #[serde(rename = "FilesToAdd")]
        files_to_add: Vec<serde_json::Value>,
        #[serde(rename = "FilesToRemove")]
        files_to_remove: Vec<String>,
    }

    fn setup_item(api: &ProtonAPI) {
        let revision = ItemRevisionBuilder::new(ITEM_ID.to_string())
            .with_revision(REVISION)
            .with_state(ItemState::Active as u8)
            .build();
        api.handler_with_method(
            Method::GET,
            format!("/pass/v1/share/{SHARE_ID}/item/{ITEM_ID}"),
            move |_| {
                success(GetItemResponse {
                    item: revision.clone(),
                })
            },
        );
    }

    fn setup_link_endpoint(api: &ProtonAPI, calls: usize) {
        for _ in 0..calls {
            api.handler_with_method(
                Method::POST,
                format!("/pass/v1/share/{SHARE_ID}/item/{ITEM_ID}/link_files"),
                |_| success_code(),
            );
        }
    }

    fn link_bodies(
        requests: impl IntoIterator<Item = muon_test::server::Request<Vec<u8>>>,
    ) -> Vec<LinkBody> {
        requests
            .into_iter()
            .filter(|r| r.uri().path().ends_with("/link_files"))
            .map(|r| serde_json::from_slice(r.body()).unwrap())
            .collect()
    }

    #[muon_test::test]
    async fn test_delete_attachments_unlinks_files(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);
        setup_item(&api);
        setup_link_endpoint(&api, 1);
        let recorder = api.new_recorder();

        client
            .delete_attachments(
                &share_id!(SHARE_ID),
                &item_id!(ITEM_ID),
                vec![
                    AttachmentId::new("FILE_A".to_string()),
                    AttachmentId::new("FILE_B".to_string()),
                ],
            )
            .await
            .expect("delete should succeed");

        let bodies = link_bodies(recorder.read());
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0].item_revision, REVISION);
        assert!(bodies[0].files_to_add.is_empty());
        assert_eq!(bodies[0].files_to_remove, vec!["FILE_A", "FILE_B"]);
    }

    #[muon_test::test]
    async fn test_delete_attachments_batches_removals(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);
        setup_item(&api);
        setup_link_endpoint(&api, 2);
        let recorder = api.new_recorder();

        let ids = (0..101)
            .map(|i| AttachmentId::new(format!("FILE_{i}")))
            .collect();
        client
            .delete_attachments(&share_id!(SHARE_ID), &item_id!(ITEM_ID), ids)
            .await
            .expect("delete should succeed");

        let bodies = link_bodies(recorder.read());
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0].files_to_remove.len(), 100);
        assert_eq!(bodies[1].files_to_remove.len(), 1);
        assert!(bodies.iter().all(|b| b.item_revision == REVISION));
    }

    #[muon_test::test]
    async fn test_delete_attachments_reports_failed_batch(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);
        setup_item(&api);
        setup_link_endpoint(&api, 1);

        let ids = (0..101)
            .map(|i| AttachmentId::new(format!("FILE_{i}")))
            .collect();
        let err = client
            .delete_attachments(&share_id!(SHARE_ID), &item_id!(ITEM_ID), ids)
            .await
            .expect_err("second batch should fail");

        assert!(format!("{err:#}").contains("batch 2 of 2 failed"));
    }

    #[muon_test::test]
    async fn test_delete_attachments_rejects_empty_list(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        let recorder = api.new_recorder();

        client
            .delete_attachments(&share_id!(SHARE_ID), &item_id!(ITEM_ID), vec![])
            .await
            .expect_err("empty delete should be rejected");

        assert!(link_bodies(recorder.read()).is_empty());
    }
}
