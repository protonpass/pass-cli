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

use super::common::{ItemQuery, ShareQuery};
use crate::commands::{OutputFormat, settings_helper};
use crate::helpers::CliPassClient as PassClient;
use anyhow::{Result, anyhow};
use clap::Subcommand;
use std::path::PathBuf;

pub mod download;
pub mod list;
pub mod upload;

#[derive(Subcommand)]
pub enum AttachmentCommands {
    #[command(about = "Download an attachment")]
    Download {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: String,
        #[arg(long, help = "ID of the item containing the attachment")]
        item_id: String,
        #[arg(long, help = "ID of the attachment to download")]
        attachment_id: String,
        #[arg(long, help = "Output path for the downloaded attachment")]
        output: PathBuf,
    },
    #[command(about = "Upload a file as an attachment to an existing item")]
    Upload {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: Option<String>,
        #[arg(long, help = "Name of the vault containing the item")]
        vault_name: Option<String>,
        #[arg(long, help = "ID of the item to attach the file to")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item to attach the file to")]
        item_title: Option<String>,
        #[arg(long, help = "Path of the file to upload")]
        file: PathBuf,
        #[arg(long, help = "Attachment name (default: the file name)")]
        name: Option<String>,
        #[arg(
            long,
            value_parser = clap::value_parser!(u32).range(1..),
            help = "Maximum number of chunks uploaded in parallel (default: 4)"
        )]
        concurrency: Option<u32>,
    },
    #[command(about = "List the attachments of an item")]
    List {
        #[arg(long, help = "Share ID of the vault containing the item")]
        share_id: Option<String>,
        #[arg(long, help = "Name of the vault containing the item")]
        vault_name: Option<String>,
        #[arg(long, help = "ID of the item whose attachments to list")]
        item_id: Option<String>,
        #[arg(long, help = "Title of the item whose attachments to list")]
        item_title: Option<String>,
        #[arg(long)]
        output: Option<OutputFormat>,
    },
}

async fn resolve_share_query(
    client: &PassClient,
    share_id: Option<String>,
    vault_name: Option<String>,
) -> Result<ShareQuery> {
    match (&share_id, &vault_name) {
        (None, None) => match settings_helper::get_default_share_id(client).await? {
            Some(default_share_id) => Ok(ShareQuery::ShareId(default_share_id)),
            None => Err(anyhow!(
                "Please provide either --share-id, --vault-name, or set a default vault with 'pass-cli settings set default-vault'"
            )),
        },
        _ => ShareQuery::new(share_id, vault_name),
    }
}

pub async fn run(subcommand: AttachmentCommands, client: PassClient) -> Result<()> {
    match subcommand {
        AttachmentCommands::Download {
            share_id,
            item_id,
            attachment_id,
            output,
        } => download::run(client, share_id, item_id, attachment_id, output).await,
        AttachmentCommands::Upload {
            share_id,
            vault_name,
            item_id,
            item_title,
            file,
            name,
            concurrency,
        } => {
            let share_query = resolve_share_query(&client, share_id, vault_name).await?;
            let item_query = ItemQuery::new(item_id, item_title)?;
            upload::run(
                client,
                share_query,
                item_query,
                upload::UploadOptions {
                    file,
                    name,
                    concurrency,
                },
            )
            .await
        }
        AttachmentCommands::List {
            share_id,
            vault_name,
            item_id,
            item_title,
            output,
        } => {
            let share_query = resolve_share_query(&client, share_id, vault_name).await?;
            let item_query = ItemQuery::new(item_id, item_title)?;
            list::run(client, share_query, item_query, output).await
        }
    }
}
