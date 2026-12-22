//! Text of motion graphics: laid out with the bundled fonts only, so it wraps the same on every computer, and drawn
//! from the same glyph coverage as captions, emoji included.

use std::collections::HashMap;

use cosmic_text::{
    Align, Attrs, Buffer, Family, FeatureTag, FontFeatures, FontSystem, LayoutGlyph, LineIter, Metrics, Shaping,
    SwashCache, SwashContent, Weight, Wrap,
};
use tiny_skia::{IntSize, Pixmap};

use super::ink::Block;

pub struct Fonts {
    pub fs: FontSystem,
    pub swash: SwashCache,
    pub families: Vec<String>,
    weights: HashMap<String, Vec<(u16, u16)>>,
}

impl Fonts {
    pub fn bundled() -> Fonts {
        let fs = crate::text::bundled_font_system();
        let families = crate::text::BUNDLED_FONT_FAMILIES.iter().map(|f| (*f).to_owned()).collect();
        Fonts { fs, swash: SwashCache::new(), families, weights: HashMap::new() }
    }

    /// The weight `family` draws `wanted` in: the nearest one it has, as captions do.
    fn weight(&mut self, family: &str, wanted: u16) -> Weight {
        let db = self.fs.db();
        let ranges = self.weights.entry(family.to_owned()).or_insert_with(|| crate::text::weight_ranges(db, family));
        crate::text::nearest_weight(ranges, wanted)
    }
}

#[derive(Clone, Debug)]
pub struct Run {
    pub text: String,
    pub color: [f32; 4],
    pub weight: u16,
}

#[derive(Clone, Debug)]
pub struct TextStyle {
    pub family: String,
    pub size: f32,
    pub min_size: f32,
    pub max_lines: usize,
    pub tracking: f32,
    pub line_height: f32,
    pub align: f32,
    pub tnum: bool,
    pub balance: bool,
    /// Ends in an ellipsis when it does not fit at `min_size`; without it, it keeps every character and runs wider.
    pub ellipsis: bool,
}

#[derive(Clone, Debug)]
pub struct G {
    pub glyph: LayoutGlyph,
    pub dx: f32,
    pub baseline: f32,
}

pub struct TextLayout {
    pub runs: Vec<Run>,
    pub size: f32,
    pub w: f32,
    pub h: f32,
    pub cap: f32,
    pub glyphs: Vec<G>,
    pub words: Vec<[f32; 4]>,
    pub word_line: Vec<usize>,
    pub baselines: Vec<f32>,
    pub span_box: Vec<Option<[f32; 4]>>,
    /// The text did not fit its lines at its role's smallest size and ends in an ellipsis.
    pub cut: bool,
}

/// The most a text may be laid out again while it is fitted, so a pathological one cannot stall a frame.
const MAX_FIT_TRIES: usize = 400;

fn shape(fonts: &mut Fonts, runs: &[Run], st: &TextStyle, size: f32, wrap: Option<f32>) -> Buffer {
    let mut buf = Buffer::new(&mut fonts.fs, Metrics::new(size, size * st.line_height));
    buf.set_wrap(if wrap.is_some() { Wrap::Word } else { Wrap::None });
    buf.set_size(wrap, None);
    let mut feats = FontFeatures::new();
    if st.tnum {
        feats.enable(FeatureTag::new(b"tnum"));
    }
    let base = Attrs::new().family(Family::Name(&st.family)).letter_spacing(st.tracking).font_features(feats);
    let spans: Vec<(&str, Attrs)> = runs
        .iter()
        .enumerate()
        .map(|(i, r)| (r.text.as_str(), base.clone().weight(fonts.weight(&st.family, r.weight)).metadata(i)))
        .collect();
    buf.set_rich_text(spans, &base, Shaping::Advanced, Some(Align::Left));
    buf.shape_until_scroll(&mut fonts.fs, false);
    buf
}

