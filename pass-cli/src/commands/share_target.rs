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

use anyhow::{Result, anyhow};
use pass::domain::{GroupId, GroupQuery};

pub enum ShareTarget {
    Email(String),
    Group(GroupQuery),
}

impl ShareTarget {
    pub fn new(
        email: Option<String>,
        group_id: Option<String>,
        group_name: Option<String>,
    ) -> Result<Self> {
        match (email, group_id, group_name) {
            (Some(email), None, None) => Ok(Self::Email(email)),
            (None, Some(id), None) => Ok(Self::Group(GroupQuery::Id(GroupId::new(id)))),
            (None, None, Some(name)) => Ok(Self::Group(GroupQuery::Name(name))),
            _ => Err(anyhow!(
                "Please provide exactly one of: email, --group-id or --group-name"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    #[test]
    fn accepts_single_target() {
        assert!(matches!(
            ShareTarget::new(s("a@b.c"), None, None),
            Ok(ShareTarget::Email(_))
        ));
        assert!(matches!(
            ShareTarget::new(None, s("id"), None),
            Ok(ShareTarget::Group(GroupQuery::Id(_)))
        ));
        assert!(matches!(
            ShareTarget::new(None, None, s("n")),
            Ok(ShareTarget::Group(GroupQuery::Name(_)))
        ));
    }

    #[test]
    fn rejects_none_or_many() {
        assert!(ShareTarget::new(None, None, None).is_err());
        assert!(ShareTarget::new(s("a"), s("b"), None).is_err());
        assert!(ShareTarget::new(None, s("b"), s("c")).is_err());
    }
}
