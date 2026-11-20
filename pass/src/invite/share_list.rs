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

use crate::domain::{InviteId, ShareId, TargetType};
use crate::permission::PermissionAction;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, anyhow};
use muon::GET;
use pass_derive::sdk_export;

#[derive(Clone, Debug, serde::Deserialize)]
struct ShareInvitesResponse {
    #[serde(rename = "Invites")]
    invites: Vec<ShareInviteResponse>,
    #[serde(rename = "NewUserInvites")]
    new_user_invites: Vec<NewUserInviteResponse>,
}

#[derive(Clone, Debug, serde::Deserialize)]
struct ShareInviteResponse {
    #[serde(rename = "InviteID")]
    invite_id: String,
    #[serde(rename = "InvitedEmail")]
    invited_email: String,
    #[serde(rename = "InviterEmail")]
    inviter_email: String,
    #[serde(rename = "ShareRoleID")]
    share_role_id: String,
    #[serde(rename = "TargetType")]
    target_type: u8,
    #[serde(rename = "TargetID")]
    target_id: String,
    #[serde(rename = "RemindersSent")]
    reminders_sent: u8,
    #[serde(rename = "CreateTime")]
    create_time: i64,
    #[serde(rename = "ModifyTime")]
    modify_time: i64,
}

#[derive(Clone, Debug, serde::Deserialize)]
struct NewUserInviteResponse {
    #[serde(rename = "NewUserInviteID")]
    new_user_invite_id: String,
    #[serde(rename = "State")]
    state: u8,
    #[serde(rename = "TargetType")]
    target_type: u8,
    #[serde(rename = "TargetID")]
    target_id: String,
    #[serde(rename = "ShareRoleID")]
    share_role_id: String,
    #[serde(rename = "InvitedEmail")]
    invited_email: String,
    #[serde(rename = "InviterEmail")]
    inviter_email: String,
    #[serde(rename = "CreateTime")]
    create_time: i64,
    #[serde(rename = "ModifyTime")]
    modify_time: i64,
}

#[sdk_export]
#[derive(Clone, Debug)]
pub struct ShareInvite {
    pub id: InviteId,
    pub invited_email: String,
    pub inviter_email: String,
    pub share_role_id: String,
    pub target_type: TargetType,
    pub target_id: String,
    pub reminders_sent: u8,
    pub create_time: i64,
    pub modify_time: i64,
}

#[sdk_export]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewUserInviteState {
    WaitingForUserCreation,
    UserCreated,
}

impl NewUserInviteState {
    fn from_value(value: u8) -> Result<Self> {
        match value {
            1 => Ok(Self::WaitingForUserCreation),
            2 => Ok(Self::UserCreated),
            _ => Err(anyhow!("Invalid new user invite state: {value}")),
        }
    }
}

#[sdk_export]
#[derive(Clone, Debug)]
pub struct NewUserInvite {
    pub id: String,
    pub state: NewUserInviteState,
    pub target_type: TargetType,
    pub target_id: String,
    pub share_role_id: String,
    pub invited_email: String,
    pub inviter_email: String,
    pub create_time: i64,
    pub modify_time: i64,
}

#[sdk_export]
#[derive(Clone, Debug)]
pub struct ShareInvites {
    pub invites: Vec<ShareInvite>,
    pub new_user_invites: Vec<NewUserInvite>,
}

impl TryFrom<ShareInviteResponse> for ShareInvite {
    type Error = anyhow::Error;

    fn try_from(value: ShareInviteResponse) -> Result<Self> {
        Ok(Self {
            id: InviteId::new(value.invite_id),
            invited_email: value.invited_email,
            inviter_email: value.inviter_email,
            share_role_id: value.share_role_id,
            target_type: TargetType::from_value(value.target_type)?,
            target_id: value.target_id,
            reminders_sent: value.reminders_sent,
            create_time: value.create_time,
            modify_time: value.modify_time,
        })
    }
}

impl TryFrom<NewUserInviteResponse> for NewUserInvite {
    type Error = anyhow::Error;

    fn try_from(value: NewUserInviteResponse) -> Result<Self> {
        Ok(Self {
            id: value.new_user_invite_id,
            state: NewUserInviteState::from_value(value.state)?,
            target_type: TargetType::from_value(value.target_type)?,
            target_id: value.target_id,
            share_role_id: value.share_role_id,
            invited_email: value.invited_email,
            inviter_email: value.inviter_email,
            create_time: value.create_time,
            modify_time: value.modify_time,
        })
    }
}

impl TryFrom<ShareInvitesResponse> for ShareInvites {
    type Error = anyhow::Error;

    fn try_from(value: ShareInvitesResponse) -> Result<Self> {
        Ok(Self {
            invites: value
                .invites
                .into_iter()
                .map(ShareInvite::try_from)
                .collect::<Result<_>>()?,
            new_user_invites: value
                .new_user_invites
                .into_iter()
                .map(NewUserInvite::try_from)
                .collect::<Result<_>>()?,
        })
    }
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    #[sdk_export]
    pub async fn list_share_invites(&self, share_id: &ShareId) -> Result<ShareInvites> {
        self.action_guard(PermissionAction::ManageShareInvites {
            share_id: share_id.clone(),
        })
        .await?;

        let res = self
            .send(GET!("/pass/v1/share/{share_id}/invite"))
            .await
            .context("Error fetching share invites")?;
        let response: ShareInvitesResponse = assert_response!(res);

        ShareInvites::try_from(response).context("Error parsing share invites")
    }
}