fn measure(buf: &Buffer, st: &TextStyle, size: f32) -> (f32, usize) {
    let mut w: f32 = 0.0;
    let mut n = 0;
    for run in buf.layout_runs() {
        w = w.max(run.line_w - st.tracking.max(0.0) * size);
        n += 1;
    }
    (w, n.max(1))
}

fn cap_height(fonts: &mut Fonts, buf: &Buffer) -> f32 {
    for run in buf.layout_runs() {
        for g in run.glyphs {
            if let Some(font) = fonts.fs.get_font(g.font_id, g.font_weight) {
                let m = font.as_swash().metrics(&[]);
                if m.cap_height > 0.0 && m.units_per_em > 0 {
                    return m.cap_height / m.units_per_em as f32;
                }
            }
        }
    }
    0.72
}

fn joined(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

fn truncate(runs: &[Run], bytes: usize) -> Vec<Run> {
    let mut out = Vec::new();
    let mut left = bytes;
    for r in runs {
        if left == 0 {
            break;
        }
        let mut take = r.text.len().min(left);
        while !r.text.is_char_boundary(take) {
            take -= 1;
        }
        out.push(Run { text: r.text[..take].to_string(), ..r.clone() });
        left -= take;
    }
    out
}

fn with_ellipsis(runs: &[Run]) -> Vec<Run> {
    let mut out = runs.to_vec();
    while let Some(last) = out.last_mut() {
        last.text = last.text.trim_end_matches(|c: char| c.is_whitespace() || ",.;:-–—".contains(c)).to_string();
        if last.text.is_empty() && out.len() > 1 {
            out.pop();
        } else {
            break;
        }
    }
    if let Some(last) = out.last_mut() {
        last.text.push('…');
    }
    out
}

/// Lays text out in `avail` u: it keeps its size and wraps up to `max_lines`, then shrinks toward `min_size`, then
/// ends in an ellipsis.
pub fn lay_out(fonts: &mut Fonts, runs: &[Run], st: &TextStyle, avail: f32, forced_w: Option<f32>) -> TextLayout {
    let avail = forced_w.unwrap_or(avail).max(st.min_size);
    let mut size = st.size;
    let mut runs = runs.to_vec();
    let mut cut = false;
    let buf;
    loop {
        let b = shape(fonts, &runs, st, size, Some(avail));
        let (w, n) = measure(&b, st, size);
        if n <= st.max_lines && w <= avail + 0.5 {
            buf = b;
            break;
        }
        if size <= st.min_size + 1e-3 && !st.ellipsis {
            buf = shape(fonts, &runs, st, size, None);
            break;
        }
        if size <= st.min_size + 1e-3 {
            let text = joined(&runs);
            let starts: Vec<usize> = LineIter::new(&text).map(|(r, _)| r.start).collect();
            let mut end = text.len();
            for (i, run) in b.layout_runs().enumerate() {
                if i + 1 == st.max_lines {
                    end = run
                        .glyphs
                        .iter()
                        .map(|g| starts.get(run.line_i).copied().unwrap_or(0) + g.end)
                        .max()
                        .unwrap_or(0);
                }
            }
            let mut keep = end.min(text.len());
            let mut tries = 0;
            loop {
                tries += 1;
                let cand = with_ellipsis(&truncate(&runs, keep));
                let b2 = shape(fonts, &cand, st, size, Some(avail));
                let (w2, n2) = measure(&b2, st, size);
                if (n2 <= st.max_lines && w2 <= avail + 0.5) || keep == 0 || tries > MAX_FIT_TRIES {
                    runs = cand;
                    cut = true;
                    buf = b2;
                    break;
                }
                keep -= 1;
                while keep > 0 && !text.is_char_boundary(keep) {
                    keep -= 1;
                }
            }
            break;
        }
        size = (size * 0.96).max(st.min_size);
    }
    let (w0, n0) = measure(&buf, st, size);
    let mut buf = buf;
    if n0 > 1 && st.balance && !cut {
        let (mut lo, mut hi) = (w0 * 0.4, avail);
        for _ in 0..12 {
            let mid = (lo + hi) / 2.0;
            let b = shape(fonts, &runs, st, size, Some(mid));
            let (w, n) = measure(&b, st, size);
            if n <= n0 && w <= mid + 0.5 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        buf = shape(fonts, &runs, st, size, Some(hi));
    }
    finish(fonts, buf, runs, st, size, forced_w, cut, avail)
}

#[allow(clippy::too_many_arguments)]
fn finish(
    fonts: &mut Fonts,
    buf: Buffer,
    runs: Vec<Run>,
    st: &TextStyle,
    size: f32,
    forced_w: Option<f32>,
    cut: bool,
    avail: f32,
) -> TextLayout {
    let cap = cap_height(fonts, &buf) * size;
    let text = joined(&runs);
    let starts: Vec<usize> = LineIter::new(&text).map(|(r, _)| r.start).collect();
    let mut word_ranges: Vec<(usize, usize)> = Vec::new();
    let mut in_word: Option<usize> = None;
    for (i, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = in_word.take() {
                word_ranges.push((s, i));
            }
        } else if in_word.is_none() {
            in_word = Some(i);
        }
    }
    if let Some(s) = in_word {
        word_ranges.push((s, text.len()));
    }
    let word_of = |b: usize| {
        word_ranges.iter().position(|&(s, e)| b >= s && b < e).unwrap_or(word_ranges.len().saturating_sub(1))
    };

    let lines: Vec<_> = buf.layout_runs().collect();
    let trail = st.tracking.max(0.0) * size;
    let content_w = lines.iter().map(|r| r.line_w - trail).fold(0.0f32, f32::max);
    let box_w = forced_w.unwrap_or(content_w).max(content_w.min(avail));
    let top = lines.first().map_or(0.0, |r| r.line_y) - cap;
    let mut glyphs = Vec::new();
    let mut words = vec![[f32::MAX, f32::MAX, f32::MIN, f32::MIN]; word_ranges.len().max(1)];
    let mut word_line = vec![0usize; words.len()];
    let mut span_box: Vec<Option<[f32; 4]>> = vec![None; runs.len()];
    let mut span_line: Vec<Option<usize>> = vec![None; runs.len()];
    let mut baselines = Vec::new();
    for (li, run) in lines.iter().enumerate() {
        let dx = (box_w - (run.line_w - trail)) * st.align;
        let baseline = run.line_y - top;
        baselines.push(baseline);
        for g in run.glyphs {
            let byte = starts.get(run.line_i).copied().unwrap_or(0) + g.start;
            let wi = word_of(byte);
            let x0 = g.x + dx;
            let x1 = x0 + g.w - if g.w > trail { trail } else { 0.0 };
            if !text[byte..].starts_with(char::is_whitespace) {
                let wl = words.len() - 1;
                let wb = &mut words[wi.min(wl)];
                wb[0] = wb[0].min(x0);
                wb[2] = wb[2].max(x1);
                wb[1] = baseline - cap;
                wb[3] = baseline;
                word_line[wi.min(wl)] = li;
                let si = g.metadata.min(runs.len().saturating_sub(1));
                if span_line[si].is_none() || span_line[si] == Some(li) {
                    span_line[si] = Some(li);
                    let sb = span_box[si].get_or_insert([f32::MAX, baseline - cap, f32::MIN, baseline]);
                    sb[0] = sb[0].min(x0);
                    sb[2] = sb[2].max(x1);
                }
            }
            glyphs.push(G { glyph: g.clone(), dx, baseline });
        }
    }
    for w in &mut words {
        if w[0] == f32::MAX {
            *w = [0.0; 4];
        }
    }
    let h = baselines.last().copied().unwrap_or(cap);
    TextLayout { runs, size, w: box_w, h, cap, glyphs, words, word_line, baselines, span_box, cut }
}

#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    pub dy: f32,
    pub blur: f32,
    pub color: [f32; 4],
    /// The side of thick letters, drawn over the shadow.
    pub block: Option<Block>,
}

