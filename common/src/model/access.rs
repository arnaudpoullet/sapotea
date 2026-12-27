//! What a member of an organisation may do. Code checks permissions, never roles, so that
//! custom roles can come later.

use super::enums::OrganisationRole;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    TeamView,
    TeamManage,
    SitesView,
    SitesManage,
    ZonesView,
    ZonesManage,
}

impl OrganisationRole {
    pub fn allows(self, permission: Permission) -> bool {
        use Permission::*;
        match self {
            Self::Owner => true,
            Self::Operations => matches!(permission, TeamView | SitesView | ZonesView | ZonesManage),
            Self::Finance | Self::Support => matches!(permission, TeamView | SitesView | ZonesView),
            Self::PickupPoint | Self::Courier => matches!(permission, SitesView),
        }
    }
}

/// A person's place in an organisation: the union of their roles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub roles: Vec<OrganisationRole>,
    pub sites: SiteScope,
}

/// Where the roles apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteScope {
    All,
    /// Empty once every site it held is gone: the member then sees no site.
    Only(Vec<Uuid>),
}

impl Access {
    pub fn owner() -> Self {
        Self {
            roles: vec![OrganisationRole::Owner],
            sites: SiteScope::All,
        }
    }

    pub fn allows(&self, permission: Permission) -> bool {
        self.roles.iter().any(|role| role.allows(permission))
    }

    pub fn is_owner(&self) -> bool {
        self.roles.contains(&OrganisationRole::Owner)
    }

    /// Whether an owner may give it to someone. Only an admin names an owner.
    pub fn is_assignable(&self) -> bool {
        let some_site = match &self.sites {
            SiteScope::All => true,
            SiteScope::Only(sites) => is_set(sites),
        };
        is_set(&self.roles) && some_site && !self.is_owner()
    }
}

/// Whether a list has something in it, and nothing twice.
fn is_set<T: PartialEq>(items: &[T]) -> bool {
    !items.is_empty() && !items.iter().enumerate().any(|(index, item)| items[..index].contains(item))
}

#[cfg(test)]
mod tests {
    use super::Permission::*;
    use super::*;
    use strum::IntoEnumIterator;

    #[test]
    fn roles_grant_only_their_permissions() {
        let all = [TeamView, TeamManage, SitesView, SitesManage, ZonesView, ZonesManage];
        let granted = |access: &Access| all.into_iter().filter(|permission| access.allows(*permission)).collect::<Vec<_>>();
        for role in OrganisationRole::iter() {
            let expected = match role {
                OrganisationRole::Owner => all.to_vec(),
                OrganisationRole::Operations => vec![TeamView, SitesView, ZonesView, ZonesManage],
                OrganisationRole::Finance | OrganisationRole::Support => vec![TeamView, SitesView, ZonesView],
                OrganisationRole::PickupPoint | OrganisationRole::Courier => vec![SitesView],
            };
            assert_eq!(
                granted(&Access {
                    roles: vec![role],
                    sites: SiteScope::All
                }),
                expected,
                "{role:?}"
            );
        }
        let both = Access {
            roles: vec![OrganisationRole::Courier, OrganisationRole::Finance],
            sites: SiteScope::All,
        };
        assert_eq!(granted(&both), [TeamView, SitesView, ZonesView]);
    }
}
