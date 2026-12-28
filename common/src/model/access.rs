//! What a member of an organisation may do. Code checks permissions, never roles, so that
//! custom roles can come later.

use super::enums::{OrganisationKind, OrganisationRole};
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
    RatesView,
    ParcelsView,
    /// Receiving parcels, checking them, and reporting problems.
    ParcelsCheck,
    /// Expeditions, labels, and who delivers what.
    TransportManage,
    /// Handing parcels over at a pickup point.
    PickupsHandle,
    /// Delivering to homes.
    DeliveriesMake,
    /// What we owe the carrier.
    StatementsView,
    /// Finding requests, and making or withdrawing offers.
    OffersManage,
}

impl OrganisationRole {
    /// Every organisation has an owner. The other roles belong to one kind.
    pub fn exists_in(self, kind: OrganisationKind) -> bool {
        match self {
            Self::Owner => true,
            Self::Associate => kind == OrganisationKind::Shopper,
            Self::Operations | Self::Finance | Self::Support | Self::PickupPoint | Self::Courier => kind == OrganisationKind::Carrier,
        }
    }

    pub fn allows(self, kind: OrganisationKind, permission: Permission) -> bool {
        use Permission::*;
        match (kind, self) {
            (OrganisationKind::Carrier, Self::Owner) => permission != OffersManage,
            (OrganisationKind::Carrier, Self::Operations) => matches!(
                permission,
                TeamView | SitesView | ZonesView | ZonesManage | ParcelsView | ParcelsCheck | TransportManage | PickupsHandle | DeliveriesMake
            ),
            (OrganisationKind::Carrier, Self::Finance) => matches!(permission, TeamView | SitesView | ZonesView | RatesView | ParcelsView | StatementsView),
            (OrganisationKind::Carrier, Self::Support) => matches!(permission, TeamView | SitesView | ZonesView | ParcelsView),
            (OrganisationKind::Carrier, Self::PickupPoint) => matches!(permission, SitesView | PickupsHandle),
            (OrganisationKind::Carrier, Self::Courier) => matches!(permission, SitesView | DeliveriesMake),
            (OrganisationKind::Shopper, Self::Owner) => matches!(permission, TeamView | TeamManage | OffersManage),
            (OrganisationKind::Shopper, Self::Associate) => matches!(permission, TeamView | OffersManage),
            _ => false,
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

    pub fn is_owner(&self) -> bool {
        self.roles.contains(&OrganisationRole::Owner)
    }

    /// Whether an owner may give it to someone. Only an admin names an owner.
    pub fn is_assignable(&self, kind: OrganisationKind) -> bool {
        let some_site = match &self.sites {
            SiteScope::All => true,
            SiteScope::Only(sites) => is_set(sites),
        };
        is_set(&self.roles) && self.roles.iter().all(|role| role.exists_in(kind)) && some_site && !self.is_owner()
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
    use crate::model::organisation::Membership;
    use strum::IntoEnumIterator;

    #[test]
    fn roles_grant_only_their_permissions() {
        let all = [
            TeamView,
            TeamManage,
            SitesView,
            SitesManage,
            ZonesView,
            ZonesManage,
            RatesView,
            ParcelsView,
            ParcelsCheck,
            TransportManage,
            PickupsHandle,
            DeliveriesMake,
            StatementsView,
            OffersManage,
        ];
        for role in OrganisationRole::iter() {
            let granted = |kind| all.into_iter().filter(|permission| role.allows(kind, *permission)).collect::<Vec<_>>();
            let (carrier, shopper) = match role {
                OrganisationRole::Owner => (all[..13].to_vec(), vec![TeamView, TeamManage, OffersManage]),
                OrganisationRole::Operations => (
                    vec![TeamView, SitesView, ZonesView, ZonesManage, ParcelsView, ParcelsCheck, TransportManage, PickupsHandle, DeliveriesMake],
                    vec![],
                ),
                OrganisationRole::Finance => (vec![TeamView, SitesView, ZonesView, RatesView, ParcelsView, StatementsView], vec![]),
                OrganisationRole::Support => (vec![TeamView, SitesView, ZonesView, ParcelsView], vec![]),
                OrganisationRole::PickupPoint => (vec![SitesView, PickupsHandle], vec![]),
                OrganisationRole::Courier => (vec![SitesView, DeliveriesMake], vec![]),
                OrganisationRole::Associate => (vec![], vec![TeamView, OffersManage]),
            };
            assert_eq!((granted(OrganisationKind::Carrier), granted(OrganisationKind::Shopper)), (carrier, shopper), "{role:?}");
        }
        let roles = vec![OrganisationRole::Courier, OrganisationRole::Finance];
        let both = Membership {
            organisation_id: Uuid::nil(),
            organisation_name: String::new(),
            kind: OrganisationKind::Carrier,
            shopper: None,
            access: Access { roles, sites: SiteScope::All },
        };
        assert!(both.allows(RatesView) && both.allows(SitesView) && !both.allows(ZonesManage));
    }
}
