use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;

use crate::{Bytes, answer, slice};

/// The outlines of a non-zero fill without overlaps, by i_overlay's `simplify_shape`. `points` are x and y after each
/// other and `counts` how many points each outline has. The answer is a list of shapes, each a list of outlines with the
/// outer one first, each a list of points: every list is its length and then its items, all in 32 bits,
/// the lowest byte first.
///
/// # Safety
/// `points` points to `points_len` numbers and `counts` to `counts_len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_simplify_shape(
    points: *const f32,
    points_len: usize,
    counts: *const u32,
    counts_len: usize,
) -> *mut Bytes {
    answer(|| {
        let mut points = unsafe { slice(points, points_len) }.as_chunks::<2>().0;
        let mut outlines: Vec<Vec<[f32; 2]>> = Vec::with_capacity(counts_len);
        for count in unsafe { slice(counts, counts_len) } {
            let (outline, rest) = points.split_at(*count as usize);
            outlines.push(outline.to_vec());
            points = rest;
        }
        let shapes = outlines.simplify_shape(FillRule::NonZero);
        let mut out = Vec::new();
        let mut put = |word: u32| out.extend(word.to_le_bytes());
        put(shapes.len() as u32);
        for shape in &shapes {
            put(shape.len() as u32);
            for outline in shape {
                put(outline.len() as u32);
                outline.iter().flatten().for_each(|v| put(v.to_bits()));
            }
        }
        out
    })
}
