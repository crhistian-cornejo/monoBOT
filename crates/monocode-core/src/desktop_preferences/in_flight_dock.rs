//! Where the Captains' "In flight" list lives: pinned as a tab of the right
//! panel, or shown on demand as a popover from the Captains overview header.
//! Kept in the native settings table, so a desktop and a development copy
//! each remember their own choice.
use crate::store::Store;

pub const KEY: &str = "monocode.inFlightDock";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InFlightDock {
    /// A tab of the right panel while anything is in flight.
    #[default]
    Panel,
    /// Only the overview header's popover.
    Popover,
}

impl InFlightDock {
    pub fn id(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Popover => "popover",
        }
    }
    /// Anything unknown is the default, the panel.
    pub fn from_id(id: &str) -> Self {
        match id.trim() {
            "popover" => Self::Popover,
            _ => Self::Panel,
        }
    }
    /// Reads the store: call it off the interface thread.
    pub fn load(store: &Store) -> Self {
        store
            .setting(KEY)
            .ok()
            .flatten()
            .map(|id| Self::from_id(&id))
            .unwrap_or_default()
    }
    /// Writes the store: call it off the interface thread.
    pub fn save(self, store: &Store) -> Result<(), String> {
        store.save_setting(KEY, self.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_flight_dock_round_trips_and_defaults_to_the_panel() {
        let store = Store::open(std::path::Path::new(":memory:")).unwrap();
        assert_eq!(InFlightDock::load(&store), InFlightDock::Panel);
        InFlightDock::Popover.save(&store).unwrap();
        assert_eq!(InFlightDock::load(&store), InFlightDock::Popover);
        assert_eq!(InFlightDock::from_id("anything"), InFlightDock::Panel);
    }
}
