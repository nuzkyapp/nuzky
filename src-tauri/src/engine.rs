use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use nuzky_engine::Project;
pub use nuzky_preview::{Engine, Msg, Transport};
use nuzky_preview::{Events, FrameSink};
use tauri::{AppHandle, Emitter};

use crate::preview_server::PreviewServer;

struct AppEvents(AppHandle);

impl Events for AppEvents {
    fn transport(&self, transport: Transport) {
        self.0.emit("transport", transport).ok();
    }

    fn error(&self, error: Option<&str>) {
        self.0.emit("engine-error", error).ok();
    }

    fn effects_skipped(&self, names: &[String]) {
        self.0.emit("effects-skipped", names).ok();
    }

    fn sound_failed(&self) {
        self.0.emit("sound-failed", ()).ok();
    }
}

/// A preview of something other than the project, such as a video before it is added, reporting under its
/// own event names.
struct Other {
    app: AppHandle,
    transport: &'static str,
    error: &'static str,
}

impl Events for Other {
    fn transport(&self, transport: Transport) {
        self.app.emit(self.transport, transport).ok();
    }

    fn error(&self, error: Option<&str>) {
        self.app.emit(self.error, error).ok();
    }
}

impl FrameSink for PreviewServer {
    fn publish(&self, width: u32, height: u32, flags: u32, t_us: i64, due: Instant, generation: u32, rgba: &[u8]) {
        PreviewServer::publish(self, width, height, flags, t_us, due, generation, rgba);
    }
}

pub fn start(app: AppHandle, server: Arc<PreviewServer>, project: Arc<Project>, cache_dir: PathBuf) -> Engine {
    Engine::start(AppEvents(app), server, project, cache_dir.clone(), renderer(cache_dir))
}

pub fn start_other(
    app: AppHandle,
    (transport, error): (&'static str, &'static str),
    server: Arc<PreviewServer>,
    project: Arc<Project>,
    cache_dir: PathBuf,
) -> Engine {
    Engine::start(Other { app, transport, error }, server, project, cache_dir.clone(), renderer(cache_dir))
}

fn renderer(cache_dir: PathBuf) -> impl Fn() -> anyhow::Result<nuzky_engine::Renderer> + Send + 'static {
    let make = nuzky_preview::renderer(cache_dir);
    move || {
        let renderer = make()?;
        crate::diagnostics::set_graphics(renderer.adapter_name());
        Ok(renderer)
    }
}
