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

use crate::domain::{AccountType, ItemContent, ItemId, PermissionFlag, ShareId, ShareType};
use crate::organization::{OrganizationAliasCreateMode, OrganizationVaultCreateMode};
use crate::{PassClient, PassClientContext, PassPlan, PlanType};
use anyhow::{Context, Result, anyhow};
use proton_pass_types::FolderId;

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionAction {
    CreateVault,
    UpdateVault {
        share_id: ShareId,
    },
    DeleteVault {
        share_id: ShareId,
    },

    UpdateItem {
        share_id: ShareId,
        item_id: ItemId,
    },
    DeleteItem {
        share_id: ShareId,
        item_id: ItemId,
    },

    CreateItem {
        share_id: ShareId,
    },
    CreateAlias {
        share_id: ShareId,
    },
    CreateIdentity {
        share_id: ShareId,
    },
    CreateCreditCard {
        share_id: ShareId,
    },
    CreateCustomItem {
        share_id: ShareId,
    },
    CreateWifi {
        share_id: ShareId,
    },
    CreateSshKey {
        share_id: ShareId,
    },

    CreateFolder {
        share_id: ShareId,
    },
    UpdateFolder {
        share_id: ShareId,
        folder_id: FolderId,
    },
    DeleteFolder {
        share_id: ShareId,
        folder_id: FolderId,
    },
    ShareFolder {
        share_id: ShareId,
        folder_id: FolderId,
    },

    // Personal access token restricted operations
    ShareVault,
    ListGroups,
    AcceptInvite,
    RejectInvite,
    ListInvites,
    ManageShareInvites {
        share_id: ShareId,
    },
}

display_for_enum!(PermissionAction);

