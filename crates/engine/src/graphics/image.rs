//! The pictures image nodes show, decoded once per file version with the engine's still reading, upright and at the
//! file's own resolution up to a bound, with halved copies for drawing them small without shimmer.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use tiny_skia::{IntSize, Pixmap};

use crate::model::{Asset, AssetKind, Project};

/// The most pixels a picture is decoded with; a larger file is scaled down to it.
const MAX_PIXELS: u64 = 12 << 20;
/// The decoded pictures kept at once, their halved copies included; the pictures of the scene being drawn and the
/// ones drawn just before it stay whatever they take.
const MAX_CACHE_BYTES: usize = 256 << 20;
const MAX_CACHED: usize = 256;
/// Pictures read within this many reads are on screen together, as those of two graphics over each other.
const RECENT: u64 = 16;
const MAX_FAILED: usize = 1024;
/// The pictures one scene shows at most, so the scene being drawn never holds more than a bounded amount.
pub const MAX_PICTURES: usize = 8;
/// Halved copies stop at this long side.
const MIN_LEVEL_SIDE: u32 = 32;

/// A decoded picture in premultiplied alpha, then each half the size of the one before.
pub struct Picture {
    pub levels: Vec<Pixmap>,
}

impl Picture {
    fn bytes(&self) -> usize {
        self.levels.iter().map(|l| l.data().len()).sum()
    }
}

#[derive(Default)]
struct Cache {
    /// By file version, with when it was last drawn.
    pictures: HashMap<String, (Arc<Picture>, u64)>,
    bytes: usize,
    clock: u64,
    /// The file versions that cannot be decoded, so such a file is not read every frame and its graphic can say so.
    failed: HashSet<String>,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache::default()));

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The upright size of each picture `scene` shows, or why it cannot show it.
pub fn sizes(project: &Project, scene: &serde_json::Value) -> super::layout::Images {
    super::scene::images(scene)
        .into_iter()
        .map(|id| {
            let size = match project.asset(&id) {
                None => Err(format!("assetId \"{id}\" names no media of the project")),
                Some(a) if a.kind != AssetKind::Image => Err(format!(
                    "assetId \"{id}\" is a {}; an image node shows a picture, and a video goes over the footage with \
                     addPictureInPicture or addOverlay",
                    if a.kind == AssetKind::Audio { "sound" } else { "video" }
                )),
                Some(a) if a.width == 0 || a.height == 0 => Err(format!("the size of picture \"{id}\" is unknown")),
                Some(a) => Ok((a.width, a.height)),
            };
            (id, size)
        })
        .collect()
}

/// The file version of each picture `scene` shows, by asset id: what its drawn frames depend on.
pub fn versions(project: &Project, scene: &serde_json::Value) -> BTreeMap<String, String> {
    super::scene::images(scene)
        .into_iter()
        .filter_map(|id| {
            let asset = project.asset(&id).filter(|a| a.kind == AssetKind::Image)?;
            Some((id, crate::media::file_key(&asset.path)))
        })
        .collect()
}

/// The pictures of `versions` that can be drawn now, by asset id; a missing or broken file is left out.
pub fn load_all(project: &Project, versions: &BTreeMap<String, String>) -> HashMap<String, Arc<Picture>> {
    let scene: HashSet<&str> = versions.values().map(String::as_str).collect();
    versions.iter().filter_map(|(id, version)| Some((id.clone(), load(project.asset(id)?, version, &scene)?))).collect()
}

/// Whether the file of `asset` could not be decoded when a graphic last drew it.
pub fn unreadable(asset: &Asset) -> bool {
    cache().failed.contains(&crate::media::file_key(&asset.path))
}

fn load(asset: &Asset, version: &str, scene: &HashSet<&str>) -> Option<Arc<Picture>> {
    {
        let mut cache = cache();
        cache.clock += 1;
        let now = cache.clock;
        if let Some((found, used)) = cache.pictures.get_mut(version) {
            *used = now;
            return Some(found.clone());
        }
        if cache.failed.contains(version) {
            return None;
        }
    }
    let decoded = decode(asset).map(Arc::new);
    let mut cache = cache();
    let picture = match decoded {
        Ok(picture) => picture,
        Err(error) => {
            log::warn!("Cannot draw the picture {} in a graphic: {error:#}", asset.path);
            if cache.failed.len() >= MAX_FAILED {
                cache.failed.clear();
            }
            cache.failed.insert(version.to_owned());
            return None;
        }
    };
    let now = cache.clock + 1;
    cache.clock = now;
    // The pictures drawn longest ago go first, never one of the scene being drawn or of a graphic drawn with it:
    // it would be decoded again for the next frame.
    while cache.bytes + picture.bytes() > MAX_CACHE_BYTES || cache.pictures.len() >= MAX_CACHED {
        let old = cache.pictures.iter().filter(|(key, kept)| !scene.contains(key.as_str()) && kept.1 + RECENT < now);
        let Some(key) = old.min_by_key(|(_, kept)| kept.1).map(|(key, _)| key.clone()) else { break };
        if let Some((gone, _)) = cache.pictures.remove(&key) {
            cache.bytes -= gone.bytes();
        }
    }
    match cache.pictures.insert(version.to_owned(), (picture.clone(), now)) {
        Some((before, _)) => cache.bytes = cache.bytes - before.bytes() + picture.bytes(),
        None => cache.bytes += picture.bytes(),
    }
    Some(picture)
}

fn decode(asset: &Asset) -> anyhow::Result<Picture> {
    let (w, h) = (asset.width.max(1) as u64, asset.height.max(1) as u64);
    let long = w.max(h) as f64;
    let k = (MAX_PIXELS as f64 / (w * h) as f64).sqrt().min(1.0);
    let image = crate::render::decode_picture(asset, (long * k).floor().max(1.0) as u32)?;
    let mut data = image.data.to_vec();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u16;
        if a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u16 * a + 127) / 255) as u8;
            }
        }
    }
    let size = IntSize::from_wh(image.width, image.height).ok_or_else(|| anyhow::anyhow!("an empty picture"))?;
    let mut levels = vec![Pixmap::from_vec(data, size).ok_or_else(|| anyhow::anyhow!("a picture too large"))?];
    while let Some(last) = levels.last().filter(|l| l.width().max(l.height()) / 2 >= MIN_LEVEL_SIDE) {
        let half = halve(last);
        levels.push(half);
    }
    Ok(Picture { levels })
}

/// `p` at half its size, each pixel the average of the four under it, as premultiplied colour averages without dark
/// edges.
fn halve(p: &Pixmap) -> Pixmap {
    let (sw, sh) = (p.width() as usize, p.height() as usize);
    let (w, h) = (sw.div_ceil(2), sh.div_ceil(2));
    let src = p.data();
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for sy in (2 * y)..(2 * y + 2).min(sh) {
                for sx in (2 * x)..(2 * x + 2).min(sw) {
                    let i = (sy * sw + sx) * 4;
                    for c in 0..4 {
                        sum[c] += src[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = (y * w + x) * 4;
            for c in 0..4 {
                out[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    Pixmap::from_vec(out, IntSize::from_wh(w as u32, h as u32).expect("a half of a picture")).expect("its pixels")
}
