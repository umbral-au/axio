//! What the app adds to [`axio_worktrees`]: the set-up of a new worktree, the
//! Trash and where Axio keeps its own data.
pub mod setup;
#[cfg(test)]
mod together;
pub mod trash;
pub use axio_worktrees::{
    BRANCH, Listing, PATH, Place, Worktree, list, lost, made, network, remove, same, task, top,
    verify, within,
};

/// Where Axio's own data is now, for the checks of a removal.
pub(crate) fn own_data() -> remove::OwnData {
    use remove::OwnData;
    crate::places::data_root().map_or(OwnData::Unavailable, OwnData::At)
}
