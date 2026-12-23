//! 程序化噪声（v1.6.0）：确定性整数哈希 + 五次平滑插值。
//!
//! 所有函数都是纯函数（同输入必得同输出，跨平台双精度一致）：
//!   · value2   值噪声（格点哈希 + 双线性平滑插值）∈ [0,1]
//!   · perlin2  梯度噪声（8 方向单位梯度 + 五次 fade）∈ [-1,1]
//!   · fbm2     分形布朗运动（perlin 多倍频叠加，归一化）
//!   · ridged2  脊状分形（(1-|perlin|)^2 叠加）∈ [0,1]
//!   · billow2  絮状分形（|perlin| 叠加）∈ [0,1]
//!   · worley2  胞状噪声 F1 距离（3×3 邻域特征点最近距离）∈ [0, ~1.42]
//!
//! 供地形 / 纹理 / 扰动等程序化内容使用；`Noise` 只额外维护调用计数。

pub const MAX_OCTAVES: i32 = 8;

/// 32 位整数混合哈希（与平台无关；JS 侧用 Math.imul 逐位镜像）
#[inline]
pub fn hash_u32(x: i32, y: i32, seed: i32) -> u32 {
    let mut h = (seed as u32) ^ (x as u32).wrapping_mul(0x9E37_79B1);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    h
}

#[inline]
fn hash01(x: i32, y: i32, seed: i32) -> f64 {
    ((hash_u32(x, y, seed) >> 8) as f64) / 16_777_216.0
}

/// 五次平滑曲线 6t^5-15t^4+10t^3
#[inline]
pub fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

const GRAD8: [(f64, f64); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (0.7071_0678_1186_5476, 0.7071_0678_1186_5476),
    (-0.7071_0678_1186_5476, 0.7071_0678_1186_5476),
    (0.7071_0678_1186_5476, -0.7071_0678_1186_5476),
    (-0.7071_0678_1186_5476, -0.7071_0678_1186_5476),
];

#[inline]
fn grad_dot(ix: i32, iy: i32, seed: i32, dx: f64, dy: f64) -> f64 {
    let g = GRAD8[(hash_u32(ix, iy, seed) & 7) as usize];
    g.0 * dx + g.1 * dy
}

#[inline]
fn clamp_octaves(octaves: i32) -> i32 {
    if octaves <= 0 {
        4
    } else if octaves > MAX_OCTAVES {
        MAX_OCTAVES
    } else {
        octaves
    }
}

#[inline]
fn fix_lac(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        2.0
    }
}

#[inline]
fn fix_gain(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        if v > 1.0 { 1.0 } else { v }
    } else {
        0.5
    }
}

fn octave_seed(seed: i32, i: i32) -> i32 {
    seed.wrapping_add(i.wrapping_mul(131))
}

/// 值噪声 ∈ [0,1)
pub fn value2(x: f64, y: f64, seed: i32) -> f64 {
    if !(x.is_finite() && y.is_finite()) {
        return 0.0;
    }
    let ix = x.floor();
    let iy = y.floor();
    let fx = fade(x - ix);
    let fy = fade(y - iy);
    let (ix, iy) = (ix as i32, iy as i32);
    let v00 = hash01(ix, iy, seed);
    let v10 = hash01(ix.wrapping_add(1), iy, seed);
    let v01 = hash01(ix, iy.wrapping_add(1), seed);
    let v11 = hash01(ix.wrapping_add(1), iy.wrapping_add(1), seed);
    lerp(lerp(v00, v10, fx), lerp(v01, v11, fx), fy)
}

/// 梯度（Perlin）噪声 ∈ [-1,1]
pub fn perlin2(x: f64, y: f64, seed: i32) -> f64 {
    if !(x.is_finite() && y.is_finite()) {
        return 0.0;
    }
    let ix = x.floor();
    let iy = y.floor();
    let dx = x - ix;
    let dy = y - iy;
    let (ix, iy) = (ix as i32, iy as i32);
    let fx = fade(dx);
    let fy = fade(dy);
    let n00 = grad_dot(ix, iy, seed, dx, dy);
    let n10 = grad_dot(ix.wrapping_add(1), iy, seed, dx - 1.0, dy);
    let n01 = grad_dot(ix, iy.wrapping_add(1), seed, dx, dy - 1.0);
    let n11 = grad_dot(ix.wrapping_add(1), iy.wrapping_add(1), seed, dx - 1.0, dy - 1.0);
    let v = lerp(lerp(n00, n10, fx), lerp(n01, n11, fx), fy);
    v.clamp(-1.0, 1.0)
}

/// 分形布朗运动（Perlin 多倍频）
pub fn fbm2(x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
    if !(x.is_finite() && y.is_finite()) {
        return 0.0;
    }
    let oct = clamp_octaves(octaves);
    let lac = fix_lac(lacunarity);
    let g = fix_gain(gain);
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amp = 1.0;
    let mut freq = 1.0;
    for i in 0..oct {
        sum += perlin2(x * freq, y * freq, octave_seed(seed, i)) * amp;
        norm += amp;
        amp *= g;
        freq *= lac;
    }
    if norm > 0.0 { (sum / norm).clamp(-1.0, 1.0) } else { 0.0 }
}

