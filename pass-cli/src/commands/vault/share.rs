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

use super::VaultQuery;
use crate::commands::Role;
use crate::commands::share_target::ShareTarget;
use crate::helpers::CliPassClient as PassClient;
use anyhow::{Context, Result};
use pass::domain::ShareRole;

pub async fn run(
    client: PassClient,
    query: VaultQuery,
    target: ShareTarget,
    role: Role,
) -> Result<()> {
    let share_id = query.resolve(&client).await?;
    let role = ShareRole::from(role);
    match target {
        ShareTarget::Email(email) => client
            .share_vault(&share_id, &email, &role)
            .await
            .context("Error sharing vault")?,
        ShareTarget::Group(query) => {
            let group = client
                .find_group(&query)
                .await
                .context("Error finding group")?;
            client
                .share_vault_with_group(&share_id, &group.id, &role)
                .await
                .context("Error sharing vault with group")?;
            println!("Vault shared with group {}", group.name);
        }
    }

    Ok(())
}
