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

use crate::domain::{GroupId, ShareId, ShareRole};
use crate::invite::create::{CreateInvitesRequest, InviteRequest, NewUserInvitesRequest};
use crate::permission::PermissionAction;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, anyhow};
use muon::POST;
use pass_derive::sdk_export;

const SUCCESS_CODE: u32 = 1000;

#[derive(Debug, serde::Deserialize)]
struct CreateInvitesResponse {
    #[serde(rename = "Code")]
    code: u32,
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    #[sdk_export]
    pub async fn share_vault(
        &self,
        share_id: &ShareId,
        email: &str,
        role: &ShareRole,
    ) -> Result<()> {
        self.action_guard(PermissionAction::ShareVault).await?;

        let request = self
            .create_invites_request(share_id, email, role, None, None)
            .await
            .context("Error creating invite to vault request")?;

        self.send_invite(share_id, request)
            .await
            .context("Error sending invite request")?;
        Ok(())
    }

    /// Shares a vault with a group, using the group address as the invitee.
    #[sdk_export]
    pub async fn share_vault_with_group(
        &self,
        share_id: &ShareId,
        group_id: &GroupId,
        role: &ShareRole,
    ) -> Result<()> {
        self.action_guard(PermissionAction::ShareVault).await?;
        let email = self.group_address_for_sharing(group_id).await?;
        self.share_vault(share_id, &email, role).await
    }

    pub(crate) async fn send_invite(
        &self,
        share_id: &ShareId,
        request: InviteRequest,
    ) -> Result<()> {
        match request {
            InviteRequest::ExistingUser(req) => self
                .send_existing_user_invites(share_id, req)
                .await
                .context("Error sending existing user invite")?,
            InviteRequest::NewUser(req) => self
                .send_new_user_invites(share_id, req)
                .await
                .context("Error sending new user invite")?,
        }

        Ok(())
    }

    async fn send_existing_user_invites(
        &self,
        share_id: &ShareId,
        req: CreateInvitesRequest,
    ) -> Result<()> {
        let req = POST!("/pass/v1/share/{share_id}/invite/batch")
            .body_json(req)
            .context("Error creating invites request")?;

        let res = self
            .send(req)
            .await
            .context("Error sending invite request")?;

        let response: CreateInvitesResponse = assert_response!(res);

        if response.code != SUCCESS_CODE {
            return Err(anyhow!(format!("Received invalid code {}", response.code)));
        }

        Ok(())
    }

    async fn send_new_user_invites(
        &self,
        share_id: &ShareId,
        req: NewUserInvitesRequest,
    ) -> Result<()> {
        let req = POST!("/pass/v1/share/{share_id}/invite/new_user/batch")
            .body_json(req)
            .context("Error creating new user invites request")?;

        let res = self
            .send(req)
            .await
            .context("Error sending new user invite request")?;

        let response: CreateInvitesResponse = assert_response!(res);

        if response.code != SUCCESS_CODE {
            return Err(anyhow!(format!("Received invalid code {}", response.code)));
        }

        Ok(())
    }
}
