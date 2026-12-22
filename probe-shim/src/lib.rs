#![allow(dead_code)]
extern crate self as whisper_rs;
pub mod whisper_rs_sys {
    #![allow(non_upper_case_globals)]
    pub const ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_GPU: i32 = 1;
    pub const ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_IGPU: i32 = 2;
    pub unsafe fn ggml_backend_dev_count() -> usize { 0 }
    pub unsafe fn ggml_backend_dev_get(_: usize) -> usize { 0 }
    pub unsafe fn ggml_backend_dev_type(_: usize) -> i32 { 0 }
    pub unsafe fn ggml_backend_dev_memory(_: usize, _: *mut usize, _: *mut usize) {}
}
mod ggml { pub fn ready() -> Result<(), ()> { Ok(()) } }
fn models_dir() -> std::path::PathBuf { Default::default() }
#[path = "../../crates/analysis/src/card.rs"]
mod card;
