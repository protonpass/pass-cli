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

use crate::commands::item::agent_monitor::{ensure_reason_if_agent, send_reason_if_agent};
use crate::commands::item::common::{ItemQuery, ShareQuery};
use crate::commands::item::view::human_readable_size;
use crate::commands::{OutputFormat, settings_helper};
use crate::helpers::CliPassClient as PassClient;
use anyhow::{Context, Result};
use pass::domain::{EventAction, ItemAttachment};

#[derive(Debug, serde::Serialize)]
struct AttachmentEntry {
    id: String,
    name: String,
    size: u64,
}

#[derive(Debug, serde::Serialize)]
struct AttachmentList {
    attachments: Vec<AttachmentEntry>,
}

impl From<&ItemAttachment> for AttachmentEntry {
    fn from(attachment: &ItemAttachment) -> Self {
        Self {
            id: attachment.id.value().to_string(),
            name: attachment.content.name.clone(),
            size: attachment.size,
        }
    }
}

fn format_human(entry: &AttachmentEntry) -> String {
    format!(
        "- [{}] {} ({})",
        entry.id,
        entry.name,
        human_readable_size(entry.size)
    )
}

fn render(attachments: &[ItemAttachment], output: OutputFormat) -> Result<String> {
    let entries: Vec<AttachmentEntry> = attachments.iter().map(AttachmentEntry::from).collect();
    match output {
        OutputFormat::Human => {
            if entries.is_empty() {
                return Ok("No attachments".to_string());
            }
            Ok(entries
                .iter()
                .map(format_human)
                .collect::<Vec<_>>()
                .join("\n"))
        }
        OutputFormat::Json => serde_json::to_string_pretty(&AttachmentList {
            attachments: entries,
        })
        .context("Error serializing attachment list"),
    }
}

pub async fn run(
    client: PassClient,
    share_query: ShareQuery,
    item_query: ItemQuery,
    output: Option<OutputFormat>,
) -> Result<()> {
    ensure_reason_if_agent(&client)?;
    let output = settings_helper::get_format(output, &client).await?;
    let share_id = share_query.share_id(&client).await?;
    let item_id = item_query.item_id(&share_id, &client).await?;

    let attachments = client
        .list_attachments(&share_id, &item_id)
        .await
        .context("Error listing attachments")?;
    send_reason_if_agent(&client, EventAction::ItemRead, &share_id, Some(&item_id)).await?;

    println!("{}", render(&attachments, output)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pass::domain::{AttachmentId, ItemAttachmentContent};

    fn attachment(id: &str, name: &str, size: u64) -> ItemAttachment {
        ItemAttachment {
            id: AttachmentId::new(id.to_string()),
            size,
            encryption_version: 2,
            content: ItemAttachmentContent {
                name: name.to_string(),
                mime_type: "text/plain".to_string(),
            },
            chunks: vec![],
            encrypted_file_key: vec![1, 2, 3],
        }
    }

    #[test]
    fn human_lists_id_name_and_size() {
        let attachments = vec![
            attachment("a1", "notes.txt", 512),
            attachment("a2", "report.pdf", 2048),
        ];
        assert_eq!(
            "- [a1] notes.txt (512 B)\n- [a2] report.pdf (2.00 KB)",
            render(&attachments, OutputFormat::Human).unwrap()
        );
    }

    #[test]
    fn human_without_attachments() {
        assert_eq!("No attachments", render(&[], OutputFormat::Human).unwrap());
    }

    #[test]
    fn json_shape() {
        let json: serde_json::Value = serde_json::from_str(
            &render(&[attachment("a1", "notes.txt", 512)], OutputFormat::Json).unwrap(),
        )
        .unwrap();
        assert_eq!(
            serde_json::json!({
                "attachments": [{"id": "a1", "name": "notes.txt", "size": 512}]
            }),
            json
        );
    }

    #[test]
    fn json_without_attachments() {
        let json: serde_json::Value =
            serde_json::from_str(&render(&[], OutputFormat::Json).unwrap()).unwrap();
        assert_eq!(serde_json::json!({"attachments": []}), json);
    }
}
