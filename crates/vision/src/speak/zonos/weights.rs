//! The weights of a GGUF file as they lie in it, in 4, 8, 16 or 32 bits, and their product with a vector. Those in 4 and
//! 8 bits are never expanded, so a model takes about the memory of its file; the vector is rounded to 8 bits for them,
//! as in ggml, whose format it is, since processors multiply small whole numbers many times as fast.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use candle_core::quantized::{GgmlDType, gguf_file};
use rayon::prelude::*;

/// Values in a block of quantised weights, which share a scale in 16 bits before them.
const BLOCK: usize = 32;
/// A product smaller than this many values is not worth other cores.
const WORTH_CORES: usize = 1 << 18;

pub struct Gguf {
    file: BufReader<File>,
    content: gguf_file::Content,
}

impl Gguf {
    /// Opens the file of a model of this `architecture`.
    pub fn open(path: &Path, architecture: &str) -> Result<Self> {
        let mut file = BufReader::new(File::open(path).with_context(|| format!("Opening {}", path.display()))?);
        let content = gguf_file::Content::read(&mut file).with_context(|| format!("{} is damaged", path.display()))?;
        let found = content.metadata.get("general.architecture").and_then(|v| v.to_string().ok());
        ensure!(found.is_some_and(|a| a == architecture), "{} is not a {architecture} model", path.display());
        Ok(Self { file, content })
    }

    pub fn text(&self, key: &str) -> Result<&str> {
        let value = self.content.metadata.get(key).with_context(|| format!("The voice model lacks {key}"))?;
        Ok(value.to_string()?)
    }

    pub fn has(&self, name: &str) -> bool {
        self.content.tensor_infos.contains_key(name)
    }

    pub fn weights(&mut self, name: &str) -> Result<Weights> {
        let info = self.content.tensor_infos.get(name).with_context(|| format!("The voice model lacks {name}"))?;
        let dims = info.shape.dims();
        let cols = *dims.last().unwrap_or(&1);
        let rows = dims.iter().rev().skip(1).product();
        let (kind, row) = match info.ggml_dtype {
            GgmlDType::F32 => (Kind::F32, cols * 4),
            GgmlDType::F16 => (Kind::F16, cols * 2),
            GgmlDType::Q8_0 => (Kind::Q8, cols / BLOCK * (2 + BLOCK)),
            GgmlDType::Q4_0 => (Kind::Q4, cols / BLOCK * (2 + BLOCK / 2)),
            other => bail!("The voice model keeps {name} as {other:?}"),
        };
        let mut data = vec![0; rows * row];
        self.file.seek(SeekFrom::Start(self.content.tensor_data_offset + info.offset))?;
        self.file.read_exact(&mut data).with_context(|| format!("Reading {name} of the voice model"))?;
        Ok(Weights { data, kind, row, rows, cols })
    }

    /// Small weights and those every step reads whole, expanded.
    pub fn values(&mut self, name: &str) -> Result<Vec<f32>> {
        let weights = self.weights(name)?;
        let mut values = vec![0.0; weights.rows * weights.cols];
        values.par_chunks_mut(weights.cols).enumerate().for_each(|(row, out)| weights.read(row, out));
        Ok(values)
    }
}

#[derive(Clone, Copy)]
enum Kind {
    F32,
    F16,
    Q8,
    Q4,
}

/// `rows` × `cols` values, a row after another.
pub struct Weights {
    data: Vec<u8>,
    kind: Kind,
    /// Bytes of a row.
    row: usize,
    pub rows: usize,
    pub cols: usize,
}

impl Weights {
    /// Row `row`, expanded.
    pub fn read(&self, row: usize, out: &mut [f32]) {
        let bytes = &self.data[row * self.row..][..self.row];
        match self.kind {
            Kind::F32 => bytes.as_chunks::<4>().0.iter().zip(out).for_each(|(b, o)| *o = f32::from_le_bytes(*b)),
            Kind::F16 => bytes.as_chunks::<2>().0.iter().zip(out).for_each(|(b, o)| *o = half(*b)),
            Kind::Q8 | Kind::Q4 => unreachable!("quantised weights are only multiplied"),
        }
    }

    /// The same weights in 32 bits, faster to multiply.
    pub fn expanded(self) -> Self {
        let mut data = vec![0; self.rows * self.cols * 4];
        data.par_chunks_mut(self.cols * 4).enumerate().for_each_init(
            || vec![0.0; self.cols],
            |values, (row, out)| {
                self.read(row, values);
                out.as_chunks_mut::<4>().0.iter_mut().zip(values).for_each(|(o, v)| *o = v.to_le_bytes());
            },
        );
        Self { data, kind: Kind::F32, row: self.cols * 4, rows: self.rows, cols: self.cols }
    }

    /// Rows `from..from + out.len()` times `x`.
    pub fn times(&self, from: usize, x: &[f32], out: &mut [f32]) {
        assert_eq!(x.len(), self.cols);
        let rows = &self.data[from * self.row..][..out.len() * self.row];
        let small = if matches!(self.kind, Kind::Q8 | Kind::Q4) { rounded(x) } else { Vec::new() };
        let product = |row: &[u8]| match self.kind {
            Kind::F32 => dot_f32(row, x),
            Kind::F16 => dot_f16(row, x),
            Kind::Q8 => dot_q8(row, &small),
            Kind::Q4 => dot_q4(row, &small),
        };
        if out.len() * self.cols < WORTH_CORES {
            rows.chunks_exact(self.row).zip(out).for_each(|(row, o)| *o = product(row));
        } else {
            let share = out.len().div_ceil(rayon::current_num_threads()).max(8);
            rows.par_chunks(self.row * share).zip(out.par_chunks_mut(share)).for_each(|(rows, out)| {
                rows.chunks_exact(self.row).zip(out).for_each(|(row, o)| *o = product(row));
            });
        }
    }

