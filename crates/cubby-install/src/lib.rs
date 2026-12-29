//! Cubby's download engine, for any store: installs a build described as a
//! [`Plan`] (files cut from chunks) by fetching each chunk from a
//! [`Source`], writing the files and checking each against its hash;
//! verifies an install; removes one.
//!
//! Chunks are fetched ahead of the writer on several threads, in the order
//! the files need them, and kept only while files still need them, within a
//! memory budget: a chunk wanted again after the budget forced it out is
//! fetched again. Each finished file is recorded in the install folder
//! (`.cubby/progress`), so an install that stops (paused, the service
//! closed, the machine off) resumes from the next file. Stopping is asked
//! for through [`Control`]; the engine stops between pieces. A [`Limit`]
//! paces the fetches to a download speed, and [`space_needed`] says how much
//! more a run will write, for checking the drive first.
//!
//! Nothing here touches the network or knows a store: the service gives the
//! engine a source that does.

mod plan;
mod run;

pub use plan::{LocalCopy, Part, Plan, PlanChunk, PlanFile};
pub use run::{
    Control, Ended, InstallError, Limit, Source, copy_tree, discard, install,
    make_links_and_folders, remove, remove_gone, resume_tree, space_needed, tree_size, verify,
};
