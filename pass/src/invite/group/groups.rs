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

use super::keys::group_response_to_group;
use crate::domain::{Group, GroupId, GroupQuery};
use crate::permission::PermissionAction;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, anyhow};
use pass_derive::sdk_export;

pub(crate) fn select_group(groups: Vec<Group>, query: &GroupQuery) -> Result<Group> {
    let mut matches: Vec<Group> = match query {
        GroupQuery::Id(id) => groups.into_iter().filter(|g| &g.id == id).collect(),
        GroupQuery::Name(name) => groups.into_iter().filter(|g| &g.name == name).collect(),
    };

    match matches.len() {
        0 => match query {
            GroupQuery::Id(id) => Err(anyhow!("Could not find group with id {id}")),
            GroupQuery::Name(name) => Err(anyhow!("Could not find group with name {name}")),
        },
        1 => Ok(matches.remove(0)),
        _ => {
            let ids: Vec<String> = matches.iter().map(|g| g.id.to_string()).collect();
            Err(anyhow!(
                "More than one group matches, use the group id instead. Candidates: {}",
                ids.join(", ")
            ))
        }
    }
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    /// Lists the groups of the organization. Only available to organization admins on business plans.
    #[sdk_export]
    pub async fn list_groups(&self) -> Result<Vec<Group>> {
        self.action_guard(PermissionAction::ListGroups).await?;
        let groups = self.fetch_groups().await?;
        Ok(groups.into_iter().map(group_response_to_group).collect())
    }

    /// Finds a group by its id or its exact name.
    pub async fn find_group(&self, query: &GroupQuery) -> Result<Group> {
        self.not_personal_access_token_guard()?;
        let groups = self
            .fetch_groups()
            .await?
            .into_iter()
            .map(group_response_to_group)
            .collect();
        select_group(groups, query)
    }

    /// Finds a group by its id.
    #[sdk_export]
    pub async fn find_group_by_id(&self, group_id: &GroupId) -> Result<Group> {
        self.find_group(&GroupQuery::Id(group_id.clone())).await
    }

    /// Finds a group by its exact name.
    #[sdk_export]
    pub async fn find_group_by_name(&self, name: &str) -> Result<Group> {
        self.find_group(&GroupQuery::Name(name.to_string())).await
    }

    pub(crate) async fn group_address_for_sharing(&self, group_id: &GroupId) -> Result<String> {
        let group = self
            .find_group(&GroupQuery::Id(group_id.clone()))
            .await
            .context("Error finding group")?;
        let email = group
            .email
            .ok_or_else(|| anyhow!("Group has no address and cannot be shared with"))?;
        let keys = self
            .get_keys_for_email(&email, false)
            .await
            .context("Error fetching keys for group address")?;
        if keys.is_empty() {
            return Err(anyhow!(
                "Group address has no keys and cannot be shared with"
            ));
        }
        Ok(email)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invite::group::keys::{GetGroupsResponse, GroupResponse};
    use crate::test_tools::*;
    use muon::rest::core::v4::addresses;

    fn group_response(id: &str, name: &str, email: Option<&str>) -> GroupResponse {
        GroupResponse {
            id: id.to_string(),
            name: name.to_string(),
            address: email.map(|e| addresses::Address {
                id: format!("addr-{id}"),
                email: e.to_string(),
                keys: vec![],
            }),
            permissions: 1,
            create_time: 0,
            flags: 0,
            group_visibility: 1,
            member_visibility: 1,
            description: String::new(),
        }
    }

    fn organization_response(can_update: bool) -> serde_json::Value {
        serde_json::json!({
            "Code": 1000,
            "Organization": {
                "CanUpdate": can_update,
                "Settings": {
                    "ShareMode": 0,
                    "ShareAcceptMode": 0,
                    "ItemShareMode": 0,
                    "PublicLinkMode": 0,
                    "ForceLockSeconds": 0,
                    "ExportMode": 0,
                    "PasswordPolicy": {
                        "RandomPasswordAllowed": true,
                        "RandomPasswordMinLength": 4,
                        "RandomPasswordMaxLength": 64,
                        "RandomPasswordMustIncludeNumbers": true,
                        "RandomPasswordMustIncludeSymbols": true,
                        "RandomPasswordMustIncludeUppercase": true,
                        "MemorablePasswordAllowed": true,
                        "MemorablePasswordMinWords": 4,
                        "MemorablePasswordMaxWords": 8,
                        "MemorablePasswordMustCapitalize": true,
                        "MemorablePasswordMustIncludeNumbers": true
                    },
                    "VaultCreateMode": 0,
                    "AliasCreateMode": 0
                }
            }
        })
    }

    #[muon_test::test]
    async fn list_groups_maps_groups_for_org_admin(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Business).await;
        api.handler("/pass/v1/organization", |_| {
            success(organization_response(true))
        });
        let handled = api.handler_with_method(Method::GET, "/core/v4/groups", |_| {
            success(GetGroupsResponse {
                groups: vec![
                    group_response("g1", "Group 1", Some("g1@test.com")),
                    group_response("g2", "Group 2", None),
                ],
            })
        });

        let groups = client.list_groups().await.expect("Should list groups");

        assert_hit!(handled);
        assert_eq!(2, groups.len());
        assert_eq!("g1", groups[0].id.value());
        assert_eq!("Group 1", groups[0].name);
        assert_eq!(Some("g1@test.com".to_string()), groups[0].email);
        assert_eq!(None, groups[1].email);
    }

    #[muon_test::test]
    async fn list_groups_rejects_free_plan(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        let handled = api.handler_with_method(Method::GET, "/core/v4/groups", |_| {
            success(GetGroupsResponse { groups: vec![] })
        });

        let err = client.list_groups().await.unwrap_err();

        assert!(err.to_string().contains("business plans"));
        assert_not_hit!(handled);
    }

    #[muon_test::test]
    async fn list_groups_rejects_plus_plan(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Plus).await;

        let err = client.list_groups().await.unwrap_err();

        assert!(err.to_string().contains("business plans"));
    }

    #[muon_test::test]
    async fn list_groups_rejects_non_admin(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Business).await;
        api.handler("/pass/v1/organization", |_| {
            success(organization_response(false))
        });
        let handled = api.handler_with_method(Method::GET, "/core/v4/groups", |_| {
            success(GetGroupsResponse { groups: vec![] })
        });

        let err = client.list_groups().await.unwrap_err();

        assert!(err.to_string().contains("organization admins"));
        assert_not_hit!(handled);
    }

    #[muon_test::test]
    async fn list_groups_rejects_personal_access_token(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        setup(&api);
        setup_user_access(&api, PlanType::Business);
        let client = make_test_pass_pat_client(raw_client, &api).await;

        let err = client.list_groups().await.unwrap_err();

        assert!(err.to_string().contains("Personal access tokens"));
    }

    #[muon_test::test]
    async fn group_address_for_sharing_fails_without_address(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        api.handler_with_method(Method::GET, "/core/v4/groups", |_| {
            success(GetGroupsResponse {
                groups: vec![group_response("g1", "Group 1", None)],
            })
        });

        let err = client
            .group_address_for_sharing(&GroupId::new("g1".to_string()))
            .await
            .unwrap_err();

        assert!(err.to_string().contains("no address"));
    }

    #[muon_test::test]
    async fn group_address_for_sharing_fails_without_keys(server: muon_test::Server) {
        let (raw_client, api) = server.client::<()>();
        let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
        api.handler_with_method(Method::GET, "/core/v4/groups", |_| {
            success(GetGroupsResponse {
                groups: vec![group_response("g1", "Group 1", Some("g1@test.com"))],
            })
        });
        api.handler("/core/v4/keys/all", |_| {
            success(serde_json::json!({ "Code": 1000, "Address": { "Keys": [] } }))
        });

        let err = client
            .group_address_for_sharing(&GroupId::new("g1".to_string()))
            .await
            .unwrap_err();

        assert!(err.to_string().contains("no keys"));
    }

    fn group(id: &str, name: &str) -> Group {
        Group {
            id: GroupId::new(id.to_string()),
            name: name.to_string(),
            email: None,
        }
    }

    #[test]
    fn select_by_id() {
        let groups = vec![group("1", "a"), group("2", "b")];
        let found = select_group(groups, &GroupQuery::Id(GroupId::new("2".into()))).unwrap();
        assert_eq!("b", found.name);
    }

    #[test]
    fn select_by_name() {
        let groups = vec![group("1", "a"), group("2", "b")];
        let found = select_group(groups, &GroupQuery::Name("a".into())).unwrap();
        assert_eq!("1", found.id.value());
    }

    #[test]
    fn select_missing_fails() {
        let groups = vec![group("1", "a")];
        assert!(select_group(groups, &GroupQuery::Name("x".into())).is_err());
    }

    #[test]
    fn select_ambiguous_lists_candidates() {
        let groups = vec![group("1", "a"), group("2", "a")];
        let err = select_group(groups, &GroupQuery::Name("a".into())).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains('1') && msg.contains('2'));
    }
}
