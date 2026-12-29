//! The person's projects on their other devices (`nuzky_core::nearby`): the phone finds their computer on the same
//! network and keeps the projects the same on both.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use nuzky_account::Account;
use nuzky_core::library::{Library, key};
use nuzky_core::nearby::{self, Nearby, Place, Removed};
use nuzky_session::host::Host;
use nuzky_session::store;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::{APP, emit, jobs, trash};

pub const AREA: Area = Area { free, app: |_, _, _| None, project: |_, _, _, _| None };

struct Phone(Arc<Library>);

impl Place for Phone {
    fn account(&self) -> Account {
        nuzky_core::account::account()
    }

    fn library(&self) -> Arc<Library> {
        self.0.clone()
    }

    fn open(&self) -> Option<Arc<Host>> {
        crate::with_open(|open, _| open.host.clone())
    }

    fn changed(&self) {
        emit("nearby", &status(), &[]);
    }

    fn projects_changed(&self) {
        emit("projectsChanged", &Value::Null, &[]);
    }

    fn trash(&self, path: &Path) -> Result<()> {
        put_in_trash(&self.0, path).map(|_| ())
    }

    fn remove(&self, path: &Path) -> Result<()> {
        if let Some(open) = self.open() {
            open.session.flush()?;
        }
        let ids = put_in_trash(&self.0, path)?;
        trash::delete(&store::data_dir(), Some(&ids), &Default::default()).map(|_| ())
    }

    fn hold(&self, folder: &str, on: bool) {
        trash::hold(&[folder.to_owned()], on);
    }

    fn fonts_changed(&self) {
        crate::look::forget_fonts();
    }
}

fn put_in_trash(library: &Library, path: &Path) -> Result<Vec<String>> {
    let current = crate::with_open(|open, _| key(&open.path)).unwrap_or_default();
    let (ids, failed) = trash::put(library, vec![key(path)], &current)?;
    anyhow::ensure!(failed.is_empty(), "{}", failed.join(" "));
    Ok(ids)
}

pub fn start(library: Arc<Library>) {
    nearby::start(Phone(library));
}

fn status() -> Value {
    json!(nearby::nearby().map(|nearby| nearby.status()).unwrap_or_default())
}

fn with(work: impl FnOnce(&Nearby) -> Result<Value>) -> Result<Value> {
    work(nearby::nearby().context("Nuzky is still starting")?)
}

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "nearbyStatus" => jobs::spawn("nearby", |_, _| with(|nearby| Ok(json!(nearby.fresh_status())))),
        "nearbyPoster" => args.text("id").and_then(|id| {
            with(|nearby| {
                Ok(json!(
                    nearby.poster(&id).map(|png| format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png)))
                ))
            })
        }),
        "nearbyCopy" => with(|nearby| {
            nearby.copy(args.flag("on"));
            Ok(Value::Null)
        }),
        "nearbyLimit" => args.read::<Option<u64>>("gigabytes").and_then(|limit| {
            with(|nearby| {
                nearby.set_limit(limit);
                Ok(Value::Null)
            })
        }),
        "nearbyBring" => args.text("id").and_then(|id| {
            with(|nearby| {
                nearby.bring(&id);
                Ok(Value::Null)
            })
        }),
        "nearbyChoose" => args.text("id").and_then(|id| {
            with(|nearby| {
                log::info!(target: "action", "choose between two versions of a project");
                nearby.choose(&id, args.flag("mine")).map(|()| Value::Null)
            })
        }),
        "nearbyKeepAccount" => with(|nearby| {
            nearby.keep_account();
            Ok(Value::Null)
        }),
        "nearbyEditHere" => jobs::spawn("nearby", |_, _| {
            with(|nearby| {
                nearby.edit_here();
                Ok(Value::Null)
            })
        }),
        "nearbyOpening" => args.text("path").and_then(|path| {
            jobs::spawn("nearby", move |_, _| {
                with(|nearby| {
                    nearby.opening(Path::new(&path));
                    Ok(Value::Null)
                })
            })
        }),
        "nearbyClosed" => with(|nearby| {
            nearby.closed();
            Ok(Value::Null)
        }),
        "nearbyElsewhere" => args.text("path").and_then(|path| {
            jobs::spawn("nearby", move |_, _| with(|nearby| Ok(json!(nearby.is_elsewhere(Path::new(&path))))))
        }),
        "removeFromPhone" => args.read::<Vec<String>>("paths").and_then(|paths| {
            jobs::spawn("nearby", move |_, _| {
                with(|nearby| {
                    log::info!(target: "action", "remove {} projects from the phone", paths.len());
                    for path in paths.iter().map(Path::new) {
                        anyhow::ensure!(nearby.is_elsewhere(path), "Your computer doesn't have the last changes yet.");
                        nearby.removed(&[path.to_owned()], Removed::Here);
                        nearby.take_off(path)?;
                    }
                    Ok(Value::Null)
                })
            })
        }),
        _ => return None,
    })
}

/// The projects at `paths` go to the Trash here, and on the person's other devices.
pub fn trashed(paths: &[String]) {
    if let Some(nearby) = nearby::nearby() {
        nearby.removed(&paths.iter().map(Into::into).collect::<Vec<_>>(), Removed::Everywhere);
    }
}

pub fn restored(ids: &[String]) {
    if let Some(nearby) = nearby::nearby() {
        let paths = ids.iter().map(|id| store::projects_dir().join(format!("{id}.{}", store::EXTENSION)));
        nearby.restored(&paths.collect::<Vec<_>>());
    }
}

/// Called without the app held, as the other device's last edits may still arrive.
pub fn opened() {
    if APP.lock().unwrap().is_some()
        && let Some(nearby) = nearby::nearby()
    {
        nearby.opened();
    }
}
