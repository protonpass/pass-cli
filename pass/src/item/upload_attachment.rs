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
use crate::domain::{AttachmentId, ItemAttachmentContent, ItemId, ShareId, TelemetryEvent, crypto};
use crate::item::list::ItemRevision;
use crate::permission::PermissionAction;
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result, anyhow};
use futures::stream::{self, TryStreamExt};
use muon::POST;
use pass_derive::sdk_export;
use std::collections::HashMap;
use std::sync::Arc;
use zeroize::Zeroizing;

pub const ATTACHMENT_CHUNK_SIZE: usize = 10 * 1024 * 1024;
pub const ATTACHMENT_ENCRYPTION_VERSION: u8 = 2;
pub const LINK_FILES_ADD_BATCH: usize = 10;
pub const LINK_FILES_REMOVE_BATCH: usize = 100;
pub const DEFAULT_UPLOAD_CONCURRENCY: u32 = 4;

const CHUNK_UPLOAD_FILENAME: &str = "no-op";

/// The error an [`AttachmentReader`] returns when the data can't be read.
#[derive(Debug)]
#[cfg_attr(uniffi_runtime, derive(::uniffi::Error))]
pub enum AttachmentReadError {
    Generic { reason: String },
}

impl std::fmt::Display for AttachmentReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Generic { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for AttachmentReadError {}

#[cfg(uniffi_runtime)]
impl From<::uniffi::UnexpectedUniFFICallbackError> for AttachmentReadError {
    fn from(e: ::uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Generic { reason: e.reason }
    }
}

/// The contents of an attachment being uploaded, provided by the caller.
///
/// The SDK calls [`read`](AttachmentReader::read) sequentially, never concurrently, until it
/// returns an empty buffer or the declared size has been read.
#[cfg_attr(uniffi_runtime, ::uniffi::export(with_foreign))]
pub trait AttachmentReader: Send + Sync {
    /// Returns the next bytes of the attachment, at most `max_len` of them.
    /// An empty buffer means the end of the data.
    fn read(&self, max_len: u32) -> Result<Vec<u8>, AttachmentReadError>;
}

#[derive(Clone, Debug)]
pub(crate) struct AttachmentUploadedEvent {
    pub mime_type: String,
}

impl TelemetryEvent for AttachmentUploadedEvent {
    fn event_type(&self) -> String {
        "pass_file_attachment.file_uploaded".to_string()
    }

