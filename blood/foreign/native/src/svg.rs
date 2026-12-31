use std::panic::{AssertUnwindSafe, catch_unwind};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Error, ImageHrefResolver, Options, Tree};
use xmlparser::{ElementEnd, EntityDefinition, Token, Tokenizer};

use crate::{Bytes, said, slice, with_stack};

/// usvg refuses SVG elements nested deeper than 1024 itself, but only once all of the text is parsed.
const DEEPEST: usize = 4096;
/// How deep one entity may stand in another for usvg's parser.
const ENTITIES: usize = 10;
const STACK: usize = 128 << 20;

/// A picture, or why it cannot be read.
pub struct Svg(Result<Tree, Bytes>);

fn is_too_deep(svg: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(svg) else { return false };
    let opened = |text: &str| text.matches('<').count();
    let (mut depth, mut deepest, mut read) = (0usize, 0, 0);
    for token in Tokenizer::from(text) {
        match token {
            Ok(Token::ElementEnd { end: ElementEnd::Open, .. }) => depth += 1,
            Ok(Token::ElementEnd { end: ElementEnd::Close(..), .. }) => depth = depth.saturating_sub(1),
            Ok(Token::EntityDeclaration { definition: EntityDefinition::EntityValue(value), .. }) => {
                deepest += opened(value.as_str()) * ENTITIES;
            }
            Err(_) => {
                depth += opened(&text[read..]);
                deepest = deepest.max(depth);
                break;
            }
            _ => {}
        }
        deepest = deepest.max(depth);
        read = token.map_or(read, |token| token.span().end());
    }
    deepest > DEEPEST
}

fn read(svg: &[u8]) -> Result<Tree, Bytes> {
    let data = ImageHrefResolver::default_data_resolver();
    let options = Options {
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(
                move |kind, bytes, options| {
                    if is_too_deep(&bytes) { None } else { data(kind, bytes, options) }
                },
            ),
            // The default resolver reads the local files an `<image href>` names.
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let parsed = || if is_too_deep(svg) { Err(Error::ElementsLimitReached) } else { Tree::from_data(svg, &options) };
    match catch_unwind(AssertUnwindSafe(|| with_stack(STACK, parsed))) {
        Ok(Ok(tree)) => Ok(tree),
        Ok(Err(e)) => Err(Bytes::new(e.to_string().into_bytes())),
        Err(panic) => Err(Bytes { data: said(panic).into_bytes(), panicked: true }),
    }
}

/// Reads an SVG. It opens no file or address the picture names. Free it with `nzf_svg_free`.
///
/// # Safety
/// `svg` points to `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_svg_open(svg: *const u8, len: usize) -> *mut Svg {
    Box::into_raw(Box::new(Svg(read(unsafe { slice(svg, len) }))))
}

/// Why the picture cannot be read, null when it can. It belongs to the picture and is not freed.
///
/// # Safety
/// `svg` is a picture that was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_svg_error(svg: *const Svg) -> *const Bytes {
    unsafe { &*svg }.0.as_ref().err().map_or(std::ptr::null(), |e| e)
}

/// 0 when the picture cannot be read.
///
/// # Safety
/// `svg` is a picture that was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_svg_width(svg: *const Svg) -> f32 {
    unsafe { &*svg }.0.as_ref().map_or(0.0, |tree| tree.size().width())
}

/// 0 when the picture cannot be read.
///
/// # Safety
/// `svg` is a picture that was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_svg_height(svg: *const Svg) -> f32 {
    unsafe { &*svg }.0.as_ref().map_or(0.0, |tree| tree.size().height())
}

/// Draws the picture `scale` times its size into straight RGBA of `width` by `height`. 0 when it is drawn, 1 when no
/// picture has that size or `out` is not of `width * height * 4` bytes, 2 when the library failed.
///
/// # Safety
/// `svg` is a picture that was not freed and `out` points to `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_svg_draw(
    svg: *const Svg,
    scale: f32,
    width: u32,
    height: u32,
    out: *mut u8,
    len: usize,
) -> i32 {
    let Ok(tree) = &unsafe { &*svg }.0 else { return 1 };
    if len == 0 || width as usize * height as usize * 4 != len {
        return 1;
    }
    let out = unsafe { std::slice::from_raw_parts_mut(out, len) };
    let draw = || {
        let mut pixmap = Pixmap::new(width, height)?;
        resvg::render(tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        for (out, pixel) in out.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.pixels()) {
            let pixel = pixel.demultiply();
            *out = [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()];
        }
        Some(())
    };
    match catch_unwind(AssertUnwindSafe(|| with_stack(STACK, draw))) {
        Ok(Some(())) => 0,
        Ok(None) => 1,
        Err(_) => 2,
    }
}

/// # Safety
/// `svg` is a picture that was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_svg_free(svg: *mut Svg) {
    drop(unsafe { Box::from_raw(svg) });
}
