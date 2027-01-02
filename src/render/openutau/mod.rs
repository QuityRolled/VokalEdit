//! OpenUtau-derived rendering helpers (MIT).
//!
//! Based on OpenUtau (MIT), https://github.com/openutau/OpenUtau
//! Copyright (c) 2014 StAkira. Licensed under the MIT License; see NOTICE.
//!
//! The phonemizer rules and tables come from the OpenUtau JA CVVC / JA VCV
//! phonemizers. The resampler follows the Worldline resampler's analysis /
//! synthesis pipeline and expression parameters in a compact Rust form.

pub mod phonemizer;
pub mod resampler;
