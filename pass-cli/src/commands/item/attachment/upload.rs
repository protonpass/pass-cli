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
use crate::helpers::CliPassClient as PassClient;
use anyhow::{Context, Result, anyhow};
use pass::domain::EventAction;
use pass::{AttachmentReadError, AttachmentReader};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct UploadOptions {
    pub file: PathBuf,
    pub name: Option<String>,
    pub concurrency: Option<u32>,
}

struct FileReader(Mutex<std::fs::File>);

impl AttachmentReader for FileReader {
    fn read(&self, max_len: u32) -> Result<Vec<u8>, AttachmentReadError> {
        let mut file = self.0.lock().map_err(|_| AttachmentReadError::Generic {
            reason: "File reader lock poisoned".to_string(),
        })?;
        let mut buffer = Vec::new();
        (&mut *file)
            .take(u64::from(max_len))
            .read_to_end(&mut buffer)
            .map_err(|e| AttachmentReadError::Generic {
                reason: e.to_string(),
            })?;
        Ok(buffer)
    }
}

fn resolve_name(file: &Path, name: Option<String>) -> Result<String> {
    match name {
        Some(name) => Ok(name),
        None => file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| anyhow!("Could not determine a file name, use --name")),
    }
}

pub async fn run(
    client: PassClient,
    share_query: ShareQuery,
    item_query: ItemQuery,
    options: UploadOptions,
) -> Result<()> {
    ensure_reason_if_agent(&client)?;

    let metadata = tokio::fs::metadata(&options.file)
        .await
        .with_context(|| format!("Cannot read file {}", options.file.display()))?;
    if metadata.is_dir() {
        return Err(anyhow!("{} is a directory", options.file.display()));
    }
    let size = metadata.len();

    let name = resolve_name(&options.file, options.name)?;
    let share_id = share_query.share_id(&client).await?;
    let item_id = item_query.item_id(&share_id, &client).await?;

    let file = std::fs::File::open(&options.file)
        .with_context(|| format!("Cannot open file {}", options.file.display()))?;

    let attachment_id = client
        .upload_attachment(
            &share_id,
            &item_id,
            &name,
            size,
            Arc::new(FileReader(Mutex::new(file))),
            options.concurrency,
        )
        .await
        .context("Error uploading attachment")?;
    send_reason_if_agent(&client, EventAction::ItemUpdate, &share_id, Some(&item_id)).await?;

    println!("Attachment uploaded: {}", attachment_id.value());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_defaults_to_file_name() {
        assert_eq!(resolve_name(Path::new("a/b.txt"), None).unwrap(), "b.txt");
        assert_eq!(
            resolve_name(Path::new("a/b.txt"), Some("c".into())).unwrap(),
            "c"
        );
    }

    #[test]
    fn file_reader_reads_up_to_max_len() {
        let mut path = std::env::temp_dir();
        path.push(format!("pass-cli-upload-{}", std::process::id()));
        std::fs::write(&path, vec![7u8; 25]).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let reader = FileReader(Mutex::new(file));

        assert_eq!(reader.read(10).unwrap(), vec![7u8; 10]);
        assert_eq!(reader.read(10).unwrap(), vec![7u8; 10]);
        assert_eq!(reader.read(10).unwrap(), vec![7u8; 5]);
        assert!(reader.read(10).unwrap().is_empty());
        std::fs::remove_file(&path).unwrap();
    }
}
