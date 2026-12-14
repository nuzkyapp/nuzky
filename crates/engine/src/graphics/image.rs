//! The pictures image nodes show, decoded once per file version with the engine's still reading, upright and at the
//! file's own resolution up to a bound, with halved copies for drawing them small without shimmer.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use tiny_skia::{IntSize, Pixmap};

use crate::model::{Asset, AssetKind, Project};

/// The most pixels a picture is decoded with; a larger file is scaled down to it.
const MAX_PIXELS: u64 = 24 << 20;
/// The decoded pictures kept at once, their halved copies included.
const MAX_CACHE_BYTES: usize = 256 << 20;
/// Halved copies stop at this long side.
const MIN_LEVEL_SIDE: u32 = 32;

/// A decoded picture in premultiplied alpha, then each half the size of the one before.
pub struct Picture {
    pub levels: Vec<Pixmap>,
    /// The file version it was decoded from.
    pub version: String,
}

impl Picture {
    fn bytes(&self) -> usize {
        self.levels.iter().map(|l| l.data().len()).sum()
    }
}

#[derive(Default)]
struct Cache {
    /// By file version; `None` for a file that cannot be decoded, so a missing file is not read every frame.
    pictures: HashMap<String, Option<Arc<Picture>>>,
    bytes: usize,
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

/// The pictures `scene` shows that can be drawn now, by asset id; a missing or broken file is left out.
pub fn load_all(project: &Project, scene: &serde_json::Value) -> HashMap<String, Arc<Picture>> {
    super::scene::images(scene)
        .into_iter()
        .filter_map(|id| {
            let asset = project.asset(&id).filter(|a| a.kind == AssetKind::Image)?;
            Some((id, load(asset)?))
        })
        .collect()
}

fn load(asset: &Asset) -> Option<Arc<Picture>> {
    let key = crate::media::file_key(&asset.path);
    if let Some(found) = cache().pictures.get(&key) {
        return found.clone();
    }
    let decoded = match decode(asset, key.clone()) {
        Ok(picture) => Some(Arc::new(picture)),
        Err(error) => {
            log::warn!("Cannot draw the picture {} in a graphic: {error:#}", asset.path);
            None
        }
    };
    let mut cache = cache();
    let bytes = decoded.as_ref().map_or(0, |p| p.bytes());
    if cache.bytes + bytes > MAX_CACHE_BYTES || cache.pictures.len() >= 256 {
        cache.pictures.clear();
        cache.bytes = 0;
    }
    if cache.pictures.insert(key, decoded.clone()).is_none() {
        cache.bytes += bytes;
    }
    decoded
}

fn decode(asset: &Asset, version: String) -> anyhow::Result<Picture> {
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
    Ok(Picture { levels, version })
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