impl Shadow {
    /// How far past the letters it reaches, in u.
    pub fn reach(&self) -> f32 {
        (self.dy.abs() + self.blur * 1.5).max(self.block.map_or(0.0, |b| b.depth))
    }
}

pub struct TextRaster {
    pub pix: Pixmap,
    pub ox: f32,
    pub oy: f32,
    pub tiles: Vec<(i32, i32, Pixmap)>,
}

/// What a text's picture is cut into so its parts can move on their own.
#[derive(Clone, Copy, PartialEq)]
pub enum Tiles {
    Whole,
    Words,
    Lines,
    /// One line, cut close above and below its capitals.
    Digits,
}

/// The largest side of a text's picture in pixels, so text scaled up far cannot ask for gigabytes.
const MAX_RASTER_SIDE: usize = 8192;

fn box_blur(mask: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 {
        return;
    }
    let mut tmp = vec![0f32; w.max(h)];
    let n = (2 * r + 1) as f32;
    for _ in 0..3 {
        for y in 0..h {
            let row = &mut mask[y * w..y * w + w];
            let mut acc = 0f32;
            for x in 0..w + r {
                if x < w {
                    acc += row[x];
                }
                if x > 2 * r && x - 2 * r - 1 < w {
                    acc -= row[x - 2 * r - 1];
                }
                if x >= r && x - r < w {
                    tmp[x - r] = acc / n;
                }
            }
            row.copy_from_slice(&tmp[..w]);
        }
        for x in 0..w {
            let mut acc = 0f32;
            for y in 0..h + r {
                if y < h {
                    acc += mask[y * w + x];
                }
                if y > 2 * r && y - 2 * r - 1 < h {
                    acc -= mask[(y - 2 * r - 1) * w + x];
                }
                if y >= r && y - r < h {
                    tmp[y - r] = acc / n;
                }
            }
            for y in 0..h {
                mask[y * w + x] = tmp[y];
            }
        }
    }
}

