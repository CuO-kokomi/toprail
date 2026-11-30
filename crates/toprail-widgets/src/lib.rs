//! Cross-platform developer widget services for Toprail.
//!
//! Tier 2 companions: `git`, `sysinfo`, `ports`, `docker`, `timer`.
//! Tier 3 opt-in utilities: `clipboard`, `translator`, `quick_launch`.

pub mod clipboard;
pub mod docker;
pub mod git;
pub mod ports;
pub mod quick_launch;
pub mod sysinfo;
pub mod timer;
pub mod translator;
