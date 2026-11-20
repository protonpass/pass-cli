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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct ShareInvitesResponse {
    #[serde(rename = "Invites")]
    invites: Vec<ShareInviteResponse>,
    #[serde(rename = "NewUserInvites")]
    new_user_invites: Vec<NewUserInviteResponse>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_tools::*;

    const SHARE_ID: &str = "ShareID";
    const LIST_PATH: &str = "/pass/v1/share/ShareID/invite";

    fn make_invite_response() -> ShareInviteResponse {
        ShareInviteResponse {
            invite_id: "InviteID".to_string(),
            invited_email: "invited@example.com".to_string(),
            inviter_email: "inviter@example.com".to_string(),
            share_role_id: "2".to_string(),
            target_type: TargetType::Vault.value(),
            target_id: TEST_VAULT_ID.to_string(),
            reminders_sent: 1,
            create_time: 1700000000,
            modify_time: 1700000100,
        }
    }

    fn make_new_user_invite_response(state: u8) -> NewUserInviteResponse {
        NewUserInviteResponse {
            new_user_invite_id: "NewUserInviteID".to_string(),
            state,
            target_type: TargetType::Item.value(),
            target_id: "ItemID".to_string(),
            share_role_id: "3".to_string(),
            invited_email: "new@example.com".to_string(),
            inviter_email: "inviter@example.com".to_string(),
            create_time: 1700000200,
            modify_time: 1700000300,
        }
    }

    #[muon_test::test]
    async fn test_list_share_invites_empty(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(Method::GET, LIST_PATH, move |_| {
            success(ShareInvitesResponse {
                invites: vec![],
                new_user_invites: vec![],
            })
        });

        let invites = client
            .list_share_invites(&share_id!(SHARE_ID))
            .await
            .expect("Should list share invites");

        assert_hit!(handled);
        assert!(invites.invites.is_empty());
        assert!(invites.new_user_invites.is_empty());
    }

    #[muon_test::test]
    async fn test_list_share_invites_processes_response(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(Method::GET, LIST_PATH, move |_| {
            success(ShareInvitesResponse {
                invites: vec![make_invite_response()],
                new_user_invites: vec![
                    make_new_user_invite_response(1),
                    make_new_user_invite_response(2),
                ],
            })
        });

        let invites = client
            .list_share_invites(&share_id!(SHARE_ID))
            .await
            .expect("Should list share invites");

        assert_hit!(handled);

        assert_eq!(1, invites.invites.len());
        let invite = &invites.invites[0];
        assert_eq!("InviteID", invite.id.value());
        assert_eq!("invited@example.com", invite.invited_email);
        assert_eq!("inviter@example.com", invite.inviter_email);
        assert_eq!("2", invite.share_role_id);
        assert!(matches!(invite.target_type, TargetType::Vault));
        assert_eq!(TEST_VAULT_ID, invite.target_id);
        assert_eq!(1, invite.reminders_sent);
        assert_eq!(1700000000, invite.create_time);
        assert_eq!(1700000100, invite.modify_time);

        assert_eq!(2, invites.new_user_invites.len());
        let new_user_invite = &invites.new_user_invites[0];
        assert_eq!("NewUserInviteID", new_user_invite.id);
        assert_eq!(
            NewUserInviteState::WaitingForUserCreation,
            new_user_invite.state
        );
        assert!(matches!(new_user_invite.target_type, TargetType::Item));
        assert_eq!("ItemID", new_user_invite.target_id);
        assert_eq!("3", new_user_invite.share_role_id);
        assert_eq!("new@example.com", new_user_invite.invited_email);
        assert_eq!("inviter@example.com", new_user_invite.inviter_email);
        assert_eq!(1700000200, new_user_invite.create_time);
        assert_eq!(1700000300, new_user_invite.modify_time);
        assert_eq!(
            NewUserInviteState::UserCreated,
            invites.new_user_invites[1].state
        );
    }

    #[muon_test::test]
    async fn test_list_share_invites_invalid_new_user_invite_state(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_vault_share(&api, SHARE_ID);

        api.handler_with_method(Method::GET, LIST_PATH, move |_| {
            success(ShareInvitesResponse {
                invites: vec![],
                new_user_invites: vec![make_new_user_invite_response(9)],
            })
        });

        client
            .list_share_invites(&share_id!(SHARE_ID))
            .await
            .expect_err("Should fail with an invalid new user invite state");
    }

    #[muon_test::test]
    async fn test_list_share_invites_requires_share_permission(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        setup_viewer_vault_share(&api, SHARE_ID);

        let handled = api.handler_with_method(Method::GET, LIST_PATH, move |_| {
            success(ShareInvitesResponse {
                invites: vec![],
                new_user_invites: vec![],
            })
        });

        let error = client
            .list_share_invites(&share_id!(SHARE_ID))
            .await
            .expect_err("Viewers should not be able to list share invites");

        assert_eq!(
            format!("Share {SHARE_ID} does not have sharing permissions"),
            error.to_string()
        );
        assert_not_hit!(handled);
    }

    #[muon_test::test]
    async fn test_list_share_invites_blocked_for_pat_session(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_pat_client(raw_client, &api).await;
        setup_user_access(&api, PlanType::Free);

        let handled = api.handler_with_method(Method::GET, LIST_PATH, move |_| {
            success(ShareInvitesResponse {
                invites: vec![],
                new_user_invites: vec![],
            })
        });

        let error = client
            .list_share_invites(&share_id!(SHARE_ID))
            .await
            .expect_err("PAT sessions should not be able to list share invites");

        assert_eq!(
            "Personal access tokens cannot perform this operation",
            error.to_string()
        );
        assert_not_hit!(handled);
    }
}