/// Draws a layout at `scale` px per u into a premultiplied picture. It also cuts the picture into `tiles`, so the
/// words or lines can move on their own.
pub fn raster(fonts: &mut Fonts, tl: &TextLayout, scale: f32, shadow: Option<Shadow>, tiles: Tiles) -> TextRaster {
    let reach = shadow.map_or(0.0, |s| s.reach());
    let pad = ((tl.size * 0.6 + reach) * scale).ceil();
    let w = ((tl.w * scale + 2.0 * pad).ceil() as usize).clamp(1, MAX_RASTER_SIDE);
    let h = ((tl.h * scale + 2.0 * pad).ceil() as usize).clamp(1, MAX_RASTER_SIDE);
    let nspan = tl.runs.len().max(1);
    let mut cov: Vec<Vec<u8>> = vec![Vec::new(); nspan];
    let mut colour: Vec<f32> = Vec::new();
    for g in &tl.glyphs {
        let phys = g.glyph.physical((pad + g.dx * scale, pad + g.baseline * scale), scale);
        let Some(img) = fonts.swash.get_image(&mut fonts.fs, phys.cache_key).clone() else { continue };
        let (left, top) = (img.placement.left, -img.placement.top);
        let (iw, ih) = (img.placement.width as i32, img.placement.height as i32);
        let si = g.glyph.metadata.min(nspan - 1);
        for yy in 0..ih {
            for xx in 0..iw {
                let px = phys.x + left + xx;
                let py = phys.y + top + yy;
                if px < 0 || py < 0 || px as usize >= w || py as usize >= h {
                    continue;
                }
                let i = py as usize * w + px as usize;
                match img.content {
                    SwashContent::Mask => {
                        let a = img.data[(yy * iw + xx) as usize];
                        if a > 0 {
                            let m = &mut cov[si];
                            if m.is_empty() {
                                m.resize(w * h, 0);
                            }
                            m[i] = m[i].max(a);
                        }
                    }
                    SwashContent::Color => {
                        let o = ((yy * iw + xx) * 4) as usize;
                        let a = img.data[o + 3] as f32 / 255.0;
                        if a > 0.0 {
                            if colour.is_empty() {
                                colour.resize(w * h * 4, 0.0);
                            }
                            for k in 0..3 {
                                colour[i * 4 + k] = img.data[o + k] as f32 / 255.0 * a + colour[i * 4 + k] * (1.0 - a);
                            }
                            colour[i * 4 + 3] = a + colour[i * 4 + 3] * (1.0 - a);
                        }
                    }
                    SwashContent::SubpixelMask => {}
                }
            }
        }
    }
    let mut out = vec![0f32; w * h * 4];
    let mut over = |i: usize, c: [f32; 4], cov: f32| {
        let a = c[3] * cov;
        if a <= 0.0 {
            return;
        }
        for k in 0..3 {
            out[i * 4 + k] = c[k] * a + out[i * 4 + k] * (1.0 - a);
        }
        out[i * 4 + 3] = a + out[i * 4 + 3] * (1.0 - a);
    };
    if let Some(s) = shadow.filter(|s| s.color[3] > 0.0) {
        let mut m = vec![0f32; w * h];
        let dy = (s.dy * scale).round() as i64;
        for c in cov.iter().filter(|c| !c.is_empty()) {
            for y in 0..h as i64 {
                let sy = y - dy;
                if sy < 0 || sy >= h as i64 {
                    continue;
                }
                for x in 0..w {
                    let v = c[sy as usize * w + x] as f32 / 255.0;
                    let d = &mut m[y as usize * w + x];
                    *d = d.max(v);
                }
            }
        }
        box_blur(&mut m, w, h, ((s.blur * scale) / 1.7).round() as usize);
        for (i, v) in m.iter().enumerate() {
            over(i, s.color, v.min(1.0));
        }
    }
    if let Some(b) = shadow.and_then(|s| s.block) {
        for (i, v) in block_side(&cov, w, h, b.depth * scale).into_iter().enumerate() {
            over(i, b.color, v as f32 / 255.0);
        }
    }
    for (si, c) in cov.iter().enumerate() {
        if c.is_empty() {
            continue;
        }
        let col = tl.runs.get(si).map_or([1.0; 4], |r| r.color);
        for (i, v) in c.iter().enumerate() {
            if *v > 0 {
                over(i, col, *v as f32 / 255.0);
            }
        }
    }
    if !colour.is_empty() {
        for i in 0..w * h {
            let a = colour[i * 4 + 3];
            if a > 0.0 {
                over(i, [colour[i * 4] / a, colour[i * 4 + 1] / a, colour[i * 4 + 2] / a, 1.0], a);
            }
        }
    }
    let data: Vec<u8> = out.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    let pix =
        Pixmap::from_vec(data, IntSize::from_wh(w as u32, h as u32).expect("non-zero size")).expect("sized to fit");
    let mut tr = TextRaster { pix, ox: pad, oy: pad, tiles: Vec::new() };
    match tiles {
        Tiles::Whole => {}
        Tiles::Words => tr.tiles = word_tiles(tl, &tr, scale, w as i32, h as i32),
        Tiles::Lines => tr.tiles = line_tiles(tl, &tr, scale, w, h as i32),
        Tiles::Digits => {
            let room = tl.cap * DIGIT_ROOM;
            let y0 = (((pad - room * scale).round()).max(0.0) as usize).min(h);
            let under = shadow.and_then(|s| s.block).map_or(0.0, |b| Block::lean(b.depth).1);
            let y1 = ((pad + (tl.cap + room + under) * scale).round() as usize).clamp(y0, h);
            let window = tiny_skia::IntRect::from_xywh(0, y0 as i32, w as u32, (y1 - y0) as u32);
            tr.tiles.extend(window.and_then(|r| tr.pix.clone_rect(r)).map(|tile| (0, y0 as i32, tile)));
        }
    }
    tr
}

