use crate::core::{
    color::Color,
    ids::{ProfileId, SpaceId},
};

/// Icon chosen for a site-data container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ContainerIcon {
    #[default]
    Personal,
    Work,
    Shopping,
    Social,
    Events,
    Banking,
    Star,
    Travel,
    School,
    Private,
    Messaging,
}

/// Browser operation on a profile's editable container catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ContainerEdit {
    Create,
    Update,
    Remove,
    Move,
}

/// One named storage container in a browser profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub icon: ContainerIcon,
    pub color: Color,
}

/// An authoritative list of containers and whether the profile supports them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContainerCatalog {
    pub available: bool,
    pub entries: Vec<Container>,
}

/// Container identities are local to their profiles.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContainerKey {
    pub profile: ProfileId,
    pub id: String,
}

/// The container that the user picked for one new tab. An empty id is a tab
/// without a container, even in a Space that has a default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContainerChoice {
    pub space: SpaceId,
    pub container: ContainerKey,
}