impl<C: PassClientContext> PassClient<C> {
    pub(crate) fn not_personal_access_token_guard(&self) -> Result<()> {
        match self.account_type() {
            AccountType::PersonalAccessToken => {
                return Err(anyhow!(
                    "Personal access tokens cannot perform this operation"
                ));
            }
            AccountType::AgentSession => {
                return Err(anyhow!("Agent sessions cannot perform this operation"));
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) async fn action_guard(&self, action: PermissionAction) -> Result<()> {
        let user_access = self
            .get_user_access()
            .await
            .context("Error getting user access data")?;

        match action {
            PermissionAction::CreateVault => {
                self.not_personal_access_token_guard()?;
                self.create_vault_guard(user_access.plan).await
            }
            PermissionAction::UpdateVault { share_id } => self.update_vault_guard(share_id).await,
            PermissionAction::DeleteVault { share_id } => {
                self.not_personal_access_token_guard()?;
                self.delete_vault_guard(share_id).await
            }
            PermissionAction::CreateItem { share_id } => self.create_item_guard(share_id).await,
            PermissionAction::UpdateItem { share_id, item_id } => {
                self.update_item_guard(share_id, item_id).await
            }
            PermissionAction::DeleteItem { share_id, item_id } => {
                self.delete_item_guard(share_id, item_id).await
            }
            PermissionAction::CreateAlias { share_id } => {
                self.create_item_guard(share_id).await?;
                self.create_alias_guard(user_access.plan).await
            }
            PermissionAction::CreateIdentity { share_id } => self.create_item_guard(share_id).await,
            PermissionAction::CreateCreditCard { share_id } => {
                self.create_item_guard(share_id).await
            }
            PermissionAction::CreateWifi { share_id } => {
                self.create_item_guard(share_id).await?;
                self.user_paid_guard(user_access.plan).await
            }
            PermissionAction::CreateCustomItem { share_id } => {
                self.create_item_guard(share_id).await?;
                self.user_paid_guard(user_access.plan).await
            }
            PermissionAction::CreateSshKey { share_id } => {
                self.create_item_guard(share_id).await?;
                self.user_paid_guard(user_access.plan).await
            }
            PermissionAction::ShareVault => self.not_personal_access_token_guard(),
            PermissionAction::ListGroups => {
                self.not_personal_access_token_guard()?;
                self.list_groups_guard(user_access.plan.plan_type).await
            }
            PermissionAction::AcceptInvite => self.not_personal_access_token_guard(),
            PermissionAction::RejectInvite => self.not_personal_access_token_guard(),
            PermissionAction::ListInvites => self.not_personal_access_token_guard(),
            PermissionAction::ManageShareInvites { share_id } => {
                self.not_personal_access_token_guard()?;
                self.manage_share_invites_guard(share_id).await
            }
            PermissionAction::CreateFolder { share_id } => {
                self.create_folder_guard(share_id).await?;
                self.user_paid_guard(user_access.plan).await
            }
            PermissionAction::UpdateFolder {
                share_id,
                folder_id,
            } => {
                self.update_folder_guard(share_id, folder_id).await?;
                self.user_paid_guard(user_access.plan).await
            }
            PermissionAction::DeleteFolder {
                share_id,
                folder_id,
            } => {
                self.delete_folder_guard(share_id, folder_id).await?;
                self.user_paid_guard(user_access.plan).await
            }
            PermissionAction::ShareFolder {
                share_id,
                folder_id,
            } => {
                self.not_personal_access_token_guard()?;
                self.share_folder_guard(share_id, folder_id).await?;
                self.user_paid_guard(user_access.plan).await
            }
        }
    }

    async fn list_groups_guard(&self, plan_type: PlanType) -> Result<()> {
        if plan_type != PlanType::Business {
            return Err(anyhow!(
                "This operation is only available for business plans"
            ));
        }
        match self.get_organization_policy_for_plan(plan_type).await? {
            Some(info) if info.can_update => Ok(()),
            _ => Err(anyhow!("Only organization admins can list groups")),
        }
    }

    async fn create_vault_guard(&self, plan: PassPlan) -> Result<()> {
        self.check_organization_vault_creation(plan.plan_type)
            .await?;

        let vault_limit = match plan.vault_limit {
            None => return Ok(()),
            Some(limit) => limit,
        };

        let vaults = self.list_vaults().await.context("Error listing vaults")?;
        let vault_count = vaults.len();
        if vault_count < vault_limit as usize {
            Ok(())
        } else {
            Err(anyhow!(
                "Cannot create a new vault ({vault_count}/{vault_limit})"
            ))
        }
    }

    async fn check_organization_vault_creation(&self, plan_type: PlanType) -> Result<()> {
        let org_policy = self.get_organization_policy_for_plan(plan_type).await?;

        // If no organization policy applies, allow vault creation
        let Some(org_policy) = org_policy else {
            return Ok(());
        };

        let is_org_admin = org_policy.can_update;
        match org_policy.settings.vault_create_mode {
            OrganizationVaultCreateMode::Allowed => Ok(()),
            OrganizationVaultCreateMode::OnlyOrgAdmins => {
                if is_org_admin {
                    return Ok(());
                }
                Err(anyhow!(
                    "Your organization does not allow you to create new vaults"
                ))
            }
            OrganizationVaultCreateMode::OnlyOrgAdminsAndPersonalVault => {
                if is_org_admin {
                    return Ok(());
                }
                // Check if user already owns a vault (Personal Vault)
                let shares = self.list_shares().await?;
                let has_owned_vault = shares
                    .iter()
                    .filter(|share| share.is_vault_share() && share.is_owner())
                    .count()
                    > 0;

                if !has_owned_vault {
                    return Ok(());
                }
                Err(anyhow!(
                    "Your organization only allows you to create a personal vault, but you already have one"
                ))
            }
        }
    }

    async fn check_organization_alias_creation(&self, plan_type: PlanType) -> Result<()> {
        let org_policy = self.get_organization_policy_for_plan(plan_type).await?;

        // If no organization policy applies, allow alias creation
        let Some(org_policy) = org_policy else {
            return Ok(());
        };

        match org_policy.settings.alias_create_mode {
            OrganizationAliasCreateMode::AllowedForAllMembers => Ok(()),
            OrganizationAliasCreateMode::Nobody => Err(anyhow!(
                "Your organization does not allow you to create aliases"
            )),
        }
    }

    async fn update_vault_guard(&self, share_id: ShareId) -> Result<()> {
        let share = self
            .get_share(&share_id)
            .await
            .context("Error getting share")?;
        if !share.is_vault_share() {
            return Err(anyhow!("Cannot update vault with a non-vault share"));
        }

        let permission = share.permission;
        if permission.has_flag(PermissionFlag::Admin) || permission.has_flag(PermissionFlag::Update)
        {
            Ok(())
        } else {
            Err(anyhow!("Cannot update vault due to permissions"))
        }
    }

    async fn delete_vault_guard(&self, share_id: ShareId) -> Result<()> {
        let share = self
            .get_share(&share_id)
            .await
            .context("Error getting share")?;
        if !share.is_vault_share() {
            return Err(anyhow!("Cannot delete vault with a non-vault share"));
        }

        let permission = share.permission;
        if permission.has_flag(PermissionFlag::Admin) || permission.has_flag(PermissionFlag::Delete)
        {
            Ok(())
        } else {
            Err(anyhow!("Cannot delete vault due to permissions"))
        }
    }

    async fn create_item_guard(&self, share_id: ShareId) -> Result<()> {
        let share = self
            .get_share(&share_id)
            .await
            .context("Error getting share")?;
        if share.is_item_share() {
            return Err(anyhow!("Cannot create an item with an item share"));
        }

        let permission = share.permission;
        if permission.has_flag(PermissionFlag::Admin) || permission.has_flag(PermissionFlag::Create)
        {
            Ok(())
        } else {
            Err(anyhow!("Cannot create new item due to permissions"))
        }
    }

    async fn create_folder_guard(&self, share_id: ShareId) -> Result<()> {
        let share = self
            .get_share(&share_id)
            .await
            .context("Error getting share")?;
        if share.is_item_share() {
            return Err(anyhow!("Cannot create a folder with an item share"));
        }

        let permission = share.permission;
        if permission.has_flag(PermissionFlag::Admin) || permission.has_flag(PermissionFlag::Create)
        {
            Ok(())
        } else {
            Err(anyhow!("Cannot create new folder due to permissions"))
        }
    }

    async fn create_alias_guard(&self, plan: PassPlan) -> Result<()> {
        self.check_organization_alias_creation(plan.plan_type)
            .await?;

        let alias_limit = match plan.alias_limit {
            None => return Ok(()),
            Some(limit) => limit,
        };

        let all_shares = self.list_shares().await?;
        let mut all_items = vec![];
        for share in all_shares {
            let items = self
                .list_items(&share.id)
                .await
                .context("Error getting items")?;
            all_items.extend(items);
        }

        let alias_count = all_items
            .iter()
            .filter(|i| matches!(i.content.content, ItemContent::Alias(_)))
            .count();

        if alias_count < alias_limit as usize {
            Ok(())
        } else {
            Err(anyhow!(
                "Cannot create a new alias ({alias_count}/{alias_limit})"
            ))
        }
    }

    async fn update_item_guard(&self, share_id: ShareId, item_id: ItemId) -> Result<()> {
        let share = self
            .get_share(&share_id)
            .await
            .context("Error getting share")?;
        if let ShareType::Item {
            item_id: share_item_id,
            ..
        } = share.share_type
            && share_item_id != item_id
        {
            return Err(anyhow!(
                "Cannot update an item with an item share not for that item"
            ));
        }

        let permission = share.permission;
        if permission.has_flag(PermissionFlag::Admin) || permission.has_flag(PermissionFlag::Update)
        {
            Ok(())
        } else {
            Err(anyhow!("Cannot update item due to permissions"))
        }
    }

    async fn update_folder_guard(&self, share_id: ShareId, folder_id: FolderId) -> Result<()> {
        self.generic_folder_guard(share_id, folder_id, "update", Some(PermissionFlag::Update))
            .await
    }

    async fn delete_folder_guard(&self, share_id: ShareId, folder_id: FolderId) -> Result<()> {
        self.generic_folder_guard(share_id, folder_id, "delete", Some(PermissionFlag::Delete))
            .await
    }

    async fn manage_share_invites_guard(&self, share_id: ShareId) -> Result<()> {
        self.get_share(&share_id)
            .await
            .context("Error getting share")?
            .can_share_guard()
    }

    async fn share_folder_guard(&self, share_id: ShareId, folder_id: FolderId) -> Result<()> {
        self.generic_folder_guard(share_id, folder_id, "share", None)
            .await
    }

    async fn generic_folder_guard(
        &self,
        share_id: ShareId,
        _folder_id: FolderId,
        action: &str,
        permission_flag: Option<PermissionFlag>,
    ) -> Result<()> {
        let share = self
            .get_share(&share_id)
            .await
            .context("Error getting share")?;

        if share.is_item_share() {
            return Err(anyhow!("Cannot {action} a folder with an item share"));
        }

        let permission = share.permission;
        if permission.has_flag(PermissionFlag::Admin) {
            return Ok(());
        }

        if let Some(permission_flag) = permission_flag {
            if permission.has_flag(permission_flag) {
                Ok(())
            } else {
                Err(anyhow!("Cannot {action} folder due to permissions"))
            }
        } else {
            Ok(())
        }
    }

    async fn delete_item_guard(&self, share_id: ShareId, item_id: ItemId) -> Result<()> {
        let share = self
            .get_share(&share_id)
            .await
            .context("Error getting share")?;
        if let ShareType::Item {
            item_id: share_item_id,
            ..
        } = share.share_type
            && share_item_id != item_id
        {
            return Err(anyhow!(
                "Cannot delete an item with an item share not for that item"
            ));
        }

        let permission = share.permission;
        if permission.has_flag(PermissionFlag::Admin) || permission.has_flag(PermissionFlag::Delete)
        {
            Ok(())
        } else {
            Err(anyhow!("Cannot delete item due to permissions"))
        }
    }

    async fn user_paid_guard(&self, plan: PassPlan) -> Result<()> {
        match plan.plan_type {
            PlanType::Free => Err(anyhow!(
                "Your plan does not include creating this type of item"
            )),
            PlanType::Plus | PlanType::Business => Ok(()),
        }
    }
}