/// The letters' coverage smeared from their place to the far end of a block `depth` pixels deep.
fn block_side(cov: &[Vec<u8>], w: usize, h: usize, depth: f32) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for c in cov.iter().filter(|c| !c.is_empty()) {
        for (o, v) in out.iter_mut().zip(c) {
            *o = (*o).max(*v);
        }
    }
    let letters = out.clone();
    let mut last = (0, 0);
    for i in 1..=depth.ceil().max(1.0) as usize {
        let (x, y) = Block::lean(depth.min(i as f32));
        let (dx, dy) = (x.round() as usize, y.round() as usize);
        if (dx, dy) == last {
            continue;
        }
        last = (dx, dy);
        for row in dy..h {
            let (to, from) = (row * w, (row - dy) * w);
            for (o, v) in out[to + dx.min(w)..to + w].iter_mut().zip(&letters[from..from + w]) {
                *o = (*o).max(*v);
            }
        }
    }
    out
}

/// Room above and below a turning digit in its window, in heights of the digit.
const DIGIT_ROOM: f32 = 0.09;
/// How far below a baseline a line's own edge is, in its size: under the descenders.
const LINE_EDGE: f32 = 0.26;

/// Each line from its accents to just under its descenders, the window it comes in through.
fn line_tiles(tl: &TextLayout, tr: &TextRaster, s: f32, w: usize, h: i32) -> Vec<(i32, i32, Pixmap)> {
    tl.baselines
        .iter()
        .enumerate()
        .map(|(i, baseline)| {
            let under = |b: f32| (tr.oy + (b + tl.size * LINE_EDGE) * s).round() as i32;
            let top = i.checked_sub(1).map_or(0, |j| under(tl.baselines[j]).min(under(*baseline)));
            let (y0, y1) = (top.clamp(0, h), under(*baseline).clamp(0, h));
            tiny_skia::IntRect::from_xywh(0, y0, w as u32, (y1 - y0).max(0) as u32)
                .and_then(|rect| tr.pix.clone_rect(rect))
                .map_or_else(|| (0, 0, Pixmap::new(1, 1).expect("one pixel")), |tile| (0, y0, tile))
        })
        .collect()
}