    fn dimensions(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        map.insert("mimeType".to_string(), self.mime_type.clone());
        map
    }
}

pub(crate) struct PendingAttachment {
    pub file_id: AttachmentId,
    pub file_key: Zeroizing<Vec<u8>>,
    pub chunk_count: usize,
    pub size: u64,
}

#[derive(serde::Serialize)]
struct CreatePendingFileRequest {
    #[serde(rename = "Metadata")]
    metadata: String,
    #[serde(rename = "ChunkCount")]
    chunk_count: usize,
    #[serde(rename = "EncryptionVersion")]
    encryption_version: u8,
}

#[derive(serde::Deserialize)]
struct PendingFile {
    #[serde(rename = "FileID")]
    file_id: String,
}

#[derive(serde::Deserialize)]
struct CreatePendingFileResponse {
    #[serde(rename = "File")]
    file: PendingFile,
}

#[derive(Clone, serde::Serialize)]
struct FileToAdd {
    #[serde(rename = "FileID")]
    file_id: String,
    #[serde(rename = "FileKey")]
    file_key: String,
}

#[derive(serde::Serialize)]
struct LinkFilesRequest {
    #[serde(rename = "ItemRevision")]
    item_revision: u64,
    #[serde(rename = "FilesToAdd")]
    files_to_add: Vec<FileToAdd>,
    #[serde(rename = "FilesToRemove")]
    files_to_remove: Vec<String>,
}

pub(crate) fn detect_mime_type(content: &[u8]) -> String {
    proton_pass_common::file::get_mime_type_from_content(content)
}

pub(crate) fn chunk_count_for_size(size: u64) -> usize {
    size.div_ceil(ATTACHMENT_CHUNK_SIZE as u64) as usize
}

pub(crate) fn build_chunk_multipart(boundary: &str, index: usize, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(data.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"ChunkIndex\"\r\nContent-Type: text/plain\r\n\r\n{index}\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"ChunkData\"; filename=\"{CHUNK_UPLOAD_FILENAME}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

pub(crate) fn link_batches<'a, A, R>(add: &'a [A], remove: &'a [R]) -> Vec<(&'a [A], &'a [R])> {
    let add_batches: Vec<&[A]> = add.chunks(LINK_FILES_ADD_BATCH).collect();
    let remove_batches: Vec<&[R]> = remove.chunks(LINK_FILES_REMOVE_BATCH).collect();
    let total = add_batches.len().max(remove_batches.len());
    (0..total)
        .map(|i| {
            (
                add_batches.get(i).copied().unwrap_or(&[]),
                remove_batches.get(i).copied().unwrap_or(&[]),
            )
        })
        .collect()
}

fn generate_boundary() -> String {
    let hex: String = crypto::random_bytes(16)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("PassBoundary{hex}")
}

fn read_chunk(reader: &dyn AttachmentReader) -> Result<Vec<u8>> {
    let mut buffer = Vec::with_capacity(ATTACHMENT_CHUNK_SIZE);
    while buffer.len() < ATTACHMENT_CHUNK_SIZE {
        let max_len = (ATTACHMENT_CHUNK_SIZE - buffer.len()) as u32;
        let data = reader
            .read(max_len)
            .context("Error reading attachment data")?;
        if data.is_empty() {
            break;
        }
        if data.len() > max_len as usize {
            return Err(anyhow!(
                "Attachment reader returned {} bytes, more than the {max_len} requested",
                data.len()
            ));
        }
        buffer.extend_from_slice(&data);
    }
    Ok(buffer)
}

fn chunk_stream(
    first_chunk: Option<Vec<u8>>,
    reader: Arc<dyn AttachmentReader>,
    size: u64,
    chunk_count: usize,
) -> impl futures::Stream<Item = Result<(usize, Vec<u8>)>> {
    stream::try_unfold(
        (reader, 0usize, 0u64, first_chunk),
        move |(reader, index, total, mut first_chunk)| async move {
            let data = match first_chunk.take() {
                Some(data) => data,
                None => read_chunk(reader.as_ref())?,
            };
            let total = total + data.len() as u64;
            if total > size {
                return Err(anyhow!("Attachment data is larger than the declared size"));
            }
            if data.is_empty() {
                if total != size {
                    return Err(anyhow!(
                        "Attachment data is smaller than the declared size: expected {size} bytes, read {total}"
                    ));
                }
                return Ok(None);
            }
            if index >= chunk_count {
                return Err(anyhow!("Attachment data is larger than the declared size"));
            }
            Ok(Some(((index, data), (reader, index + 1, total, None))))
        },
    )
}

impl<C: PassClientContext> PassClient<C> {
    async fn ensure_attachment_allowed(&self, size: u64) -> Result<()> {
        let user_access = self
            .get_user_access()
            .await
            .context("Error getting user access data")?;
        if !user_access.plan.storage_allowed {
            return Err(anyhow!("File attachments are not allowed for this account"));
        }
        if size > user_access.plan.storage_max_file_size {
            return Err(anyhow!(
                "File size exceeds the maximum allowed size of {} bytes",
                user_access.plan.storage_max_file_size
            ));
        }
        Ok(())
    }

    async fn create_pending_file(
        &self,
        name: &str,
        mime_type: &str,
        size: u64,
    ) -> Result<PendingAttachment> {
        let file_key = Zeroizing::new(crypto::generate_encryption_key());
        let metadata = ItemAttachmentContent {
            name: name.to_string(),
            mime_type: mime_type.to_string(),
        }
        .serialize()
        .context("Error serializing attachment metadata")?;
        let encrypted_metadata =
            crypto::encrypt(&metadata, &file_key, crypto::EncryptionTag::FileMetadata).map_err(
                |e| {
                    error!("Error encrypting attachment metadata: {e:#}");
                    anyhow!("Error encrypting attachment metadata")
                },
            )?;

        let chunk_count = chunk_count_for_size(size);
        let req = POST!("/pass/v1/file")
            .body_json(CreatePendingFileRequest {
                metadata: crate::utils::b64_encode(&encrypted_metadata),
                chunk_count,
                encryption_version: ATTACHMENT_ENCRYPTION_VERSION,
            })
            .context("Error creating pending file request")?;
        let res = self
            .send(req)
            .await
            .context("Failed to send create pending file request")?;
        let response: CreatePendingFileResponse = assert_response!(res);

        Ok(PendingAttachment {
            file_id: AttachmentId::new(response.file.file_id),
            file_key,
            chunk_count,
            size,
        })
    }

    async fn upload_chunks(
        &self,
        pending: &PendingAttachment,
        first_chunk: Vec<u8>,
        reader: Arc<dyn AttachmentReader>,
        concurrency: usize,
    ) -> Result<()> {
        if concurrency == 0 {
            return Err(anyhow!("Upload concurrency must be at least 1"));
        }
        let chunk_count = pending.chunk_count;

        let chunks = chunk_stream(Some(first_chunk), reader, pending.size, chunk_count);

        let uploaded = chunks
            .map_ok(|(index, data)| self.upload_chunk(pending, index, data))
            .try_buffer_unordered(concurrency)
            .try_fold(0usize, |count, _| async move { Ok(count + 1) })
            .await?;

        if uploaded != chunk_count {
            return Err(anyhow!(
                "Attachment data is smaller than the declared size: expected {chunk_count} chunks, uploaded {uploaded}"
            ));
        }
        Ok(())
    }

    async fn upload_chunk(
        &self,
        pending: &PendingAttachment,
        index: usize,
        data: Vec<u8>,
    ) -> Result<()> {
        let encrypted = crypto::encrypt(
            &data,
            &pending.file_key,
            crypto::EncryptionTag::FileDataV2 {
                chunk_index: index,
                num_chunks: pending.chunk_count,
            },
        )
        .map_err(|e| {
            error!("Error encrypting attachment chunk: {e:#}");
            anyhow!("Error encrypting attachment chunk")
        })?;
        drop(data);

        let boundary = generate_boundary();
        let body = build_chunk_multipart(&boundary, index, &encrypted);
        let req = POST!("/pass/v1/file/{}/chunk", pending.file_id.value())
            .header((
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .body(body);
        let res = self
            .send(req)
            .await
            .with_context(|| format!("Failed to upload attachment chunk {index}"))?;
        let response: CodeResponse = assert_response!(res);
        response.success_guard()
    }

    pub(crate) async fn link_attachments(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
        item: &ItemRevision,
        to_add: &[PendingAttachment],
        to_remove: &[AttachmentId],
    ) -> Result<()> {
        let mut entries = Vec::with_capacity(to_add.len());
        if !to_add.is_empty() {
            let item_key = self
                .get_item_key(share_id, item)
                .await
                .context("Error getting item key")?;
            for pending in to_add {
                let encrypted = crypto::encrypt(
                    &pending.file_key,
                    item_key.key.as_ref(),
                    crypto::EncryptionTag::FileKey,
                )
                .map_err(|e| {
                    error!("Error encrypting file key: {e:#}");
                    anyhow!("Error encrypting file key")
                })?;
                entries.push(FileToAdd {
                    file_id: pending.file_id.value().to_string(),
                    file_key: crate::utils::b64_encode(&encrypted),
                });
            }
        }

        let batches = link_batches(&entries, to_remove);
        let total = batches.len();
        for (index, (add_batch, remove_batch)) in batches.into_iter().enumerate() {
            let request = LinkFilesRequest {
                item_revision: item.revision,
                files_to_add: add_batch.to_vec(),
                files_to_remove: remove_batch
                    .iter()
                    .map(|id| id.value().to_string())
                    .collect(),
            };
            let req = POST!("/pass/v1/share/{share_id}/item/{item_id}/link_files")
                .body_json(request)
                .context("Error creating link files request")?;
            let result = async {
                let res = self
                    .send(req)
                    .await
                    .context("Failed to send link files request")?;
                let response: CodeResponse = assert_response!(res);
                response.success_guard()
            }
            .await;
            if let Err(e) = result {
                if index == 0 {
                    return Err(e);
                }
                self.clear_items_cache(share_id).await;
                return Err(e.context(format!(
                    "Link files batch {} of {total} failed; earlier batches were applied",
                    index + 1
                )));
            }
        }

        self.clear_items_cache(share_id).await;
        Ok(())
    }
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    /// Uploads a file and attaches it to an item, returning the new attachment's ID.
    ///
    /// `size` is the exact size of the file in bytes, and `reader` provides its contents.
    /// The upload is rejected before reading anything if the plan doesn't allow attachments
    /// or `size` is over the plan's limit, and fails if `reader` provides a different number
    /// of bytes. The MIME type is detected from the contents. Up to `concurrency` chunks
    /// (default [`DEFAULT_UPLOAD_CONCURRENCY`]) of [`ATTACHMENT_CHUNK_SIZE`] bytes are held
    /// in memory and uploaded in parallel.
    #[sdk_export]
    pub async fn upload_attachment(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
        name: &str,
        size: u64,
        reader: Arc<dyn AttachmentReader>,
        concurrency: Option<u32>,
    ) -> Result<AttachmentId> {
        self.action_guard(PermissionAction::UpdateItem {
            share_id: share_id.clone(),
            item_id: item_id.clone(),
        })
        .await?;
        self.ensure_attachment_allowed(size).await?;

        let first_chunk = read_chunk(reader.as_ref())?;
        let mime_type = detect_mime_type(&first_chunk);

        let pending = self
            .create_pending_file(name, &mime_type, size)
            .await
            .context("Error creating pending attachment")?;
        let concurrency = concurrency.unwrap_or(DEFAULT_UPLOAD_CONCURRENCY) as usize;
        self.upload_chunks(&pending, first_chunk, reader, concurrency)
            .await
            .context("Error uploading attachment chunks")?;

        let item = self
            .fetch_item_revision(share_id, item_id)
            .await
            .context("Error fetching item revision")?;
        self.link_attachments(
            share_id,
            item_id,
            &item,
            std::slice::from_ref(&pending),
            &[],
        )
        .await
        .context("Error linking attachment to item")?;

        self.emit_telemetry(&AttachmentUploadedEvent { mime_type })
            .await;

        Ok(pending.file_id)
    }
}

#[cfg(wasm_runtime)]
mod wasm {
    use super::{AttachmentReadError, AttachmentReader};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(typescript_custom_section)]
    const TS_ATTACHMENT_READER: &str = r#"
/**
 * The contents of an attachment being uploaded. `read` is called sequentially and
 * returns the next bytes, at most `maxLen` of them; an empty array means the end of the data.
 */
export interface AttachmentReader {
  read(maxLen: number): Uint8Array;
}
"#;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(typescript_type = "AttachmentReader")]
        pub type JsAttachmentReader;

        #[wasm_bindgen(method, catch, js_name = read)]
        fn read_js(this: &JsAttachmentReader, max_len: u32) -> Result<JsValue, JsValue>;
    }

    // SAFETY: wasm32 has no real threads; the JS object is only used on the
    // event loop thread it was created on.
    unsafe impl Send for JsAttachmentReader {}
    unsafe impl Sync for JsAttachmentReader {}

    fn read_error(e: JsValue) -> AttachmentReadError {
        let reason = e
            .as_string()
            .or_else(|| {
                e.dyn_ref::<js_sys::Error>()
                    .map(|e| String::from(e.message()))
            })
            .unwrap_or_else(|| "unknown JavaScript error".to_string());
        AttachmentReadError::Generic { reason }
    }

    impl AttachmentReader for JsAttachmentReader {
        fn read(&self, max_len: u32) -> Result<Vec<u8>, AttachmentReadError> {
            let value = self.read_js(max_len).map_err(read_error)?;
            let array = value.dyn_into::<js_sys::Uint8Array>().map_err(|_| {
                AttachmentReadError::Generic {
                    reason: "AttachmentReader.read must return a Uint8Array".to_string(),
                }
            })?;
            Ok(array.to_vec())
        }
    }
}

#[cfg(wasm_runtime)]
pub use wasm::JsAttachmentReader;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_count_rounds_up() {
        let chunk = ATTACHMENT_CHUNK_SIZE as u64;
        assert_eq!(chunk_count_for_size(0), 0);
        assert_eq!(chunk_count_for_size(1), 1);
        assert_eq!(chunk_count_for_size(chunk), 1);
        assert_eq!(chunk_count_for_size(chunk + 1), 2);
        assert_eq!(chunk_count_for_size(chunk * 3), 3);
    }

    #[test]
    fn boundary_is_within_rfc2046_limits() {
        let boundary = generate_boundary();
        assert!(!boundary.is_empty() && boundary.len() <= 70);
        assert!(boundary.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(boundary, generate_boundary());
    }

    #[test]
    fn mime_type_is_detected_from_content() {
        assert_eq!(detect_mime_type(b"%PDF-1.7\n"), "application/pdf");
        assert_eq!(
            detect_mime_type(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
            "image/png"
        );
    }

    #[test]
    fn multipart_body_has_both_parts() {
        let body = build_chunk_multipart("B", 3, &[1, 2, 3]);
        let expected = b"--B\r\nContent-Disposition: form-data; name=\"ChunkIndex\"\r\nContent-Type: text/plain\r\n\r\n3\r\n--B\r\nContent-Disposition: form-data; name=\"ChunkData\"; filename=\"no-op\"\r\nContent-Type: application/octet-stream\r\n\r\n\x01\x02\x03\r\n--B--\r\n";
        assert_eq!(body, expected.to_vec());
    }

    #[test]
    fn link_batches_pairs_add_and_remove() {
        let add: Vec<u32> = (0..25).collect();
        let remove: Vec<u32> = (0..250).collect();
        let batches = link_batches(&add, &remove);
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].0.len(), 10);
        assert_eq!(batches[0].1.len(), 100);
        assert_eq!(batches[2].0.len(), 5);
        assert_eq!(batches[2].1.len(), 50);
    }

    #[test]
    fn link_batches_handles_uneven_lists() {
        let add: Vec<u32> = (0..30).collect();
        let remove: Vec<u32> = vec![];
        let batches = link_batches(&add, &remove);
        assert_eq!(batches.len(), 3);
        assert!(batches.iter().all(|(_, r)| r.is_empty()));

        let add: Vec<u32> = vec![];
        let remove: Vec<u32> = (0..101).collect();
        let batches = link_batches(&add, &remove);
        assert_eq!(batches.len(), 2);
        assert!(batches.iter().all(|(a, _)| a.is_empty()));
        assert!(link_batches::<u32, u32>(&[], &[]).is_empty());
    }

    struct MemoryReader {
        data: std::sync::Mutex<Vec<u8>>,
        step: usize,
        overshoot: bool,
        reads: std::sync::atomic::AtomicUsize,
    }

    impl MemoryReader {
        fn new(data: Vec<u8>) -> Self {
            Self::with_step(data, usize::MAX)
        }

        fn with_step(data: Vec<u8>, step: usize) -> Self {
            Self {
                data: std::sync::Mutex::new(data),
                step,
                overshoot: false,
                reads: std::sync::atomic::AtomicUsize::new(0),
            }
        }

        fn reads(&self) -> usize {
            self.reads.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl AttachmentReader for MemoryReader {
        fn read(&self, max_len: u32) -> Result<Vec<u8>, AttachmentReadError> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut data = self.data.lock().unwrap();
            let limit = if self.overshoot {
                max_len as usize + 1
            } else {
                max_len as usize
            };
            let n = data.len().min(limit).min(self.step);
            Ok(data.drain(..n).collect())
        }
    }

    struct FailingReader;

    impl AttachmentReader for FailingReader {
        fn read(&self, _max_len: u32) -> Result<Vec<u8>, AttachmentReadError> {
            Err(AttachmentReadError::Generic {
                reason: "disk on fire".to_string(),
            })
        }
    }

    #[test]
    fn read_chunk_fills_buffer_across_short_reads() {
        let reader = MemoryReader::with_step(vec![9u8; 100], 7);
        let data = read_chunk(&reader).unwrap();
        assert_eq!(data, vec![9u8; 100]);
        assert_eq!(reader.reads(), 16);
    }

    #[test]
    fn read_chunk_stops_at_chunk_size() {
        let reader = MemoryReader::new(vec![1u8; ATTACHMENT_CHUNK_SIZE + 3]);
        let first = read_chunk(&reader).unwrap();
        assert_eq!(first.len(), ATTACHMENT_CHUNK_SIZE);
        let second = read_chunk(&reader).unwrap();
        assert_eq!(second.len(), 3);
    }

    #[test]
    fn read_chunk_rejects_reads_over_max_len() {
        let mut reader = MemoryReader::new(vec![1u8; ATTACHMENT_CHUNK_SIZE + 3]);
        reader.overshoot = true;
        let err = read_chunk(&reader).unwrap_err();
        assert!(err.to_string().contains("more than"));
    }

    #[test]
    fn read_chunk_propagates_reader_errors() {
        let err = read_chunk(&FailingReader).unwrap_err();
        assert!(format!("{err:#}").contains("disk on fire"));
    }

    fn collect_chunks(
        data: Vec<u8>,
        size: u64,
        chunk_count: usize,
    ) -> Result<Vec<(usize, Vec<u8>)>> {
        let reader = Arc::new(MemoryReader::new(data));
        futures::executor::block_on(chunk_stream(None, reader, size, chunk_count).try_collect())
    }

    #[test]
    fn chunk_stream_accepts_matching_size() {
        let chunks = collect_chunks(vec![1u8; 100], 100, 1).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].1.len(), 100);
        assert!(collect_chunks(vec![], 0, 0).unwrap().is_empty());
    }

