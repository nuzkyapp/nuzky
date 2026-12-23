//! Matrix products and norms over rows of values, for the networks that see a whole recording at once. The weights are
//! read as each is needed, so a network takes little memory beside its own results.

use anyhow::Result;
use gemm::Parallelism;
use rayon::prelude::*;

use super::weights::Gguf;

pub struct Layers(pub Gguf);

impl Layers {
    /// `x`, rows of `inputs`, times the weights `name`.
    pub fn product(&mut self, x: &[f32], inputs: usize, name: &str) -> Result<Vec<f32>> {
        let weights = self.0.values(name)?;
        let outputs = weights.len() / inputs;
        let mut out = vec![0.0; x.len() / inputs * outputs];
        multiply(&mut out, (x, inputs), (&weights, inputs, outputs), Parallelism::Rayon(0));
        Ok(out)
    }

    pub fn linear(&mut self, x: &[f32], inputs: usize, name: &str) -> Result<Vec<f32>> {
        let mut out = self.product(x, inputs, &format!("{name}.weight"))?;
        let bias = self.0.values(&format!("{name}.bias"))?;
        out.par_chunks_exact_mut(bias.len()).for_each(|row| row.iter_mut().zip(&bias).for_each(|(x, b)| *x += b));
        Ok(out)
    }

    /// Layer norm.
    pub fn normalize(&mut self, x: &mut [f32], channels: usize, name: &str, eps: f32) -> Result<()> {
        let weight = self.0.values(&format!("{name}.weight"))?;
        let bias = self.0.values(&format!("{name}.bias"))?;
        x.par_chunks_exact_mut(channels).for_each(|row| {
            let mean = row.iter().sum::<f32>() / channels as f32;
            let spread = row.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / channels as f32;
            let scale = 1.0 / (spread + eps).sqrt();
            row.iter_mut().zip(weight.iter().zip(&bias)).for_each(|(x, (w, b))| *x = (*x - mean) * scale * w + b);
        });
        Ok(())
    }
}

/// `out` = `x` × the transpose of `weights`, which are `outputs` rows of `inputs`.
pub fn multiply(out: &mut [f32], x: (&[f32], usize), weights: (&[f32], usize, usize), cores: Parallelism) {
    let ((x, cols), (w, inputs, outputs)) = (x, weights);
    assert!(cols == inputs && w.len() == inputs * outputs && out.len() == x.len() / cols * outputs);
    product(out, (x, cols), (w, outputs), true, cores);
}

/// `out` = `x` × `y`, whose rows have `width` values.
pub fn multiply_rows(out: &mut [f32], x: (&[f32], usize), y: (&[f32], usize), cores: Parallelism) {
    let ((x, cols), (y, width)) = (x, y);
    assert!(y.len() == cols * width && out.len() == x.len() / cols * width);
    product(out, (x, cols), (y, width), false, cores);
}

/// `out` = `x` × `y`, whose `width` columns lie one after another when it is `turned`, else its rows do.
fn product(out: &mut [f32], (x, cols): (&[f32], usize), (y, width): (&[f32], usize), turned: bool, cores: Parallelism) {
    let rows = x.len() / cols;
    // SAFETY: the callers checked that `x` is rows × cols, `y` cols × width and `out` rows × width, and nothing else
    // refers to `out`.
    #[cfg(not(target_os = "macos"))]
    unsafe {
        let (across, down) = if turned { (cols as isize, 1) } else { (1, width as isize) };
        gemm::gemm(
            rows,
            width,
            cols,
            out.as_mut_ptr(),
            1,
            width as isize,
            false,
            x.as_ptr(),
            1,
            cols as isize,
            y.as_ptr(),
            across,
            down,
            0.0,
            1.0,
            false,
            false,
            false,
            cores,
        );
    }
    // Apple's own library is several times as fast there, as only it reaches the matrix unit of the processor. It takes
    // the cores it needs itself.
    #[cfg(target_os = "macos")]
    {
        let _ = cores;
        const ROW_AFTER_ROW: i32 = 101;
        const AS_IT_IS: i32 = 111;
        const TURNED: i32 = 112;
        let (turn, step) = if turned { (TURNED, cols) } else { (AS_IT_IS, width) };
        let [rows, cols, width, step] = [rows, cols, width, step].map(|n| n as i32);
        // SAFETY: as above.
        unsafe {
            cblas_sgemm(
                ROW_AFTER_ROW,
                AS_IT_IS,
                turn,
                rows,
                width,
                cols,
                1.0,
                x.as_ptr(),
                cols,
                y.as_ptr(),
                step,
                0.0,
                out.as_mut_ptr(),
                width,
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn cblas_sgemm(
        order: i32,
        turn_a: i32,
        turn_b: i32,
        rows: i32,
        width: i32,
        cols: i32,
        alpha: f32,
        a: *const f32,
        step_a: i32,
        b: *const f32,
        step_b: i32,
        beta: f32,
        c: *mut f32,
        step_c: i32,
    );
}

/// x/2 · (1 + erf(x/√2)), the error function after Abramowitz and Stegun 7.1.26.
pub fn gelu(x: f32) -> f32 {
    let z = x * std::f32::consts::FRAC_1_SQRT_2;
    let u = 1.0 / (1.0 + 0.327_591_1 * z.abs());
    let sum = ((((1.061_405_4 * u - 1.453_152) * u + 1.421_413_7) * u - 0.284_496_74) * u + 0.254_829_6) * u;
    let erf = (1.0 - sum * (-z * z).exp()).copysign(z);
    0.5 * x * (1.0 + erf)
}