fn word_tiles(tl: &TextLayout, tr: &TextRaster, s: f32, w: i32, h: i32) -> Vec<(i32, i32, Pixmap)> {
    let n = tl.words.len();
    let mut out = Vec::with_capacity(n);
    let line_bounds = |li: usize| -> (i32, i32) {
        let top = if li == 0 {
            0
        } else {
            let a = tl.baselines[li - 1];
            let b = tl.baselines[li] - tl.cap;
            (tr.oy + (a + tl.size * 0.25).min(b) * s).round() as i32
        };
        let bottom = if li + 1 >= tl.baselines.len() {
            h
        } else {
            let a = tl.baselines[li];
            let b = tl.baselines[li + 1] - tl.cap;
            (tr.oy + (a + tl.size * 0.25).min(b) * s).round() as i32
        };
        (top, bottom)
    };
    for i in 0..n {
        let li = tl.word_line[i];
        let (y0, y1) = line_bounds(li);
        let prev = (0..i).rev().find(|&j| tl.word_line[j] == li);
        let next = (i + 1..n).find(|&j| tl.word_line[j] == li);
        let x0 = prev.map_or(0, |j| (tr.ox + (tl.words[j][2] + tl.words[i][0]) / 2.0 * s).round() as i32);
        let x1 = next.map_or(w, |j| (tr.ox + (tl.words[i][2] + tl.words[j][0]) / 2.0 * s).round() as i32);
        let (x0, x1, y0, y1) = (x0.clamp(0, w), x1.clamp(0, w), y0.clamp(0, h), y1.clamp(0, h));
        let tile = tiny_skia::IntRect::from_xywh(x0, y0, (x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32)
            .and_then(|rect| tr.pix.clone_rect(rect));
        match tile {
            Some(tile) => out.push((x0, y0, tile)),
            None => out.push((0, 0, Pixmap::new(1, 1).expect("one pixel"))),
        }
    }
    out
}