    #[test]
    fn chunk_stream_uses_first_chunk_before_reader() {
        let reader = Arc::new(MemoryReader::new(vec![2u8; 50]));
        let chunks: Vec<(usize, Vec<u8>)> = futures::executor::block_on(
            chunk_stream(Some(vec![1u8; 50]), reader, 100, 2).try_collect(),
        )
        .unwrap();
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], (0, vec![1u8; 50]));
        assert_eq!(chunks[1], (1, vec![2u8; 50]));
    }

    #[test]
    fn chunk_stream_rejects_too_many_bytes() {
        let err = collect_chunks(vec![1u8; 101], 100, 1).unwrap_err();
        assert!(err.to_string().contains("larger"));
    }

    #[test]
    fn chunk_stream_rejects_too_few_bytes() {
        let err = collect_chunks(vec![1u8; 99], 100, 1).unwrap_err();
        assert!(err.to_string().contains("smaller"));
        assert!(collect_chunks(vec![], 5, 1).is_err());
    }

    mod network {
        use super::*;
        use crate::PlanType;
        use crate::domain::crypto::{EncryptionTag, decrypt};
        use crate::domain::{CustomItem, ItemContent, ItemData, ItemFlag, ItemState};
        use crate::item::get_one::GetItemResponse;
        use crate::test_tools::*;

        type Req = muon_test::server::Request<Vec<u8>>;

        const SHARE_ID: &str = "TEST_SHARE_ID";
        const ITEM_ID: &str = "TEST_ITEM_ID";
        const FILE_ID: &str = "TEST_FILE_ID";
        const REVISION: u64 = 7;

        #[derive(serde::Deserialize)]
        struct CreateBody {
            #[serde(rename = "Metadata")]
            metadata: String,
            #[serde(rename = "ChunkCount")]
            chunk_count: usize,
            #[serde(rename = "EncryptionVersion")]
            encryption_version: u8,
        }

        #[derive(serde::Deserialize)]
        struct LinkBody {
            #[serde(rename = "ItemRevision")]
            item_revision: u64,
            #[serde(rename = "FilesToAdd")]
            files_to_add: Vec<LinkFile>,
        }

        #[derive(serde::Deserialize)]
        struct LinkFile {
            #[serde(rename = "FileID")]
            file_id: String,
            #[serde(rename = "FileKey")]
            file_key: String,
        }

        #[derive(serde::Serialize)]
        struct CreateResponse {
            #[serde(rename = "Code")]
            code: u32,
            #[serde(rename = "File")]
            file: CreateFile,
        }

        #[derive(serde::Serialize)]
        struct CreateFile {
            #[serde(rename = "FileID")]
            file_id: String,
        }

        fn setup_item(api: &ProtonAPI) -> crate::test_tools::EncryptItemContentsResult {
            let item_data = ItemData::new(
                "Item".to_string(),
                "Note".to_string(),
                random_string(10),
                ItemContent::Custom(CustomItem { sections: vec![] }),
                vec![],
            )
            .unwrap();
            let encrypted = encrypt_item_contents(item_data);
            let revision = ItemRevisionBuilder::new(ITEM_ID.to_string())
                .with_revision(REVISION)
                .with_content(crate::utils::b64_encode(&encrypted.encrypted_contents))
                .with_item_key(Some(crate::utils::b64_encode(
                    &encrypted.encrypted_item_key,
                )))
                .with_state(ItemState::Active as u8)
                .with_flags(ItemFlag::ItemHasFiles as u64)
                .build();
            api.handler_with_method(
                Method::GET,
                format!("/pass/v1/share/{SHARE_ID}/item/{ITEM_ID}"),
                move |_| {
                    success(GetItemResponse {
                        item: revision.clone(),
                    })
                },
            );
            encrypted
        }

        fn setup_file_endpoints(api: &ProtonAPI, chunks: usize, links: usize) {
            api.handler_with_method(Method::POST, "/pass/v1/file".to_string(), |_| {
                success(CreateResponse {
                    code: 1000,
                    file: CreateFile {
                        file_id: FILE_ID.to_string(),
                    },
                })
            });
            for _ in 0..chunks {
                api.handler_with_method(
                    Method::POST,
                    format!("/pass/v1/file/{FILE_ID}/chunk"),
                    |_| success_code(),
                );
            }
            for _ in 0..links {
                api.handler_with_method(
                    Method::POST,
                    format!("/pass/v1/share/{SHARE_ID}/item/{ITEM_ID}/link_files"),
                    |_| success_code(),
                );
            }
        }

        async fn make_storage_client(
            raw_client: muon_test::server::TestClient<()>,
            api: &ProtonAPI,
            storage_allowed: bool,
            storage_max_file_size: u64,
            access_requests: usize,
        ) -> TestPassClient {
            setup(api);
            let client = make_test_pass_client(raw_client, api).await;
            client
                .setup_key_passphrases(TEST_PASSPHRASE)
                .await
                .expect("Error setting up passphrases");
            for _ in 0..access_requests {
                setup_user_access_with_storage(
                    api,
                    None,
                    None,
                    None,
                    PlanType::Free,
                    storage_allowed,
                    storage_max_file_size,
                );
            }
            client
        }

        fn requests_to(requests: impl IntoIterator<Item = Req>, suffix: &str) -> Vec<Req> {
            requests
                .into_iter()
                .filter(|r| r.method().as_str() == "POST" && r.uri().path().ends_with(suffix))
                .collect()
        }

        fn find(haystack: &[u8], needle: &[u8], from: usize) -> usize {
            from + haystack[from..]
                .windows(needle.len())
                .position(|w| w == needle)
                .expect("needle not found")
        }

        fn parse_chunk_request(req: &Req) -> (usize, Vec<u8>) {
            let content_type = req.headers().get("content-type").unwrap().to_str().unwrap();
            let boundary = content_type
                .strip_prefix("multipart/form-data; boundary=")
                .expect("multipart content type");
            let body = req.body();
            let delimiter = format!("--{boundary}");
            let index_header = find(body, b"name=\"ChunkIndex\"", 0);
            let index_start = find(body, b"\r\n\r\n", index_header) + 4;
            let index_end = find(body, format!("\r\n{delimiter}").as_bytes(), index_start);
            let index: usize = std::str::from_utf8(&body[index_start..index_end])
                .unwrap()
                .parse()
                .unwrap();
            let data_header = find(body, b"name=\"ChunkData\"", index_end);
            let data_start = find(body, b"\r\n\r\n", data_header) + 4;
            let data_end = find(body, format!("\r\n{delimiter}--").as_bytes(), data_start);
            (index, body[data_start..data_end].to_vec())
        }

        fn test_data(size: usize) -> Vec<u8> {
            (0..size).map(|i| (i % 251) as u8).collect()
        }

        #[muon_test::test]
        async fn test_upload_attachment_succeeds(server: muon_test::Server) {
            let (raw_client, api) = server.client::<()>();
            let client = make_storage_client(raw_client, &api, true, 100 * 1024 * 1024, 2).await;
            setup_vault_share(&api, SHARE_ID);
            setup_share_keys(&api, SHARE_ID);
            let encrypted = setup_item(&api);
            setup_file_endpoints(&api, 2, 1);
            let recorder = api.new_recorder();

            let size = ATTACHMENT_CHUNK_SIZE + 5;
            let mut data = test_data(size);
            data[..9].copy_from_slice(b"%PDF-1.7\n");
            let reader = Arc::new(MemoryReader::with_step(data.clone(), 1024 * 1024));
            let id = client
                .upload_attachment(
                    &share_id!(SHARE_ID),
                    &item_id!(ITEM_ID),
                    "file.png",
                    size as u64,
                    reader,
                    Some(2),
                )
                .await
                .expect("upload should succeed");
            assert_eq!(id.value(), FILE_ID);

            let creates = requests_to(recorder.read(), "/pass/v1/file");
            assert_eq!(creates.len(), 1);
            let create: CreateBody = serde_json::from_slice(creates[0].body()).unwrap();
            assert_eq!(create.chunk_count, 2);
            assert_eq!(create.encryption_version, 2);
            assert!(!create.metadata.is_empty());

            let chunk_reqs = requests_to(recorder.read(), "/chunk");
            assert_eq!(chunk_reqs.len(), 2);
            let links = requests_to(recorder.read(), "/link_files");
            assert_eq!(links.len(), 1);
            let link: LinkBody = serde_json::from_slice(links[0].body()).unwrap();
            assert_eq!(link.item_revision, REVISION);
            assert_eq!(link.files_to_add.len(), 1);
            assert_eq!(link.files_to_add[0].file_id, FILE_ID);

            let encrypted_file_key = crate::utils::b64_decode(&link.files_to_add[0].file_key)
                .expect("file key should be base64");
            let file_key = decrypt(
                &encrypted_file_key,
                encrypted.item_key.as_ref(),
                EncryptionTag::FileKey,
            )
            .expect("file key should decrypt with the item key");

            let metadata = decrypt(
                &crate::utils::b64_decode(&create.metadata).unwrap(),
                &file_key,
                EncryptionTag::FileMetadata,
            )
            .expect("metadata should decrypt with the file key");
            let metadata = ItemAttachmentContent::deserialize(&metadata).unwrap();
            assert_eq!(metadata.name, "file.png");
            assert_eq!(metadata.mime_type, "application/pdf");

            let mut received = vec![Vec::new(); 2];
            for req in &chunk_reqs {
                let content_type = req.headers().get("content-type").unwrap().to_str().unwrap();
                assert!(content_type.starts_with("multipart/form-data; boundary="));
                let (index, encrypted_chunk) = parse_chunk_request(req);
                received[index] = decrypt(
                    &encrypted_chunk,
                    &file_key,
                    EncryptionTag::FileDataV2 {
                        chunk_index: index,
                        num_chunks: 2,
                    },
                )
                .expect("chunk should decrypt with the file key");
            }
            assert_eq!(received.concat(), data);
        }

        async fn upload_rejected(
            server: muon_test::Server,
            storage_allowed: bool,
            size: u64,
        ) -> anyhow::Error {
            let (raw_client, api) = server.client::<()>();
            let client = make_storage_client(raw_client, &api, storage_allowed, 1000, 2).await;
            setup_vault_share(&api, SHARE_ID);
            setup_item(&api);
            setup_file_endpoints(&api, 1, 1);
            let recorder = api.new_recorder();

            let reader = Arc::new(MemoryReader::new(vec![1u8; size as usize]));
            let err = client
                .upload_attachment(
                    &share_id!(SHARE_ID),
                    &item_id!(ITEM_ID),
                    "a.txt",
                    size,
                    reader.clone(),
                    None,
                )
                .await
                .expect_err("upload should be rejected");
            assert_eq!(reader.reads(), 0);
            assert!(requests_to(recorder.read(), "/pass/v1/file").is_empty());
            err
        }

        #[muon_test::test]
        async fn test_upload_attachment_rejects_too_large(server: muon_test::Server) {
            let err = upload_rejected(server, true, 1001).await;
            assert!(err.to_string().contains("maximum"));
        }

        #[muon_test::test]
        async fn test_upload_attachment_rejects_when_not_allowed(server: muon_test::Server) {
            let err = upload_rejected(server, false, 1).await;
            assert!(err.to_string().contains("not allowed"));
        }

        #[muon_test::test]
        async fn test_link_attachments_batches_adds(server: muon_test::Server) {
            let (raw_client, api) = server.client::<()>();
            let client = make_test_pass_client_with_setup(raw_client, &api, PlanType::Free).await;
            setup_vault_share(&api, SHARE_ID);
            setup_share_keys(&api, SHARE_ID);
            setup_item(&api);
            setup_file_endpoints(&api, 0, 2);
            let recorder = api.new_recorder();

            let pending: Vec<PendingAttachment> = (0..11)
                .map(|i| PendingAttachment {
                    file_id: AttachmentId::new(format!("FILE_{i}")),
                    file_key: Zeroizing::new(crypto::generate_encryption_key()),
                    chunk_count: 0,
                    size: 0,
                })
                .collect();
            let share_id = share_id!(SHARE_ID);
            let item_id = item_id!(ITEM_ID);
            let item = client
                .fetch_item_revision(&share_id, &item_id)
                .await
                .expect("item should be fetched");
            client
                .link_attachments(&share_id, &item_id, &item, &pending, &[])
                .await
                .expect("link should succeed");

            let links = requests_to(recorder.read(), "/link_files");
            assert_eq!(links.len(), 2);
            let bodies: Vec<LinkBody> = links
                .iter()
                .map(|r| serde_json::from_slice(r.body()).unwrap())
                .collect();
            assert_eq!(bodies[0].files_to_add.len(), 10);
            assert_eq!(bodies[1].files_to_add.len(), 1);
            assert!(bodies.iter().all(|b| b.item_revision == REVISION));
        }
    }
}