/// 脊状分形噪声 ∈ [0,1]
pub fn ridged2(x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
    if !(x.is_finite() && y.is_finite()) {
        return 0.0;
    }
    let oct = clamp_octaves(octaves);
    let lac = fix_lac(lacunarity);
    let g = fix_gain(gain);
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amp = 1.0;
    let mut freq = 1.0;
    for i in 0..oct {
        let n = 1.0 - perlin2(x * freq, y * freq, octave_seed(seed, i)).abs();
        sum += n * n * amp;
        norm += amp;
        amp *= g;
        freq *= lac;
    }
    if norm > 0.0 { (sum / norm).clamp(0.0, 1.0) } else { 0.0 }
}

/// 絮状分形噪声 ∈ [0,1]
pub fn billow2(x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
    if !(x.is_finite() && y.is_finite()) {
        return 0.0;
    }
    let oct = clamp_octaves(octaves);
    let lac = fix_lac(lacunarity);
    let g = fix_gain(gain);
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut amp = 1.0;
    let mut freq = 1.0;
    for i in 0..oct {
        sum += perlin2(x * freq, y * freq, octave_seed(seed, i)).abs() * amp;
        norm += amp;
        amp *= g;
        freq *= lac;
    }
    if norm > 0.0 { (sum / norm).clamp(0.0, 1.0) } else { 0.0 }
}

/// 胞状（Worley）噪声：到最近特征点的距离（3×3 邻域搜索）
pub fn worley2(x: f64, y: f64, seed: i32) -> f64 {
    if !(x.is_finite() && y.is_finite()) {
        return 0.0;
    }
    let cx = x.floor();
    let cy = y.floor();
    let (cix, ciy) = (cx as i32, cy as i32);
    let mut best = f64::INFINITY;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let h = hash_u32(cix.wrapping_add(ox), ciy.wrapping_add(oy), seed);
            let jx = ((h & 0xFFFF) as f64) / 65536.0;
            let jy = (((h >> 16) & 0xFFFF) as f64) / 65536.0;
            let px = (ox as f64) + jx - (x - cx);
            let py = (oy as f64) + jy - (y - cy);
            let d = (px * px + py * py).sqrt();
            if d < best {
                best = d;
            }
        }
    }
    if best.is_finite() { best } else { 0.0 }
}

#[derive(Clone, Debug, Default)]
pub struct NoiseStats {
    pub calls: u64,
    pub value: u64,
    pub perlin: u64,
    pub fbm: u64,
    pub ridged: u64,
    pub billow: u64,
    pub worley: u64,
}

/// 带调用统计的噪声门面（纯函数本身无状态）
#[derive(Clone, Debug, Default)]
pub struct Noise {
    pub stats: NoiseStats,
}

