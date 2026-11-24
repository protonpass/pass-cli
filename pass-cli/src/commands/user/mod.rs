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
use crate::commands::OutputFormat;
use crate::commands::organization::generate_user_report;
use crate::helpers::CliPassClient as PassClient;
use anyhow::Result;
use clap::Subcommand;
use parking_lot::RwLock;
use pass::auth::PassSessionStore;
use std::sync::Arc;

pub mod info;

#[derive(Subcommand)]
pub enum UserCommands {
    #[command(about = "Show user info")]
    Info {
        #[arg(long, default_value = "human")]
        output: OutputFormat,
    },
    #[command(
        about = "[DEPRECATED] Generate a report on users in the organization. Use `organization generate-user-report` instead"
    )]
    GenerateReport {
        #[arg(long, default_value = "human")]
        output: OutputFormat,
    },
}

pub async fn run(
    subcommand: UserCommands,
    client: PassClient,
    store: Arc<RwLock<PassSessionStore>>,
) -> Result<()> {
    match subcommand {
        UserCommands::Info { output } => info::run(client, output, store).await,
        UserCommands::GenerateReport { output } => {
            eprintln!(
                "Warning: `user generate-report` is deprecated and will be removed in a future release. Use `organization generate-user-report` instead."
            );
            generate_user_report::run(client, output).await
        }
    }
}
