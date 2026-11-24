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

use crate::commands::item::list::{FilterState, FilterType, ListItemsQuery, SortBy};
use crate::commands::share_target::ShareTarget;
use crate::commands::{OutputFormat, Role, settings_helper};
use crate::helpers::CliPassClient as PassClient;
use anyhow::{Result, anyhow};
use clap::Subcommand;
use pass::domain::{ItemId, ShareId};

pub mod agent_monitor;
pub mod alias;
pub mod attachment;
mod common;
pub mod create;
pub mod delete;
pub mod list;
pub mod member;
pub mod r#move;
pub mod share;
pub mod totp;
pub mod trash;
pub mod untrash;
pub mod update;
pub mod view;

// Re-export common types for use by other modules (used by internal folder commands)
#[allow(unused_imports)]
pub use common::{ItemQuery, ShareQuery};

#[derive(Subcommand)]
pub enum ItemCommands {
    #[command(about = "List items in a vault")]
    List {
        #[arg(long, help = "Share ID of the vault to list items from")]
        share_id: Option<String>,
        #[arg(
            long = "vault-name",
            value_name = "VAULT_NAME",
            conflicts_with = "share_id",
            help = "Name of the vault to list items from"
        )]
        vault_name_long: Option<String>,
        #[arg(
            value_name = "VAULT_NAME",
            conflicts_with = "share_id",
            conflicts_with = "vault_name_long",
            help = "Name of the vault to list items from (positional)"
        )]
        vault_name_pos: Option<String>,
        #[arg(
            long,
            help = "Filter items by type (note, login, alias, credit-card, identity, ssh-key, wifi, custom)"
        )]
        filter_type: Option<FilterType>,
        #[arg(long, help = "Filter items by state (active, trashed)")]
        filter_state: Option<FilterState>,
        #[arg(
            long,
            help = "Sort items (alphabetic-asc, alphabetic-desc, created-asc, created-desc)"
        )]
        sort_by: Option<SortBy>,
        #[arg(long)]
        output: Option<OutputFormat>,
        #[arg(
            long,
            help = "Include full item content in JSON output (requires --output json, not allowed with agent sessions)"
        )]
        show_secrets: bool,
    },
    #[command(about = "Create a new item")]
    Create {
        #[command(subcommand)]
        create_command: create::CreateCommands,
    },
    #[command(about = "Delete an item")]
    Delete {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: String,
        #[arg(long, help = "ID of the item to delete")]
        item_id: String,
    },
    #[command(about = "Share an item")]
    Share {
        #[arg(long, help = "Share ID that contains the item")]
        share_id: String,
        #[arg(long, help = "ID of the item to share")]
        item_id: String,
        #[arg(help = "Email address to share with")]
        email: Option<String>,
        #[arg(long, help = "ID of the group to share with")]
        group_id: Option<String>,
        #[arg(long, help = "Name of the group to share with")]
        group_name: Option<String>,
        #[arg(long, default_value = "viewer")]
        role: Role,
    },
    #[command(about = "View an item", alias = "get", alias = "show")]
    View {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: Option<String>,
        #[arg(long, help = "Name of the vault containing the item")]
        vault_name: Option<String>,
        #[arg(long, help = "ID of the item to view")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item to view")]
        item_title: Option<String>,
        #[arg(help = "Pass URI in format pass://SHARE_ID/ITEM_ID[/FIELD]")]
        uri: Option<String>,
        #[arg(long, help = "Specific field to view")]
        field: Option<String>,
        #[arg(long)]
        output: Option<OutputFormat>,
    },
    #[command(
        about = "Move an item to a different vault, or to a folder or the root of its current vault",
        long_about = "Move an item to a different vault (--to-share-id or --to-vault-name), to a folder in its current vault (--to-folder-id), or to the root of its current vault (--to-share-root)"
    )]
    Move {
        #[arg(long, help = "Share ID of the source vault")]
        from_share_id: Option<String>,
        #[arg(long, help = "Name of the source vault")]
        from_vault_name: Option<String>,
        #[arg(long, help = "ID of the item to move")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item to move")]
        item_title: Option<String>,
        #[arg(long, help = "Share ID of the destination vault")]
        to_share_id: Option<String>,
        #[arg(long, help = "Name of the destination vault")]
        to_vault_name: Option<String>,
        #[arg(
            long,
            help = "ID of the destination folder (must be in the item's current vault)"
        )]
        to_folder_id: Option<String>,
        #[arg(
            long,
            help = "Move the item to the root of its current vault, outside any folder"
        )]
        to_share_root: bool,
    },
    #[command(about = "Attachment operations")]
    Attachment {
        #[command(subcommand)]
        attachment_command: attachment::AttachmentCommands,
    },
    #[command(about = "Alias operations")]
    Alias {
        #[command(subcommand)]
        alias_command: alias::AliasCommands,
    },
    #[command(about = "Manage item members", subcommand)]
    Member(member::MemberCommands),
    #[command(about = "Generate TOTP code(s) for an item")]
    Totp {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: Option<String>,
        #[arg(long, help = "Name of the vault containing the item")]
        vault_name: Option<String>,
        #[arg(long, help = "ID of the item")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item")]
        item_title: Option<String>,
        #[arg(help = "Pass URI in format pass://SHARE_ID/ITEM_ID[/FIELD]")]
        uri: Option<String>,
        #[arg(long, help = "Specific TOTP field to generate code for")]
        field: Option<String>,
        #[arg(long)]
        output: Option<OutputFormat>,
    },
    #[command(about = "Move an item to trash")]
    Trash {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: Option<String>,
        #[arg(long, help = "Name of the vault containing the item")]
        vault_name: Option<String>,
        #[arg(long, help = "ID of the item to trash")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item to trash")]
        item_title: Option<String>,
    },
    #[command(about = "Restore an item from trash")]
    Untrash {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: Option<String>,
        #[arg(long, help = "Name of the vault containing the item")]
        vault_name: Option<String>,
        #[arg(long, help = "ID of the item to restore")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item to restore")]
        item_title: Option<String>,
    },
    #[command(about = "Update an item's fields")]
    Update {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: Option<String>,
        #[arg(long, help = "Name of the vault containing the item")]
        vault_name: Option<String>,
        #[arg(long, help = "ID of the item to update")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item to update")]
        item_title: Option<String>,
        #[arg(
            long = "field",
            help = "Field to update in format field_name=field_value (can be specified multiple times)"
        )]
        fields: Vec<String>,
        #[arg(
            long,
            value_parser = ["text", "hidden", "totp"],
            help = "Type of the custom fields created by --field when no field with that name exists (default: text). Existing fields keep their type"
        )]
        field_type: Option<String>,
    },
}