    pub fn product(&self, x: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0; self.rows];
        self.times(0, x, &mut out);
        out
    }
}

/// A value of 16 bits.
#[inline(always)]
fn half(bytes: [u8; 2]) -> f32 {
    let bits = u32::from(u16::from_le_bytes(bytes));
    let sign = (bits & 0x8000) << 16;
    // The exponent is moved by a product, which also makes numbers too small for one right.
    let size = f32::from_bits((bits & 0x7fff) << 13) * f32::from_bits((127 + 112) << 23);
    f32::from_bits(sign | size.to_bits())
}

/// Defines a function that runs with AVX2 where the processor has it; elsewhere the compiler's usual instructions do.
macro_rules! fastest {
    ($(#[$doc:meta])* $visibility:vis fn $name:ident($($arg:ident: $kind:ty),*) $(-> $out:ty)? $body:block) => {
        $(#[$doc])*
        #[inline]
        $visibility fn $name($($arg: $kind),*) $(-> $out)? {
            #[inline(always)]
            fn plain($($arg: $kind),*) $(-> $out)? $body
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2,fma,f16c")]
                fn wide($($arg: $kind),*) $(-> $out)? {
                    plain($($arg),*)
                }
                if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") {
                    // SAFETY: the processor has the instructions `wide` is compiled for.
                    return unsafe { wide($($arg),*) };
                }
            }
            plain($($arg),*)
        }
    };
}

const LANES: usize = 16;

fastest! {
    fn dot_f32(row: &[u8], x: &[f32]) -> f32 {
        let mut sum = [0f32; LANES];
        for (row, x) in row.as_chunks::<{ LANES * 4 }>().0.iter().zip(x.as_chunks::<LANES>().0) {
            for i in 0..LANES {
                sum[i] += f32::from_le_bytes([row[i * 4], row[i * 4 + 1], row[i * 4 + 2], row[i * 4 + 3]]) * x[i];
            }
        }
        let done = x.len() / LANES * LANES;
        let rest: f32 = row[done * 4..].as_chunks::<4>().0.iter().zip(&x[done..]).map(|(b, x)| f32::from_le_bytes(*b) * x).sum();
        sum.iter().sum::<f32>() + rest
    }
}

fastest! {
    fn dot_f16(row: &[u8], x: &[f32]) -> f32 {
        let mut sum = [0f32; LANES];
        for (row, x) in row.as_chunks::<{ LANES * 2 }>().0.iter().zip(x.as_chunks::<LANES>().0) {
            for i in 0..LANES {
                sum[i] += half([row[i * 2], row[i * 2 + 1]]) * x[i];
            }
        }
        let done = x.len() / LANES * LANES;
        let rest: f32 = row[done * 2..].as_chunks::<2>().0.iter().zip(&x[done..]).map(|(b, x)| half(*b) * x).sum();
        sum.iter().sum::<f32>() + rest
    }
}

/// A block of a vector in whole numbers, and what one of them stands for.
struct Rounded {
    step: f32,
    values: [i8; BLOCK],
}

fn rounded(x: &[f32]) -> Vec<Rounded> {
    let block = |x: &[f32; BLOCK]| {
        let step = x.iter().fold(0f32, |most, x| most.max(x.abs())) / 127.0;
        let turn = if step > 0.0 { 1.0 / step } else { 0.0 };
        Rounded { step, values: x.map(|x| (x * turn).round() as i8) }
    };
    x.as_chunks::<BLOCK>().0.iter().map(block).collect()
}

fastest! {
    fn dot_q8(row: &[u8], x: &[Rounded]) -> f32 {
        let mut sum = 0.0;
        for (block, x) in row.as_chunks::<{ 2 + BLOCK }>().0.iter().zip(x) {
            let mut part = 0i32;
            for i in 0..BLOCK {
                part += i32::from(i16::from(block[2 + i] as i8) * i16::from(x.values[i]));
            }
            sum += half([block[0], block[1]]) * x.step * part as f32;
        }
        sum
    }
}

fastest! {
    fn dot_q4(row: &[u8], x: &[Rounded]) -> f32 {
        const HALF: usize = BLOCK / 2;
        let mut sum = 0.0;
        for (block, x) in row.as_chunks::<{ 2 + HALF }>().0.iter().zip(x) {
            // The first half of the values lies in the low four bits, the second in the high ones.
            let (first, second) = x.values.split_at(HALF);
            let mut part = 0i32;
            for i in 0..HALF {
                let (low, high) = ((block[2 + i] & 15) as i8 - 8, (block[2 + i] >> 4) as i8 - 8);
                part += i32::from(i16::from(low) * i16::from(first[i]) + i16::from(high) * i16::from(second[i]));
            }
            sum += half([block[0], block[1]]) * x.step * part as f32;
        }
        sum
    }
}

fastest! {
    pub fn dot(a: &[f32], b: &[f32]) -> f32 {
        let mut sum = [0f32; LANES];
        for (a, b) in a.as_chunks::<LANES>().0.iter().zip(b.as_chunks::<LANES>().0) {
            for i in 0..LANES {
                sum[i] += a[i] * b[i];
            }
        }
        let done = a.len() / LANES * LANES;
        sum.iter().sum::<f32>() + a[done..].iter().zip(&b[done..]).map(|(a, b)| a * b).sum::<f32>()
    }
}

fastest! {
    /// Adds `scale` × `x` to `out`.
    pub fn add_scaled(out: &mut [f32], x: &[f32], scale: f32) {
        out.iter_mut().zip(x).for_each(|(o, x)| *o += scale * x);
    }
}