impl Noise {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn value(&mut self, x: f64, y: f64, seed: i32) -> f64 {
        self.stats.calls += 1;
        self.stats.value += 1;
        value2(x, y, seed)
    }
    pub fn perlin(&mut self, x: f64, y: f64, seed: i32) -> f64 {
        self.stats.calls += 1;
        self.stats.perlin += 1;
        perlin2(x, y, seed)
    }
    pub fn fbm(&mut self, x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
        self.stats.calls += 1;
        self.stats.fbm += 1;
        fbm2(x, y, seed, octaves, lacunarity, gain)
    }
    pub fn ridged(&mut self, x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
        self.stats.calls += 1;
        self.stats.ridged += 1;
        ridged2(x, y, seed, octaves, lacunarity, gain)
    }
    pub fn billow(&mut self, x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
        self.stats.calls += 1;
        self.stats.billow += 1;
        billow2(x, y, seed, octaves, lacunarity, gain)
    }
    pub fn worley(&mut self, x: f64, y: f64, seed: i32) -> f64 {
        self.stats.calls += 1;
        self.stats.worley += 1;
        worley2(x, y, seed)
    }
    pub fn stats_json(&self) -> String {
        let s = &self.stats;
        format!(
            "{{\"calls\":{},\"value\":{},\"perlin\":{},\"fbm\":{},\"ridged\":{},\"billow\":{},\"worley\":{},\"maxOctaves\":{},\"js\":{{\"calls\":{}}}}}",
            s.calls, s.value, s.perlin, s.fbm, s.ridged, s.billow, s.worley, MAX_OCTAVES, s.calls
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_deterministic_and_spread() {
        assert_eq!(hash_u32(1, 2, 3), hash_u32(1, 2, 3));
        assert_ne!(hash_u32(1, 2, 3), hash_u32(2, 1, 3));
        assert_ne!(hash_u32(1, 2, 3), hash_u32(1, 2, 4));
        // 粗糙分布检查：1000 个样本落入 16 个桶，每桶不应为空
        let mut buckets = [0u32; 16];
        for i in 0..1000 {
            buckets[(hash_u32(i, i * 7, 11) & 15) as usize] += 1;
        }
        assert!(buckets.iter().all(|&c| c > 20));
    }

    #[test]
    fn value_range_and_lattice() {
        for i in 0..200 {
            let x = i as f64 * 0.371;
            let y = i as f64 * -0.613;
            let v = value2(x, y, 7);
            assert!((0.0..1.0).contains(&v));
        }
        // 整数格点上值噪声严格等于格点哈希值（插值权重为 0）
        let v = value2(3.0, 4.0, 9);
        assert!((v - hash01(3, 4, 9)).abs() < 1e-12);
        assert_eq!(value2(f64::NAN, 0.0, 1), 0.0);
    }

    #[test]
    fn perlin_zero_at_lattice_and_bounded() {
        for ix in -3..4 {
            for iy in -3..4 {
                // 格点处 dx=dy=0 → 点积全为 0
                assert!(perlin2(ix as f64, iy as f64, 5).abs() < 1e-12);
            }
        }
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for i in 0..4000 {
            let x = i as f64 * 0.137;
            let y = (i * 37 % 997) as f64 * 0.091;
            let v = perlin2(x, y, 13);
            assert!(v >= -1.0 && v <= 1.0);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        assert!(hi - lo > 0.5, "Perlin 幅度过小: {}..{}", lo, hi);
    }

    #[test]
    fn fbm_octaves_and_defaults() {
        let a = fbm2(12.3, 45.6, 3, 1, 2.0, 0.5);
        let b = fbm2(12.3, 45.6, 3, 4, 2.0, 0.5);
        assert!((a - b).abs() > 1e-6);
        // 非法参数回退默认：octaves<=0 → 4，lacunarity 非正 → 2，gain 非正 → 0.5
        let d = fbm2(12.3, 45.6, 3, 0, 2.0, 0.5);
        assert!((b - d).abs() < 1e-12);
        let e = fbm2(12.3, 45.6, 3, 4, -3.0, 0.5);
        assert!((b - e).abs() < 1e-12);
        let f = fbm2(12.3, 45.6, 3, 4, 2.0, 0.0);
        assert!((b - f).abs() < 1e-12);
        // 倍频上限 8：超过按 8 算
        let g8 = fbm2(3.3, 4.4, 1, 8, 2.0, 0.5);
        let g99 = fbm2(3.3, 4.4, 1, 99, 2.0, 0.5);
        assert!((g8 - g99).abs() < 1e-12);
    }

    #[test]
    fn ridged_billow_ranges() {
        for i in 0..300 {
            let x = i as f64 * 0.231;
            let y = i as f64 * 0.173;
            let r = ridged2(x, y, 21, 4, 2.0, 0.5);
            let b = billow2(x, y, 21, 4, 2.0, 0.5);
            assert!((0.0..=1.0).contains(&r));
            assert!((0.0..=1.0).contains(&b));
        }
        // 单倍频 ridged = (1-|perlin|)^2
        let p = perlin2(2.7, 3.9, 8);
        let r1 = ridged2(2.7, 3.9, 8, 1, 2.0, 0.5);
        let expect = (1.0 - p.abs()).powi(2);
        assert!((r1 - expect).abs() < 1e-9);
        let b1 = billow2(2.7, 3.9, 8, 1, 2.0, 0.5);
        assert!((b1 - p.abs()).abs() < 1e-9);
    }

    #[test]
    fn worley_properties() {
        // 确定性 + 连续（小步位移不跳变）
        let a = worley2(10.25, 20.75, 4);
        assert_eq!(a, worley2(10.25, 20.75, 4));
        let b = worley2(10.25 + 1e-6, 20.75, 4);
        assert!((a - b).abs() < 1e-4);
        for i in 0..200 {
            let v = worley2(i as f64 * 0.37, i as f64 * -0.53, 6);
            assert!((0.0..1.6).contains(&v), "{}", v);
        }
        // 整数格点：F1 ≤ 本单元特征点距离（邻域可能更近）
        let v = worley2(0.0, 0.0, 1);
        let h = hash_u32(0, 0, 1);
        let jx = ((h & 0xFFFF) as f64) / 65536.0;
        let jy = (((h >> 16) & 0xFFFF) as f64) / 65536.0;
        let own = (jx * jx + jy * jy).sqrt();
        assert!(v <= own + 1e-12 && v >= 0.0);
        assert_eq!(worley2(f64::INFINITY, 0.0, 1), 0.0);
    }

    #[test]
    fn noise_facade_counts() {
        let mut n = Noise::new();
        n.value(0.0, 0.0, 1);
        n.value(1.0, 1.0, 1);
        n.perlin(0.5, 0.5, 1);
        n.fbm(0.5, 0.5, 1, 4, 2.0, 0.5);
        n.ridged(0.5, 0.5, 1, 3, 2.0, 0.5);
        n.billow(0.5, 0.5, 1, 3, 2.0, 0.5);
        n.worley(0.5, 0.5, 1);
        let s = &n.stats;
        assert_eq!(s.calls, 7);
        assert_eq!((s.value, s.perlin, s.fbm, s.ridged, s.billow, s.worley), (2, 1, 1, 1, 1, 1));
        let js = n.stats_json();
        assert!(js.contains("\"calls\":7") && js.contains("\"maxOctaves\":8"));
    }
}