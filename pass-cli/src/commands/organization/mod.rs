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

pub mod generate_user_report;
mod group;

use crate::commands::OutputFormat;
use crate::helpers::CliPassClient as PassClient;
use anyhow::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum OrganizationCommands {
    #[command(about = "Manage organization groups", subcommand)]
    Group(group::GroupCommands),
    #[command(about = "Generate a report on users in the organization")]
    GenerateUserReport {
        #[arg(long, default_value = "human")]
        output: OutputFormat,
    },
}

pub async fn run(command: OrganizationCommands, client: PassClient) -> Result<()> {
    match command {
        OrganizationCommands::Group(command) => group::run(command, client).await,
        OrganizationCommands::GenerateUserReport { output } => {
            generate_user_report::run(client, output).await
        }
    }
}