pub async fn run(subcommand: ItemCommands, client: PassClient) -> Result<()> {
    match subcommand {
        ItemCommands::List {
            share_id,
            vault_name_long,
            vault_name_pos,
            filter_type,
            filter_state,
            sort_by,
            output,
            show_secrets,
        } => {
            // Error if both --vault-name and positional VAULT_NAME are provided
            if vault_name_long.is_some() && vault_name_pos.is_some() {
                return Err(anyhow!(
                    "Cannot specify both --vault-name and positional VAULT_NAME. \
                     Please use either '--vault-name VAULT_NAME' or just 'VAULT_NAME' as a positional argument, not both."
                ));
            }
            // Combine positional and long vault_name arguments
            let vault_name = vault_name_long.or(vault_name_pos);
            let query = match (&share_id, &vault_name) {
                (None, None) => {
                    if let Some(default_share_id) =
                        settings_helper::get_default_share_id(&client).await?
                    {
                        ListItemsQuery::ShareId(default_share_id)
                    } else {
                        return Err(anyhow!(
                            "Please provide either --share-id, --vault-name, or set a default vault with 'pass-cli settings set default-vault'"
                        ));
                    }
                }
                _ => ListItemsQuery::new(share_id, vault_name)?,
            };
            list::run(
                client,
                query,
                filter_type,
                filter_state,
                sort_by,
                output,
                show_secrets,
            )
            .await
        }
        ItemCommands::Create { create_command } => create::run(create_command, client).await,
        ItemCommands::Delete { share_id, item_id } => {
            delete::run(client, ShareId::new(share_id), ItemId::new(item_id)).await
        }
        ItemCommands::Share {
            share_id,
            item_id,
            email,
            group_id,
            group_name,
            role,
        } => {
            let target = ShareTarget::new(email, group_id, group_name)?;
            share::run(
                client,
                ShareId::new(share_id),
                ItemId::new(item_id),
                target,
                role,
            )
            .await
        }
        ItemCommands::View {
            share_id,
            vault_name,
            item_id,
            item_title,
            uri,
            field,
            output,
        } => {
            // Apply default vault if both are None and URI is not provided
            let (share_id, vault_name) =
                if share_id.is_none() && vault_name.is_none() && uri.is_none() {
                    if let Some(default_share_id) =
                        settings_helper::get_default_share_id(&client).await?
                    {
                        (Some(default_share_id.to_string()), None)
                    } else {
                        (None, None)
                    }
                } else {
                    (share_id, vault_name)
                };

            let query =
                view::ViewItemQuery::new(share_id, vault_name, item_id, item_title, field, uri)?;
            view::run(client, query, output).await
        }
        ItemCommands::Move {
            from_share_id,
            from_vault_name,
            item_id,
            item_title,
            to_share_id,
            to_vault_name,
            to_folder_id,
            to_share_root,
        } => {
            // Apply default vault to "from" vault if both are None
            let (from_share_id, from_vault_name) = if from_share_id.is_none()
                && from_vault_name.is_none()
            {
                if let Some(default_share_id) =
                    settings_helper::get_default_share_id(&client).await?
                {
                    (Some(default_share_id.to_string()), None)
                } else {
                    return Err(anyhow!(
                        "Please provide either --from-share-id, --from-vault-name, or set a default vault with 'pass-cli settings set default-vault'"
                    ));
                }
            } else {
                (from_share_id, from_vault_name)
            };

            let query = r#move::MoveItemQuery::new(
                from_share_id,
                from_vault_name,
                item_id,
                item_title,
                to_share_id,
                to_vault_name,
                to_folder_id,
                to_share_root,
            )?;
            r#move::run(client, query).await
        }
        ItemCommands::Attachment { attachment_command } => {
            attachment::run(attachment_command, client).await
        }
        ItemCommands::Alias { alias_command } => alias::run(alias_command, client).await,
        ItemCommands::Member(member_cmd) => member::run(client, member_cmd).await,
        ItemCommands::Totp {
            share_id,
            vault_name,
            item_id,
            item_title,
            uri,
            field,
            output,
        } => {
            // Apply default vault if both are None and URI is not provided
            let (share_id, vault_name) =
                if share_id.is_none() && vault_name.is_none() && uri.is_none() {
                    if let Some(default_share_id) =
                        settings_helper::get_default_share_id(&client).await?
                    {
                        (Some(default_share_id.to_string()), None)
                    } else {
                        (None, None)
                    }
                } else {
                    (share_id, vault_name)
                };

            let query =
                totp::ViewTotpQuery::new(share_id, vault_name, item_id, item_title, field, uri)?;
            totp::run(client, query, output).await
        }
        ItemCommands::Trash {
            share_id,
            vault_name,
            item_id,
            item_title,
        } => {
            // Apply default vault if both are None
            let (share_id, vault_name) = if share_id.is_none() && vault_name.is_none() {
                if let Some(default_share_id) =
                    settings_helper::get_default_share_id(&client).await?
                {
                    (Some(default_share_id.to_string()), None)
                } else {
                    return Err(anyhow!(
                        "Please provide either --share-id, --vault-name, or set a default vault with 'pass-cli settings set default-vault'"
                    ));
                }
            } else {
                (share_id, vault_name)
            };

            let query = trash::TrashItemQuery::new(share_id, vault_name, item_id, item_title)?;
            trash::run(client, query).await
        }
        ItemCommands::Untrash {
            share_id,
            vault_name,
            item_id,
            item_title,
        } => {
            // Apply default vault if both are None
            let (share_id, vault_name) = if share_id.is_none() && vault_name.is_none() {
                if let Some(default_share_id) =
                    settings_helper::get_default_share_id(&client).await?
                {
                    (Some(default_share_id.to_string()), None)
                } else {
                    return Err(anyhow!(
                        "Please provide either --share-id, --vault-name, or set a default vault with 'pass-cli settings set default-vault'"
                    ));
                }
            } else {
                (share_id, vault_name)
            };

            let query = untrash::UntrashItemQuery::new(share_id, vault_name, item_id, item_title)?;
            untrash::run(client, query).await
        }
        ItemCommands::Update {
            share_id,
            vault_name,
            item_id,
            item_title,
            fields,
            field_type,
        } => {
            // Apply default vault if both are None
            let share_query = match (&share_id, &vault_name) {
                (None, None) => {
                    if let Some(default_share_id) =
                        settings_helper::get_default_share_id(&client).await?
                    {
                        common::ShareQuery::ShareId(default_share_id)
                    } else {
                        return Err(anyhow!(
                            "Please provide either --share-id, --vault-name, or set a default vault with 'pass-cli settings set default-vault'"
                        ));
                    }
                }
                _ => common::ShareQuery::new(share_id, vault_name)?,
            };
            let item_query = common::ItemQuery::new(item_id, item_title)?;
            let field_type = field_type
                .map(|t| t.parse::<pass::domain::ExtraFieldKind>())
                .transpose()?
                .unwrap_or_default();
            update::run(client, share_query, item_query, fields, field_type).await
        }
    }
}
