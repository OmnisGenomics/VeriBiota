//! Numerical spatial replay. The exact predicate API remains separate.
pub mod worker;
use anyhow::{bail, ensure, Result};
use serde::Deserialize;
use std::collections::BTreeMap as Map;
use std::{panic::catch_unwind, slice};

#[derive(Deserialize)]
#[serde(untagged)]
enum Values {
    Scalar(f64),
    Field(Vec<f64>),
}
impl Values {
    fn get(&self, i: usize, n: usize) -> Result<f64> {
        let v = match self {
            Self::Scalar(v) => *v,
            Self::Field(a) => {
                ensure!(a.len() == n, "field size");
                a[i]
            }
        };
        ensure!(v.is_finite(), "finite input");
        Ok(v)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    #[serde(default)]
    tile_planes: usize,
    #[serde(default)]
    workers: usize,
    #[serde(default)]
    backend: Backend,
    #[serde(default)]
    cache_reference: bool,
    version: u8,
    shape: [usize; 3],
    spacing: [f64; 3],
    endpoint: bool,
    labels: Vec<u8>,
    volumes: Map<String, u8>,
    interfaces: Map<String, [String; 2]>,
    species: Vec<Species>,
    parameters: Map<String, Values>,
    reactions: Vec<Reaction>,
    times: Vec<f64>,
    max_step: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Species {
    name: String,
    domain: String,
    initial: Values,
    diffusion: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reaction {
    domain: String,
    formula: String,
    changes: Map<String, i32>,
    reversible: bool,
}
#[derive(Clone, Copy)]
enum Op {
    Read(usize),
    Const(f64),
    Add,
    Sub,
    Mul,
    Div,
    Pow(i32),
}

struct Parser<'a> {
    s: &'a [u8],
    ops: Vec<Op>,
    names: Vec<String>,
}
impl Parser<'_> {
    fn peek(&mut self) -> u8 {
        while self.s.first().is_some_and(u8::is_ascii_whitespace) {
            self.s = &self.s[1..]
        }
        self.s.first().copied().unwrap_or(0)
    }
    fn expr(&mut self, min: u8, depth: usize) -> Result<()> {
        ensure!(depth < 32, "nesting");
        let c = self.peek();
        if c == b'(' {
            self.s = &self.s[1..];
            self.expr(0, depth + 1)?;
            ensure!(self.peek() == b')', "closing parenthesis");
            self.s = &self.s[1..];
        } else {
            ensure!(c.is_ascii_alphabetic() || c == b'_', "identifier");
            let n = self
                .s
                .iter()
                .take_while(|x| x.is_ascii_alphanumeric() || **x == b'_')
                .count();
            self.ops.push(Op::Read(self.names.len()));
            self.names
                .push(std::str::from_utf8(&self.s[..n])?.to_owned());
            self.s = &self.s[n..];
        }
        if self.peek() == b'^' {
            self.s = &self.s[1..];
            self.peek();
            let n = self.s.iter().take_while(|x| x.is_ascii_digit()).count();
            let p = std::str::from_utf8(&self.s[..n])?.parse()?;
            ensure!((1..=32).contains(&p), "power");
            self.ops.push(Op::Pow(p));
            self.s = &self.s[n..];
        }
        loop {
            let (prec, op) = match self.peek() {
                b'+' => (1, Op::Add),
                b'-' => (1, Op::Sub),
                b'*' => (2, Op::Mul),
                b'/' => (2, Op::Div),
                _ => break,
            };
            if prec < min {
                break;
            }
            self.s = &self.s[1..];
            self.expr(prec + 1, depth + 1)?;
            self.ops.push(op);
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct Face {
    a: usize,
    b: usize,
    axis: usize,
}
struct Law {
    // Consecutive sites sharing the same local expression and coefficients.
    span: usize,
    ops: Vec<Op>,
    outputs: Vec<(usize, f64)>,
    reversible: bool,
}
impl Law {
    fn apply(&self, site: usize, a: &[f64], b: &mut [f64]) -> Option<()> {
        let mut stack = [0.; 32];
        let mut n = 0;
        for op in &self.ops {
            match *op {
                Op::Read(i) => {
                    stack[n] = a[i + site];
                    n += 1;
                }
                Op::Const(v) => {
                    stack[n] = v;
                    n += 1;
                }
                Op::Pow(p) => stack[n - 1] = stack[n - 1].powi(p),
                _ => {
                    n -= 1;
                    let y = stack[n];
                    let x = stack[n - 1];
                    stack[n - 1] = match op {
                        Op::Add => x + y,
                        Op::Sub => x - y,
                        Op::Mul => x * y,
                        Op::Div => x / y,
                        _ => unreachable!(),
                    };
                }
            }
            if !stack[n - 1].is_finite() {
                return None;
            }
        }
        let v = stack[0];
        if !self.reversible && v < 0. {
            return None;
        }
        for &(i, c) in &self.outputs {
            b[i + site] += c * v
        }
        Some(())
    }
}
struct Grid {
    offset: usize,
    dims: [usize; 3],
    factor: f64,
}
// Dense endpoint grids with local first-order reactions. Collapse consecutive
// scalar laws only after checking every site's addresses and coefficients.
#[derive(PartialEq, Clone, Copy)]
struct Linear {
    src: usize,
    k: f64,
    reversible: bool,
    dst: usize,
    scale: f64,
}
#[derive(Clone, Copy, Deserialize, Default, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Backend {
    #[default]
    Auto,
    Portable,
    Avx2,
    Avx512,
}
impl Backend {
    fn resolve(self) -> Result<Self> {
        #[cfg(target_arch = "x86_64")]
        {
            if matches!(self, Self::Auto | Self::Avx512) && is_x86_feature_detected!("avx512f") {
                return Ok(Self::Avx512);
            }
            if matches!(self, Self::Auto | Self::Avx2) && is_x86_feature_detected!("avx2") {
                return Ok(Self::Avx2);
            }
        }
        ensure!(
            matches!(self, Self::Auto | Self::Portable),
            "unsupported backend"
        );
        Ok(Self::Portable)
    }
}
struct Dense {
    terms: Vec<Vec<Linear>>,
}
impl Dense {
    fn portable(&self, p: &Spatial, a: &[f64], b: &mut [f64], dt: f64) -> Option<()> {
        let mut invalid = false;
        for (grid, terms) in p.grids.iter().zip(&self.terms) {
            let [z, y, x] = grid.dims;
            let plane = x * y;
            let start = grid.offset;
            for k in 0..z {
                for j in 0..y {
                    let base = start + k * plane + j * x;
                    let row = |i: usize| &a[i..i + x];
                    let p = row(base);
                    let l = row(if j > 0 { base - x } else { base + x });
                    let r = row(if j + 1 < y { base + x } else { base - x });
                    let u = row(if k > 0 { base - plane } else { base + plane });
                    let v = row(if k + 1 < z {
                        base + plane
                    } else {
                        base - plane
                    });
                    let out = &mut b[base..base + x];
                    let lap = |i: usize, h: f64| {
                        grid.factor * (h + (l[i] + r[i]) + (u[i] + v[i]) - 6. * p[i])
                    };
                    // Pure diffusion can finish the Euler stage in the same pass.
                    // With reactions, retain contiguous passes for the rate arrays.
                    if terms.is_empty() {
                        let mut update = |i: usize, h: f64| {
                            let next = p[i] + dt * lap(i, h);
                            invalid |= !(next >= 0.) | (next > f64::MAX);
                            next
                        };
                        out[0] = update(0, p[1] + p[1]);
                        for i in 1..x - 1 {
                            out[i] = update(i, p[i - 1] + p[i + 1]);
                        }
                        out[x - 1] = update(x - 1, p[x - 2] + p[x - 2]);
                        continue;
                    }
                    out[0] = lap(0, p[1] + p[1]);
                    for i in 1..x - 1 {
                        out[i] = lap(i, p[i - 1] + p[i + 1])
                    }
                    out[x - 1] = lap(x - 1, p[x - 2] + p[x - 2]);
                }
            }
            if terms.is_empty() {
                continue;
            }
            let target = &mut b[start..start + z * plane];
            for t in terms {
                let src = &a[t.src..t.src + target.len()];
                for (d, &v) in target.iter_mut().zip(src) {
                    let rate = v * t.k;
                    invalid |= !t.reversible & (rate < 0.);
                    *d += rate * t.scale;
                }
            }
            for (d, &v) in target.iter_mut().zip(&a[start..]) {
                *d = v + dt * *d;
                invalid |= !d.is_finite() | (*d < 0.);
            }
        }
        (!invalid).then_some(())
    }
    fn compile(p: &Spatial) -> Option<Self> {
        if p.grids.is_empty() || p.grids.len() != p.lengths.len() || !p.edges.is_empty() {
            return None;
        }
        let n = p.lengths[0];
        if p.grids
            .iter()
            .enumerate()
            .any(|(i, g)| g.offset != i * n || g.dims != p.grids[0].dims)

        {
            return None;
        }
        let mut terms = vec![vec![]; p.grids.len()];
        let mut rest = p.laws.as_slice();
        while let Some(head) = rest.first() {
            // A shared law already guarantees identical offsets and coefficients.
            // Expanded fields still need a complete, uniform block.
            let len = if head.span == n { 1 } else { n };
            let block = rest.get(..len)?;
            if len > 1 && block.iter().any(|law| law.span != 1) {
                return None;
            }
            rest = &rest[len..];
            let parse = |law: &Law, i: usize| -> Option<Vec<Linear>> {
                let (src, k) = match law.ops.as_slice() {
                    [Op::Read(j), Op::Const(k), Op::Mul] | [Op::Const(k), Op::Read(j), Op::Mul]
                        if *j % n == i =>
                    {
                        (*j - i, *k)
                    }
                    _ => return None,
                };
                law.outputs
                    .iter()
                    .map(|&(j, scale)| {
                        if j % n != i {
                            return None;
                        }
                        Some(Linear {
                            src,
                            k,
                            reversible: law.reversible,
                            dst: j / n,
                            scale,
                        })
                    })
                    .collect()
            };
            let first = parse(&block[0], 0)?;
            for (i, law) in block.iter().enumerate().skip(1) {
                if parse(law, i)? != first {
                    return None;
                }
            }
            for t in first {
                terms[t.dst].push(t)
            }
        }
        Some(Self { terms })
    }
}
#[cfg(target_arch = "x86_64")]
impl Dense {
    // Each vector starts at column >=1. Only the rightmost neighbor can
    // exceed the row, and that lane reflects to the left neighbor.
    #[target_feature(enable = "avx512f")]
    unsafe fn slab(
        &self,
        p: &Spatial,
        a: &[f64],
        outputs: &mut [&mut [f64]],
        dt: f64,
        range: std::ops::Range<usize>,
        origin: usize,
    ) -> Option<()> {
        use std::arch::x86_64::*;
        let [z, y, x] = p.grids[0].dims;
        let plane = x * y;
        let time = _mm512_set1_pd(dt);
        let mut bad = 0u8;
        let mut invalid = false;
        for ((grid, terms), out) in p.grids.iter().zip(&self.terms).zip(outputs) {
            let factor = _mm512_set1_pd(grid.factor);
            for k in range.clone() {
                for j in 0..y {
                    let pos = k * plane + j * x;
                    let base = grid.offset + pos;
                    let dest = pos - origin * plane;
                    let dst = &mut out[dest..dest + x];
                    let l = if j == 0 { base + x } else { base - x };
                    let r = if j + 1 == y { base - x } else { base + x };
                    let u = if k == 0 { base + plane } else { base - plane };
                    let v = if k + 1 == z {
                        base - plane
                    } else {
                        base + plane
                    };
                    let mut i = 1;
                    while i + 8 <= x {
                        // The planner guarantees n contiguous entries per grid and checks
                        // the same-site offsets for every linear input before dispatch.
                        let load = |idx: usize| _mm512_loadu_pd(a.as_ptr().add(idx));
                        let center = load(base + i);
                        let left = load(base + i - 1);
                        let right = _mm512_mask_loadu_pd(
                            left,
                            if i + 8 == x { 0x7f } else { 0xff },
                            a.as_ptr().add(base + i + 1),
                        );
                        let h = _mm512_add_pd(left, right);
                        let s = _mm512_add_pd(
                            _mm512_add_pd(h, _mm512_add_pd(load(l + i), load(r + i))),
                            _mm512_add_pd(load(u + i), load(v + i)),
                        );
                        let mut d = _mm512_mul_pd(
                            factor,
                            _mm512_sub_pd(s, _mm512_mul_pd(_mm512_set1_pd(6.), center)),
                        );
                        for t in terms {
                            let rate = _mm512_mul_pd(load(t.src + pos + i), _mm512_set1_pd(t.k));
                            if !t.reversible {
                                bad |= _mm512_cmp_pd_mask::<_CMP_LT_OQ>(rate, _mm512_setzero_pd());
                            }
                            d = _mm512_add_pd(d, _mm512_mul_pd(_mm512_set1_pd(t.scale), rate));
                        }
                        let next = _mm512_add_pd(center, _mm512_mul_pd(time, d));
                        bad |= _mm512_cmp_pd_mask::<_CMP_NGE_UQ>(next, _mm512_setzero_pd())
                            | _mm512_cmp_pd_mask::<_CMP_GT_OQ>(next, _mm512_set1_pd(f64::MAX));
                        _mm512_storeu_pd(dst.as_mut_ptr().add(i), next);
                        i += 8;
                    }
                    for q in std::iter::once(0).chain(i..x) {
                        let h = a[base + if q == 0 { 1 } else { q - 1 }]
                            + a[base + if q + 1 == x { x - 2 } else { q + 1 }];
                        let mut d = grid.factor
                            * (h + (a[l + q] + a[r + q]) + (a[u + q] + a[v + q])
                                - 6. * a[base + q]);
                        for t in terms {
                            let rate = a[t.src + pos + q] * t.k;
                            invalid |= !t.reversible && rate < 0.;
                            d += t.scale * rate;
                        }
                        let next = a[base + q] + dt * d;
                        invalid |= !next.is_finite() || next < 0.;
                        dst[q] = next;
                    }
                }
            }
        }
        (bad == 0 && !invalid).then_some(())
    }
    #[target_feature(enable = "avx512f")]
    unsafe fn step(&self, p: &Spatial, a: &[f64], out: &mut [f64], dt: f64) -> Option<()> {
        let mut fields: Vec<_> = out.chunks_exact_mut(p.lengths[0]).collect();
        self.slab(p, a, &mut fields, dt, 0..p.grids[0].dims[0], 0)
    }

    // Every second-stage read has radius one. Recompute one first-stage
    // halo on each side, and write only the worker's disjoint core.
    fn tiled(
        &self,
        p: &Spatial,
        a: &[f64],
        out: &mut [f64],
        lanes: &mut Vec<Vec<f64>>,
        h: f64,
    ) -> Option<()> {
        let [z, y, x] = p.grids[0].dims;
        let planes = z.div_ceil(p.workers);
        let size = planes * x * y;
        let n = p.lengths[0];
        let groups = z.div_ceil(planes);
        lanes.resize_with(groups, Vec::new);
        let mut segments: Vec<Vec<&mut [f64]>> = (0..groups).map(|_| Vec::new()).collect();
        for field in out.chunks_exact_mut(n) {
            for (group, chunk) in segments.iter_mut().zip(field.chunks_mut(size)) {
                group.push(chunk);
            }
        }
        let work = |id: usize, tmp: &mut Vec<f64>, mut dst: Vec<&mut [f64]>| -> Option<()> {
            tmp.resize(a.len(), 0.);
            let lo = id * planes;
            let hi = (lo + planes).min(z);
            for start in (lo..hi).step_by(p.tile) {
                let stop = (start + p.tile).min(hi);
                let halo = start.saturating_sub(1)..(stop + 1).min(z);
                // Plan construction requires AVX-512F. Full input arrays
                // retain global coordinates, outputs have checked row slices.
                unsafe {
                    let mut scratch: Vec<_> = tmp.chunks_exact_mut(n).collect();
                    self.slab(p, a, &mut scratch, h, halo, 0)?;
                    self.slab(p, tmp, &mut dst, h, start..stop, lo)?;
                }
            }
            Some(())
        };
        if groups == 1 {
            return work(0, &mut lanes[0], segments.pop()?);
        }
        std::thread::scope(|scope| {
            let mut handles = vec![];
            for (i, (tmp, dst)) in lanes.iter_mut().zip(segments).enumerate() {
                let f = &work;
                handles.push(scope.spawn(move || f(i, tmp, dst)));
            }
            for h in handles {
                h.join().ok()??;
            }
            Some(())
        })
    }
    #[target_feature(enable = "avx2")]
    unsafe fn step256(&self, p: &Spatial, a: &[f64], out: &mut [f64], dt: f64) -> Option<()> {
        use std::arch::x86_64::*;
        let [z, y, x] = p.grids[0].dims;
        let plane = x * y;
        let time = _mm256_set1_pd(dt);
        let mut bad = 0i32;
        let mut invalid = false;
        for (grid, terms) in p.grids.iter().zip(&self.terms) {
            let factor = _mm256_set1_pd(grid.factor);
            for k in 0..z {
                for j in 0..y {
                    let pos = k * plane + j * x;
                    let base = grid.offset + pos;
                    let l = if j == 0 { base + x } else { base - x };
                    let r = if j + 1 == y { base - x } else { base + x };
                    let u = if k == 0 { base + plane } else { base - plane };
                    let v = if k + 1 == z {
                        base - plane
                    } else {
                        base + plane
                    };
                    let mut i = 1;
                    while i + 4 <= x {
                        // The planner guarantees n contiguous entries per grid and checks
                        // the same-site offsets for every linear input before dispatch.
                        let load = |idx: usize| _mm256_loadu_pd(a.as_ptr().add(idx));
                        let center = load(base + i);
                        let left = load(base + i - 1);
                        let right = if i + 4 == x {
                            // The last lane reflects to column x-2.
                            let ptr = a.as_ptr().add(base + i + 1);
                            let partial = _mm256_maskload_pd(ptr, _mm256_set_epi64x(0, -1, -1, -1));
                            _mm256_blend_pd::<8>(partial, left)
                        } else {
                            load(base + i + 1)
                        };
                        let h = _mm256_add_pd(left, right);
                        let s = _mm256_add_pd(
                            _mm256_add_pd(h, _mm256_add_pd(load(l + i), load(r + i))),
                            _mm256_add_pd(load(u + i), load(v + i)),
                        );
                        let mut d = _mm256_mul_pd(
                            factor,
                            _mm256_sub_pd(s, _mm256_mul_pd(_mm256_set1_pd(6.), center)),
                        );
                        for t in terms {
                            let rate = _mm256_mul_pd(load(t.src + pos + i), _mm256_set1_pd(t.k));
                            if !t.reversible {
                                bad |= _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_LT_OQ>(
                                    rate,
                                    _mm256_setzero_pd(),
                                ));
                            }
                            d = _mm256_add_pd(d, _mm256_mul_pd(_mm256_set1_pd(t.scale), rate));
                        }
                        let next = _mm256_add_pd(center, _mm256_mul_pd(time, d));
                        bad |= _mm256_movemask_pd(_mm256_or_pd(
                            _mm256_cmp_pd::<_CMP_NGE_UQ>(next, _mm256_setzero_pd()),
                            _mm256_cmp_pd::<_CMP_GT_OQ>(next, _mm256_set1_pd(f64::MAX)),
                        ));
                        _mm256_storeu_pd(out.as_mut_ptr().add(base + i), next);
                        i += 4;
                    }
                    for q in std::iter::once(0).chain(i..x) {
                        let h = a[base + if q == 0 { 1 } else { q - 1 }]
                            + a[base + if q + 1 == x { x - 2 } else { q + 1 }];
                        let mut d = grid.factor
                            * (h + (a[l + q] + a[r + q]) + (a[u + q] + a[v + q])
                                - 6. * a[base + q]);
                        for t in terms {
                            let rate = a[t.src + pos + q] * t.k;
                            invalid |= !t.reversible && rate < 0.;
                            d += t.scale * rate;
                        }
                        let next = a[base + q] + dt * d;
                        invalid |= !next.is_finite() || next < 0.;
                        out[base + q] = next;
                    }
                }
            }
        }
        (bad == 0 && !invalid).then_some(())
    }
}

#[derive(Default)]
struct Scratch {
    lanes: Vec<Vec<f64>>,
    state: Vec<f64>,
    tmp: Vec<f64>,
    end: Vec<f64>,
}
pub struct Spatial {
    tile: usize,
    workers: usize,
    backend: Backend,
    scratch: std::sync::Mutex<Scratch>,
    dense: Option<Dense>,
    reference: Option<Vec<f64>>,
    initial: Vec<f64>,
    lengths: Vec<usize>,
    inactive: Vec<usize>,
    steps: Vec<(usize, f64)>,
    grids: Vec<Grid>,
    edges: Vec<(usize, usize, f64, f64)>,
    laws: Vec<Law>,
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .enumerate()
            .all(|(i, c)| c == b'_' || c.is_ascii_alphabetic() || i > 0 && c.is_ascii_digit())
}
impl Spatial {
    fn build(m: Model) -> Result<Self> {
        let dim = m.shape;
        ensure!(
            m.version == 1 && dim.iter().all(|&x| (2..=129).contains(&x)),
            "shape or version"
        );
        let n = dim.iter().product::<usize>();
        let stride = [dim[1] * dim[2], dim[2], 1];
        ensure!(
            n == m.labels.len()
                && n <= 1_000_000
                && m.spacing.iter().all(|x| (1e-9..=1e9).contains(x)),
            "geometry"
        );
        ensure!(
            (2..=10001).contains(&m.times.len()) && m.times[0] == 0. && m.max_step > 0.,
            "clock"
        );
        ensure!(
            !m.species.is_empty()
                && m.species.len() <= 256
                && m.reactions.len() <= 256
                && m.interfaces.len() <= 64,
            "size"
        );
        let mut used = [false; 256];
        for &v in m.volumes.values() {
            ensure!(!used[v as usize], "duplicate label");
            used[v as usize] = true;
        }
        ensure!(m.labels.iter().all(|&v| used[v as usize]), "label");
        let width = |i: usize, d: usize| {
            let j = (i / stride[d]) % dim[d];
            if m.endpoint && (j == 0 || j + 1 == dim[d]) {
                0.5 * m.spacing[d]
            } else {
                m.spacing[d]
            }
        };
        let mut faces = Map::new();
        let mut pairs = std::collections::BTreeSet::new();
        ensure!(
            n * (1 + m.interfaces.len() + m.volumes.len()) <= 16_000_000,
            "geometry budget"
        );
        for (k, [a, b]) in &m.interfaces {
            let x = *m.volumes.get(a).ok_or_else(|| anyhow::anyhow!("side"))?;
            let y = *m.volumes.get(b).ok_or_else(|| anyhow::anyhow!("side"))?;
            ensure!(
                x != y && pairs.insert((x.min(y), x.max(y))) && !m.volumes.contains_key(k),
                "interface"
            );
            let mut list = vec![];
            for d in 0..3 {
                for i in 0..n {
                    if i / stride[d] % dim[d] + 1 == dim[d] {
                        continue;
                    }
                    let j = i + stride[d];
                    let (p, q) = (m.labels[i], m.labels[j]);
                    if (p, q) == (x, y) {
                        list.push(Face {
                            a: i,
                            b: j,
                            axis: d,
                        })
                    }
                    if (p, q) == (y, x) {
                        list.push(Face {
                            a: j,
                            b: i,
                            axis: d,
                        })
                    }
                }
            }
            ensure!(!list.is_empty(), "empty interface");
            faces.insert(k.clone(), list);
        }
        let mut plan = Self {
            tile: m.tile_planes,
            workers: m.workers.max(1),
            backend: m.backend.resolve()?,
            scratch: Default::default(),
            dense: None,
            initial: vec![],
            lengths: vec![],
            inactive: vec![],
            reference: None,
            steps: vec![],
            grids: vec![],
            edges: vec![],
            laws: vec![],
        };
        let mut fields = Map::new();
        let mut max_d = 0f64;
        for s in &m.species {
            let off = plan.initial.len();
            let d = s.diffusion;
            ensure!(
                valid(&s.name)
                    && fields.insert(s.name.clone(), (off, &s.domain)).is_none()
                    && !m.parameters.contains_key(&s.name)
                    && d >= 0.,
                "species"
            );
            max_d = max_d.max(d);
            let label = m.volumes.get(&s.domain);
            let size = if let Some(v) = label {
                ensure!(m.labels.contains(v), "empty domain");
                n
            } else {
                ensure!(d == 0., "surface diffusion");
                faces
                    .get(&s.domain)
                    .ok_or_else(|| anyhow::anyhow!("domain"))?
                    .len()
            };
            ensure!(
                off + size <= 2_000_000 && (off + size) * m.times.len() <= 20_000_000,
                "history budget"
            );
            plan.lengths.push(size);
            let regular = d > 0.
                && m.endpoint
                && m.spacing.iter().all(|&x| x == m.spacing[0])
                && m.labels.iter().all(|v| Some(v) == label);
            if regular {
                plan.grids.push(Grid {
                    offset: off,
                    dims: dim,
                    factor: d / m.spacing[0].powi(2),
                })
            }
            for i in 0..size {
                let v = s.initial.get(i, size)?;
                ensure!(v >= 0., "initial");
                if label.is_some_and(|&l| l != m.labels[i]) {
                    plan.inactive.push(off + i);
                    plan.initial.push(0.);
                    continue;
                }
                plan.initial.push(v);
                if d > 0. && !regular {
                    for k in 0..3 {
                        let j = i + stride[k];
                        if i / stride[k] % dim[k] + 1 < dim[k] && m.labels[j] == m.labels[i] {
                            plan.edges.push((
                                off + i,
                                off + j,
                                d / (m.spacing[k] * width(i, k)),
                                d / (m.spacing[k] * width(j, k)),
                            ));
                        }
                    }
                }
            }
        }
        let mut work = plan.initial.len();
        let uniform = m.labels.iter().all(|&l| l == m.labels[0]);
        for r in &m.reactions {
            ensure!(r.formula.len() <= 4096 && !r.changes.is_empty(), "reaction");
            let mut parser = Parser {
                s: r.formula.as_bytes(),
                ops: vec![],
                names: vec![],
            };
            parser.expr(0, 0)?;
            parser.peek();
            ensure!(parser.s.is_empty() && parser.ops.len() <= 160, "formula");
            let mut depth = 0;
            for op in &parser.ops {
                match op {
                    Op::Read(_) => depth += 1,
                    Op::Pow(_) => (),
                    _ => depth -= 1,
                }
                ensure!((1..=32).contains(&depth), "stack");
            }
            ensure!(depth == 1, "stack");
            let label = m.volumes.get(&r.domain);
            let count = if let Some(l) = label {
                ensure!(m.labels.contains(l), "empty");
                n
            } else {
                faces
                    .get(&r.domain)
                    .ok_or_else(|| anyhow::anyhow!("domain"))?
                    .len()
            };
            work += count * (parser.ops.len() + r.changes.len() + 4);
            ensure!(work <= 6_000_000, "plan budget");
            // A uniform volume has no inactive sites or face-dependent offsets.
            // Preserve the original logical work budget even when sharing storage.
            let shared = uniform && label.is_some() && parser.names.iter().all(|name| {
                !matches!(m.parameters.get(name), Some(Values::Field(_)))
            });
            let span = if shared { count } else { 1 };
            for i in (0..count).step_by(span) {
                if label.is_some_and(|&l| m.labels[i] != l) {
                    continue;
                }
                let address = |name: &str| -> Result<(usize, f64)> {
                    let &(off, owner) =
                        fields.get(name).ok_or_else(|| anyhow::anyhow!("species"))?;
                    if owner == &r.domain {
                        return Ok((off + i, 1.));
                    }
                    let pair = m
                        .interfaces
                        .get(&r.domain)
                        .ok_or_else(|| anyhow::anyhow!("nonlocal"))?;
                    let face = faces[&r.domain][i];
                    let j = if owner == &pair[0] {
                        face.a
                    } else if owner == &pair[1] {
                        face.b
                    } else {
                        bail!("nonlocal")
                    };
                    Ok((off + j, 1. / width(j, face.axis)))
                };
                let mut ops = parser.ops.clone();
                for op in &mut ops {
                    if let Op::Read(id) = *op {
                        let name = &parser.names[id];
                        *op = if let Some(p) = m.parameters.get(name) {
                            Op::Const(p.get(i, count)?)
                        } else {
                            Op::Read(address(name)?.0)
                        };
                    }
                }
                let mut outputs = vec![];
                for (k, &c) in &r.changes {
                    ensure!(c != 0, "zero change");
                    let (j, w) = address(k)?;
                    outputs.push((j, w * c as f64))
                }
                plan.laws.push(Law {
                    span,
                    ops,
                    outputs,
                    reversible: r.reversible,
                });
            }
        }
        let rate = (1. / m.max_step)
            .max(2. * max_d * m.spacing.iter().map(|h| 1. / (h * h)).sum::<f64>() / 0.8);
        let mut total = 0usize;
        // Preserve the nominal step on a regular linspace clock.
        let last = m.times.len() - 1;
        let nominal = m.times[last] / last as f64;
        let regular = nominal > 0.
            && m.times[..last]
                .iter()
                .enumerate()
                .all(|(i, &t)| t == i as f64 * nominal);
        for t in m.times.windows(2) {
            let dt = if regular { nominal } else { t[1] - t[0] };
            ensure!(dt > 0. && dt * rate <= 25000., "step");
            let count = ((dt * rate).ceil() as usize).max(1);
            total += count;
            ensure!(total <= 25000 && total * work <= 300_000_000, "work");
            plan.steps.push((count, dt / count as f64));
        }
        plan.dense = Dense::compile(&plan);
        ensure!(
            m.workers <= 8 && (plan.workers == 1 || plan.tile > 0),
            "invalid workers"
        );
        if plan.tile > 0 {
            ensure!(
                plan.tile <= 129 && plan.backend == Backend::Avx512 && plan.dense.is_some(),
                "tiles require dense AVX-512"
            );
            ensure!(
                plan.workers <= plan.grids[0].dims[0],
                "workers exceed planes"
            );
        }
        if m.cache_reference {
            let mut reference = Vec::with_capacity(plan.initial.len() * m.times.len());
            plan.drive(|_, state| {
                reference.extend_from_slice(state);
                true
            })
            .ok_or_else(|| anyhow::anyhow!("undefined reference"))?;
            plan.reference = Some(reference);
        }
        Ok(plan)
    }
    fn advance(&self, a: &[f64], b: &mut [f64], dt: f64) -> Option<()> {
        if let Some(d) = &self.dense {
            // resolve() checked CPU/OS support at construction, before caching.
            return match self.backend {
                #[cfg(target_arch = "x86_64")]
                Backend::Avx512 => unsafe { d.step(self, a, b, dt) },
                #[cfg(target_arch = "x86_64")]
                Backend::Avx2 => unsafe { d.step256(self, a, b, dt) },
                _ => d.portable(self, a, b, dt),
            };
        }
        b.fill(0.);
        for grid in &self.grids {
            let [z, y, x] = grid.dims;
            let plane = x * y;
            let start = grid.offset;
            for k in 0..z {
                for j in 0..y {
                    let base = start + k * plane + j * x;
                    let row = |i: usize| &a[i..i + x];
                    let p = row(base);
                    let l = row(if j > 0 { base - x } else { base + x });
                    let r = row(if j + 1 < y { base + x } else { base - x });
                    let u = row(if k > 0 { base - plane } else { base + plane });
                    let v = row(if k + 1 < z {
                        base + plane
                    } else {
                        base - plane
                    });
                    let out = &mut b[base..base + x];
                    for i in 0..x {
                        let h = p[if i == 0 { 1 } else { i - 1 }]
                            + p[if i + 1 == x { x - 2 } else { i + 1 }];
                        out[i] = grid.factor * (h + (l[i] + r[i]) + (u[i] + v[i]) - 6. * p[i]);
                    }
                }
            }
        }
        for &(i, j, x, y) in &self.edges {
            let diff = a[j] - a[i];
            b[i] += x * diff;
            b[j] -= y * diff
        }
        for law in &self.laws {
            for site in 0..law.span {
                match law.ops.as_slice() {
                    [Op::Read(i), Op::Const(k), Op::Mul] | [Op::Const(k), Op::Read(i), Op::Mul] => {
                        let rate = a[*i + site] * k;
                        if !rate.is_finite() || (!law.reversible && rate < 0.) {
                            return None;
                        }
                        for &(j, c) in &law.outputs {
                            b[j + site] += c * rate
                        }
                    }
                    _ => law.apply(site, a, b)?,
                }
            }
        }
        for (x, &v) in b.iter_mut().zip(a) {
            *x = v + dt * *x;
            if !x.is_finite() || *x < 0. {
                return None;
            }
        }
        Some(())
    }
    fn drive(&self, mut visit: impl FnMut(usize, &[f64]) -> bool) -> Option<bool> {
        let mut local = Scratch::default();
        let mut guard = self.scratch.try_lock().ok();
        let Scratch {
            state,
            tmp,
            end,
            lanes,
        } = guard.as_deref_mut().unwrap_or(&mut local);
        state.clone_from(&self.initial);
        tmp.resize(state.len(), 0.);
        end.resize(state.len(), 0.);
        for frame in 0..=self.steps.len() {
            if frame > 0 {
                let (steps, h) = self.steps[frame - 1];
                for _ in 0..steps {
                    if self.tile > 0 {
                        #[cfg(target_arch = "x86_64")]
                        self.dense.as_ref()?.tiled(self, state, end, lanes, h)?;
                        #[cfg(not(target_arch = "x86_64"))]
                        return None;
                    } else {
                        self.advance(state, tmp, h)?;
                        self.advance(tmp, end, h)?;
                    }
                    let mut invalid = false;
                    for (a, b) in state.iter_mut().zip(end.iter()) {
                        *a = 0.5 * (*a + b);
                        invalid |= !a.is_finite();
                    }
                    if invalid {
                        return None;
                    }
                }
            }
            if !visit(frame, &state) {
                return Some(false);
            }
        }
        Some(true)
    }
    fn verify(&self, history: &[&[f64]]) -> Option<bool> {
        let check = |frame: usize, state: &[f64]| {
            let mut off = 0;
            for (&len, values) in self.lengths.iter().zip(history) {
                let row = &values[frame * len..(frame + 1) * len];
                let mut bad = false;
                for (&v, &x) in row.iter().zip(&state[off..off + len]) {
                    bad |= !((v >= 0.) & ((v - x).abs() <= 1e-10));
                }
                if bad {
                    return false;
                }
                off += len;
            }
            if !self.inactive.is_empty() {
                let mut pos = 0;
                let mut base = 0;
                for (&len, values) in self.lengths.iter().zip(history) {
                    while pos < self.inactive.len() && self.inactive[pos] < base + len {
                        if values[frame * len + self.inactive[pos] - base] != 0. {
                            return false;
                        }
                        pos += 1;
                    }
                    base += len;
                }
            }
            true
        };
        if let Some(reference) = &self.reference {
            return Some(
                reference
                    .chunks_exact(self.initial.len())
                    .enumerate()
                    .all(|(t, row)| check(t, row)),
            );
        }
        self.drive(check)
    }
}
/// # Safety
/// Input must remain readable for len bytes. Free the returned handle exactly once.
#[no_mangle]
pub unsafe extern "C" fn veribiota_spatial_new(data: *const u8, len: usize) -> *mut Spatial {
    if data.is_null() || len == 0 || len > 64 * 1024 * 1024 {
        return std::ptr::null_mut();
    }
    catch_unwind(|| {
        let m = serde_json::from_slice(slice::from_raw_parts(data, len)).ok()?;
        Some(Box::into_raw(Box::new(Spatial::build(m).ok()?)))
    })
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}
/// # Safety
/// Live plan. Provide count aligned buffers and their lengths in doubles. Keep all inputs immutable until return.
#[no_mangle]
pub unsafe extern "C" fn veribiota_spatial_verify(
    plan: *const Spatial,
    fields: *const *const f64,
    lengths: *const usize,
    count: usize,
) -> i32 {
    if plan.is_null() || fields.is_null() || lengths.is_null() {
        return 1;
    }
    catch_unwind(|| {
        let p = &*plan;
        if count != p.lengths.len() {
            return 1;
        }
        let mut h = Vec::with_capacity(count);
        for i in 0..count {
            let field = *fields.add(i);
            let n = *lengths.add(i);
            if field.is_null() || !field.is_aligned() || n != p.lengths[i] * (1 + p.steps.len()) {
                return 1;
            }
            h.push(slice::from_raw_parts(field, n));
        }
        match p.verify(&h) {
            Some(true) => 0,
            Some(false) => 2,
            None => 1,
        }
    })
    .unwrap_or(1)
}
/// Live dense replay with a blocking frame provider. Status 1 indicates
/// invalid input or cancellation, 2 mismatch, 0 complete agreement.
/// # Safety
/// Pass a live plan. For every requested frame, fill all count pointers
/// in species order with aligned, readable dense buffers of exactly n doubles.
/// Keep them immutable and live until the next callback or return. Do not unwind.
#[no_mangle]
pub unsafe extern "C" fn veribiota_spatial_stream(
    plan: *const Spatial,
    provider: Option<unsafe extern "C" fn(usize, *mut *const f64, usize, usize) -> i32>,
) -> i32 {
    veribiota_spatial_stream_blocks(plan,1,provider)
}
/// # Safety
/// As for veribiota_spatial_stream. Provider receives the first frame
/// of a block and the total required doubles per species for this block.
/// Supply consecutive complete frames in each buffer.
#[no_mangle]
pub unsafe extern "C" fn veribiota_spatial_stream_blocks(
    plan: *const Spatial, block:usize,
    provider: Option<unsafe extern "C" fn(usize, *mut *const f64, usize, usize) -> i32>,
) -> i32 {
    if block==0 || block>10001 {return 1;}
    let (Some(p), Some(get)) = (plan.as_ref(), provider) else {
        return 1;
    };
    if p.reference.is_some() || p.dense.is_none() {
        return 1;
    }
    catch_unwind(|| {
        let n = p.lengths[0];
        let mut ptrs = vec![std::ptr::null(); p.lengths.len()];
        let mut invalid = false;
        let result = p.drive(|frame, state| {
            let within=frame%block;
            if within==0 {
            let frames=block.min(p.steps.len()+1-frame);
            ptrs.fill(std::ptr::null());
            if get(frame, ptrs.as_mut_ptr(), ptrs.len(), n*frames) != 0 {
                invalid = true;
                return false;
            }
            }
            let mut bad = false;
            for (&ptr, field) in ptrs.iter().zip(state.chunks_exact(n)) {
                if ptr.is_null() || !ptr.is_aligned() {
                    invalid = true;
                    return false;
                }
                for (&v, &x) in slice::from_raw_parts(ptr.add(within*n), n).iter().zip(field) {
                    bad |= !((v >= 0.) & ((v - x).abs() <= 1e-10));
                }
            }
            !bad
        });
        match result {
            Some(true) => 0,
            Some(false) if !invalid => 2,
            _ => 1,
        }
    })
    .unwrap_or(1)
}
/// # Safety
/// Pass null or a unique live handle with no calls in flight.
#[no_mangle]
pub unsafe extern "C" fn veribiota_spatial_free(plan: *mut Spatial) {
    if !plan.is_null() {
        drop(Box::from_raw(plan))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample() -> serde_json::Value {
        json!({"version":1,"shape":[2,2,2],"spacing":[1,1,1],"endpoint":true,"labels":[1,1,1,1,1,1,1,1],
   "volumes":{"v":1},"interfaces":{},"species":[{"name":"a","domain":"v","diffusion":0,"initial":2}],
   "parameters":{"k":0.5,"q":1},"reactions":[{"domain":"v","formula":"k*a^2/(q+a)","changes":{"a":-1},"reversible":false}],
   "times":[0,0.125],"max_step":0.125})
    }
    #[test]
    fn abi() {
        let doc = sample().to_string();
        unsafe {
            let p = veribiota_spatial_new(doc.as_ptr(), doc.len());
            assert!(!p.is_null());
            let mut h = [2.; 16];
            let a = 2. - 0.125 * 2. / 3.;
            h[8..].fill((2. + a - 0.125 * 0.5 * a * a / (1. + a)) * 0.5);
            let check = |v: &[f64]| veribiota_spatial_verify(p, &v.as_ptr(), &v.len(), 1);
            assert_eq!(check(&h), 0);
            assert_eq!(check(&h[..15]), 1);
            for i in 0..16 {
                let mut bad = h;
                bad[i] += 1e-7;
                assert_eq!(check(&bad), 2);
                bad[i] = f64::NAN;
                assert_eq!(check(&bad), 2)
            }
            veribiota_spatial_free(p);
        }
    }
    #[test]
    fn invalid() {
        for s in ["a*", "k*b", "a^33", "a^0", "a+()", "a b", "k(a)", "a+q)"] {
            let mut v = sample();
            v["reactions"][0]["formula"] = json!(s);
            assert!(Spatial::build(serde_json::from_value(v).unwrap()).is_err())
        }
    }
    #[test]
    fn reflection() {
        let mut v = sample();
        v["reactions"] = json!([]);
        v["species"][0]["diffusion"] = json!(1);
        v["species"][0]["initial"] = json!([1, 0, 1, 0, 1, 0, 1, 0]);
        let p = Spatial::build(serde_json::from_value(v).unwrap()).unwrap();
        let mut h = p.initial.clone();
        h.extend([0.8125, 0.1875].repeat(4));
        assert_eq!(p.verify(&[&h]), Some(true));
    }
    #[test]
    fn cache_matches_live() {
        let mut v = sample();
        v["cache_reference"] = json!(true);
        let p = Spatial::build(serde_json::from_value(v).unwrap()).unwrap();
        let mut a = p.reference.clone().unwrap();
        assert_eq!(p.verify(&[&a]), Some(true));
        a[8] += 1e-7;
        assert_eq!(p.verify(&[&a]), Some(false));
    }
    #[test]
    fn membrane() {
        let mut v = sample();
        v["labels"] = json!([1, 2, 1, 2, 1, 2, 1, 2]);
        v["volumes"] = json!({"v":1,"w":2});
        v["interfaces"] = json!({"m":["v","w"]});
        v["species"][0]["initial"] = json!(1);
        v["species"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"b","domain":"w","diffusion":0,"initial":0}));
        v["reactions"] =
            json!([{"domain":"m","formula":"k*(a-b)","changes":{"a":-1,"b":1},"reversible":true}]);
        let p = Spatial::build(serde_json::from_value(v).unwrap()).unwrap();
        let mut a = [1., 0.].repeat(4);
        a.extend([0.890625, 0.].repeat(4));
        let mut b = vec![0.; 8];
        b.extend([0., 0.109375].repeat(4));
        assert_eq!(p.verify(&[&a, &b]), Some(true));
        a[9] = 1e-13;
        assert_eq!(p.verify(&[&a, &b]), Some(false));
    }
    #[test]
    fn dense_matches_scalar() {
        for x in 2..=36 {
            let mut v = sample();
            let n = 6 * x;
            v["shape"] = json!([2, 3, x]);
            v["labels"] = json!(vec![1; n]);
            v["species"][0]["initial"] = json!((0..n)
                .map(|i| 0.2 + ((i * 11) % 17) as f64 / 20.)
                .collect::<Vec<_>>());
            v["species"][0]["diffusion"] = json!(0.4);
            v["reactions"][0]["formula"] = json!("k*a");
            let mut p = Spatial::build(serde_json::from_value(v).unwrap()).unwrap();
            assert!(p.dense.is_some());
            let mut a = vec![0.; n];
            let mut b = a.clone();
            let dense = p.dense.take();
            p.advance(&p.initial, &mut b, 0.01).unwrap();
            p.dense = dense;
            for mode in [Backend::Portable, Backend::Avx2, Backend::Avx512] {
                if let Ok(selected) = mode.resolve() {
                    p.backend = selected;
                    a.fill(f64::NAN);
                    p.advance(&p.initial, &mut a, 0.01).unwrap();
                    assert_eq!(a, b, "width {x} backend {mode:?}");
                }
            }
        }
    }

    #[test]
    fn shared_nonlinear_matches_expanded_field() {
        let mut v = sample();
        v["species"][0]["initial"] = json!([0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8]);
        let build = |model| Spatial::build(serde_json::from_value(model).unwrap()).unwrap();
        let shared = build(v.clone());
        assert_eq!(shared.laws.len(), 1);
        assert_eq!(shared.laws[0].span, 8);
        v["parameters"]["k"] = json!([0.5,0.5,0.5,0.5,0.5,0.5,0.5,0.5]);
        let expanded = build(v);
        assert_eq!(expanded.laws.len(), 8);
        let mut a = vec![0.; 8];
        let mut b = a.clone();
        shared.advance(&shared.initial, &mut a, 0.01).unwrap();
        expanded.advance(&expanded.initial, &mut b, 0.01).unwrap();
        assert_eq!(a, b);
    }
    #[test]
    fn dense_multiple_species_and_fallback() {
        let mut v = sample();
        let n = 68;
        v["shape"] = json!([2, 2, 17]);
        v["labels"] = json!(vec![1; n]);
        v["species"][0]["diffusion"] = json!(0.4);
        v["species"][0]["initial"] = json!((0..n).map(|i| i as f64 / 50.).collect::<Vec<_>>());
        v["species"].as_array_mut().unwrap().push(json!({
            "name":"b", "domain":"v", "diffusion":0.1, "initial":1
        }));
        v["reactions"] = json!([
            {"domain":"v","formula":"k*a","changes":{"a":-1,"b":1},"reversible":false},
            {"domain":"v","formula":"b*q","changes":{"b":-1,"a":1},"reversible":false}
        ]);
        let build = |model| Spatial::build(serde_json::from_value(model).unwrap()).unwrap();
        let mut p = build(v.clone());
        assert!(p.dense.is_some());
        assert_eq!(p.laws.len(), 2);
        let mut actual = vec![0.; 2 * n];
        let mut expected = actual.clone();
        p.advance(&p.initial, &mut actual, 0.01).unwrap();
        p.dense = None;
        p.advance(&p.initial, &mut expected, 0.01).unwrap();
        assert_eq!(actual, expected);

        let mut rates = vec![0.5; n];
        rates[n - 1] = 0.4;
        v["parameters"]["k"] = json!(rates);
        assert!(build(v.clone()).dense.is_none());

        v["parameters"]["k"] = json!(-0.5);
        let p = build(v);
        assert!(p.advance(&p.initial, &mut actual, 0.01).is_none());
    }

    #[test]
    fn explicit_backend() {
        for name in ["portable", "avx2", "avx512", "auto"] {
            let mut v = sample();
            v["backend"] = json!(name);
            let m: Model = serde_json::from_value(v).unwrap();
            let mode = m.backend;
            let plan = Spatial::build(m);
            if let Ok(expected) = mode.resolve() {
                assert_eq!(plan.unwrap().backend, expected);
                eprintln!("{name} available");
            } else {
                assert!(plan.is_err())
            }
        }
        let mut v = sample();
        v["backend"] = json!("unknown");
        assert!(serde_json::from_value::<Model>(v).is_err());
    }

    #[test]
    fn tiled_replay_matches_every_frame() {
        let mut v = sample();
        let n = 9 * 3 * 17;
        v["shape"] = json!([9, 3, 17]);
        v["labels"] = json!(vec![1; n]);
        v["species"][0]["initial"] = json!((0..n)
            .map(|i| 0.5 + (i % 11) as f64 / 11.)
            .collect::<Vec<_>>());
        v["species"][0]["diffusion"] = json!(0.4);
        v["reactions"][0]["formula"] = json!("k*a");
        v["times"] = json!([0., 0.025, 0.125]);
        v["max_step"] = json!(0.01);
        let build = |v| Spatial::build(serde_json::from_value(v).unwrap());
        let mut expected = vec![];
        build(v.clone())
            .unwrap()
            .drive(|_, s| {
                expected.extend_from_slice(s);
                true
            })
            .unwrap();
        for workers in [1, 2, 4] {
            for tile in [1, 3, 8] {
                v["tile_planes"] = json!(tile);
                v["workers"] = json!(workers);
                if Backend::Avx512.resolve().is_err() {
                    assert!(build(v.clone()).is_err());
                    continue;
                }
                let p = build(v.clone()).unwrap();
                let mut got = vec![];
                p.drive(|_, s| {
                    got.extend_from_slice(s);
                    true
                })
                .unwrap();
                assert_eq!(got, expected);
            }
        }
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod runtime028;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime029;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime030;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime031;

#[cfg(target_arch = "x86_64")]
pub mod edge32;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime032;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime033;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime034;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime035;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime036;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime037;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime038;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime039;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime040;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime041;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime042;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime043;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime044;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime045;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime046;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime047;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime048;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime049;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime050;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime051;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime052;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime053;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime054;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime055;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime058;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime059;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime060;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime061;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime062;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime063;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime064;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime065;

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod runtime069;
