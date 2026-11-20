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

use crate::common::CodeResponse;
use crate::domain::{InviteId, ShareId};
use crate::permission::PermissionAction;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result};
use muon::DELETE;
use pass_derive::sdk_export;

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    #[sdk_export]
    pub async fn cancel_invite(&self, share_id: &ShareId, invite_id: &InviteId) -> Result<()> {
        self.action_guard(PermissionAction::ManageShareInvites {
            share_id: share_id.clone(),
        })
        .await?;

        let res = self
            .send(DELETE!("/pass/v1/share/{share_id}/invite/{invite_id}"))
            .await
            .context("Error sending cancel invite request")?;

        let response: CodeResponse = assert_response!(res);
        response.success_guard()?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_tools::*;

    const SHARE_ID: &str = "ShareID";
    const INVITE_ID: &str = "InviteID";
    const CANCEL_PATH: &str = "/pass/v1/share/ShareID/invite/InviteID";

    #[muon_test::test]
    async fn test_cancel_invite(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(Method::DELETE, CANCEL_PATH, |_| success_code());

        client
            .cancel_invite(&share_id!(SHARE_ID), &InviteId::new(INVITE_ID.to_string()))
            .await
            .expect("Should be able to cancel invite");

        assert_hit!(handled);
    }

    #[muon_test::test]
    async fn test_cancel_invite_requires_share_permission(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;

        setup_viewer_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(Method::DELETE, CANCEL_PATH, |_| success_code());

        let error = client
            .cancel_invite(&share_id!(SHARE_ID), &InviteId::new(INVITE_ID.to_string()))
            .await
            .expect_err("Viewers should not be able to cancel invites");

        assert_eq!(
            format!("Share {SHARE_ID} does not have sharing permissions"),
            error.to_string()
        );
        assert_not_hit!(handled);
    }

    #[muon_test::test]
    async fn test_cancel_invite_blocked_for_pat_session(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_pat_client(raw_client, &api).await;
        setup_user_access(&api, PlanType::Free);

        let handled = api.handler_with_method(Method::DELETE, CANCEL_PATH, |_| success_code());

        let error = client
            .cancel_invite(&share_id!(SHARE_ID), &InviteId::new(INVITE_ID.to_string()))
            .await
            .expect_err("PAT sessions should not be able to cancel invites");

        assert_eq!(
            "Personal access tokens cannot perform this operation",
            error.to_string()
        );
        assert_not_hit!(handled);
    }

    #[muon_test::test]
    async fn test_cancel_invite_error_response(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(Method::DELETE, CANCEL_PATH, |_| {
            response_from_status_and_payload(
                422,
                serde_json::json!({"Code": 2001, "Error": "Invalid invite"}),
            )
        });

        client
            .cancel_invite(&share_id!(SHARE_ID), &InviteId::new(INVITE_ID.to_string()))
            .await
            .expect_err("Should fail when the API returns an error");

        assert_hit!(handled);
    }
}
