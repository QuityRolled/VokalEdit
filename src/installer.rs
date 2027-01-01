//! Shared VokalEdit installer, uninstaller and update-window visuals.
//!
//! The Windows setup binary embeds a ZIP payload after its executable image.
//! The Linux setup binary copies the files that sit next to it in the release
//! archive. Both use the same frameless dark egui wizard and the same silent
//! argument parser.

#![allow(clippy::too_many_arguments)]
#![allow(dead_code)]

include!("installer/part1.rs");
include!("installer/part2.rs");
include!("installer/part3a.rs");
include!("installer/part3b.rs");
include!("installer/part4.rs");
