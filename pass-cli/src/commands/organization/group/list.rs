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
use crate::helpers::CliPassClient as PassClient;
use anyhow::{Context, Result};
use pass::domain::Group;

#[derive(serde::Serialize)]
struct GroupList {
    groups: Vec<Group>,
}

fn format_human(group: &Group) -> String {
    format!(
        "- [{}] {} | {}",
        group.id,
        group.name,
        group.email.as_deref().unwrap_or("-")
    )
}

pub async fn run(client: PassClient, output: OutputFormat) -> Result<()> {
    let groups = client.list_groups().await.context("Error listing groups")?;

    match output {
        OutputFormat::Human => {
            for group in &groups {
                println!("{}", format_human(group));
            }
        }
        OutputFormat::Json => {
            let as_json = serde_json::to_string_pretty(&GroupList { groups })
                .context("Error serializing group list")?;
            println!("{}", as_json);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pass::domain::GroupId;

    fn group(email: Option<&str>) -> Group {
        Group {
            id: GroupId::new("g1".to_string()),
            name: "Eng".to_string(),
            email: email.map(String::from),
        }
    }

    #[test]
    fn human_with_email() {
        assert_eq!(
            "- [g1] Eng | eng@x.com",
            format_human(&group(Some("eng@x.com")))
        );
    }

    #[test]
    fn human_without_email() {
        assert_eq!("- [g1] Eng | -", format_human(&group(None)));
    }

    #[test]
    fn json_shape() {
        let json = serde_json::to_value(GroupList {
            groups: vec![group(Some("eng@x.com"))],
        })
        .unwrap();
        assert_eq!("g1", json["groups"][0]["id"]);
        assert_eq!("Eng", json["groups"][0]["name"]);
        assert_eq!("eng@x.com", json["groups"][0]["email"]);
    }
}
