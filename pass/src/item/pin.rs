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
use crate::domain::{ItemId, ShareId};
use crate::{PassClient, PassClientContext};
use anyhow::{Context, Result};
use muon::{DELETE, POST};
use pass_derive::sdk_export;

#[derive(Clone, Copy)]
enum PinAction {
    Pin,
    Unpin,
}

impl PinAction {
    fn label(self) -> &'static str {
        match self {
            Self::Pin => "pin",
            Self::Unpin => "unpin",
        }
    }
}

#[sdk_export]
impl<C: PassClientContext> PassClient<C> {
    #[sdk_export]
    pub async fn pin_item(&self, share_id: &ShareId, item_id: &ItemId) -> Result<()> {
        self.set_item_pin(share_id, item_id, PinAction::Pin).await
    }

    #[sdk_export]
    pub async fn unpin_item(&self, share_id: &ShareId, item_id: &ItemId) -> Result<()> {
        self.set_item_pin(share_id, item_id, PinAction::Unpin).await
    }

    async fn set_item_pin(
        &self,
        share_id: &ShareId,
        item_id: &ItemId,
        action: PinAction,
    ) -> Result<()> {
        let label = action.label();
        let req = match action {
            PinAction::Pin => POST!("/pass/v1/share/{share_id}/item/{item_id}/pin"),
            PinAction::Unpin => DELETE!("/pass/v1/share/{share_id}/item/{item_id}/pin"),
        };

        let res = self
            .send(req)
            .await
            .with_context(|| format!("Failed to send {label} item request"))?;

        let response: CodeResponse = assert_response!(res);
        response.success_guard()?;
        self.clear_items_cache(share_id).await;
        Ok(())
    }
}
