//! Local face and subject analysis of the rendered timeline, for covers and thumbnails (which
//! frames are worth one and where the person is), for reframing clips to follow a face and for following what the user
//! boxed in a clip (no model), and a scene model that
//! tells agents what a file shows and where in it the thing some words name is; and finding the voice in a recording,
//! to split its sound; enlarging small or old footage; and reading written text aloud. Runs ONNX models with ONNX
//! Runtime, on the CPU but for enlarging on a Mac; the models are downloaded by the app or the CLI, never here.
pub mod caption_place;
pub mod clicks;
pub mod covered;
mod cutout;
pub mod enhance;
pub mod eyes;
pub mod florence;
pub mod follow;
pub mod frame;
pub mod framing;
pub mod joins;
mod lean;
pub mod looks;
pub mod mask;
pub mod matte;
pub mod models;
mod nets;
pub mod object;
pub mod reframe;
pub mod runtime;
pub mod scene;
pub mod separate;
pub mod source;
pub mod speak;
mod steady;
pub mod thumbnails;
mod timeline;

pub use framing::Format;
pub use mask::{Mask, cached_alpha, mask_path, segment_picture, segment_subject, subject_alpha};
pub use thumbnails::{Candidate, thumbnail_frames};
