//! 确定性伪随机数发生器（SplitMix64）
//!
//! 引擎级随机源：种子固定时序列完全可复现（用于回放 / 自测 / 需要可重复的镜头抖动等）；
//! 未显式播种时使用编译期默认种子。SplitMix64 是 xoshiro / xoroshiro 家族的播种器，
//! 统计质量足以支撑游戏内的命中抖动、粒子扰动等用途（不用于密码学）。

#[derive(Clone, Copy, Debug)]
pub struct Rng {
    state: u64,
    seed: u64,
    draws: u64,
    reseeds: u64,
}

/// SplitMix64 默认种子（任意非特定常数即可，这里取黄金分割常数的 64 位变体）
const DEFAULT_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Default for Rng {
    fn default() -> Self {
        Self::new()
    }
}

impl Rng {
    pub fn new() -> Self {
        Rng {
            state: DEFAULT_SEED,
            seed: DEFAULT_SEED,
            draws: 0,
            reseeds: 0,
        }
    }

    /// 播种：任意 f64（非有限值回退默认种子）。种子为 0 时换成默认种子（避免退化到全 0 序列）。
    pub fn seed_with(&mut self, s: f64) {
        let v: u64 = if s.is_finite() {
            // 取低 53 位尾数信息：f64 → i64 → u64（负种子保留位模式，仍可复现）
            (s.trunc() as i64) as u64
        } else {
            DEFAULT_SEED
        };
        let v = if v == 0 { DEFAULT_SEED } else { v };
        self.seed = v;
        self.state = v;
        self.draws = 0;
        self.reseeds += 1;
    }

    /// 下一个 64 位随机整数
    pub fn next_u64(&mut self) -> u64 {
        self.draws = self.draws.saturating_add(1);
        splitmix64(&mut self.state)
    }

    /// 下一个 [0, 1) 的 f64（53 位精度）
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    pub fn draws(&self) -> u64 {
        self.draws
    }

    pub fn seed_value(&self) -> u64 {
        self.seed
    }

    /// 诊断 JSON（供 info_json / rngStats）
    pub fn stats_json(&self) -> String {
        format!(
            "{{\"seed\":{},\"draws\":{},\"reseeds\":{},\"algo\":\"splitmix64\",\"bits\":64}}",
            self.seed, self.draws, self.reseeds
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Rng::new();
        let mut b = Rng::new();
        a.seed_with(42.0);
        b.seed_with(42.0);
        for _ in 0..64 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_eq!(a.draws(), 64);
    }

    #[test]
    fn different_seeds_differ_and_range_is_unit() {
        let mut a = Rng::new();
        a.seed_with(1.0);
        let mut b = Rng::new();
        b.seed_with(2.0);
        let xa: Vec<u64> = (0..16).map(|_| a.next_u64()).collect();
        let xb: Vec<u64> = (0..16).map(|_| b.next_u64()).collect();
        assert_ne!(xa, xb);
        let mut r = Rng::new();
        r.seed_with(123.0);
        let mut mn = 1.0f64;
        let mut mx = 0.0f64;
        let mut sum = 0.0f64;
        let n = 20_000;
        for _ in 0..n {
            let v = r.next_f64();
            assert!((0.0..1.0).contains(&v), "值必须在 [0,1)：{}", v);
            if v < mn {
                mn = v;
            }
            if v > mx {
                mx = v;
            }
            sum += v;
        }
        // 均匀性粗检：均值 ≈ 0.5，且覆盖到接近 0 / 1 的两端
        let mean = sum / n as f64;
        assert!((mean - 0.5).abs() < 0.01, "mean={}", mean);
        assert!(mn < 0.001, "min={}", mn);
        assert!(mx > 0.999, "max={}", mx);
    }

    #[test]
    fn zero_and_nonfinite_seed_fall_back() {
        let mut r = Rng::new();
        r.seed_with(0.0);
        assert_eq!(r.seed_value(), DEFAULT_SEED);
        r.seed_with(f64::NAN);
        assert_eq!(r.seed_value(), DEFAULT_SEED);
        let mut a = Rng::new();
        a.seed_with(0.0);
        let mut b = Rng::new();
        b.seed_with(0.0);
        assert_eq!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn stats_json_is_well_formed() {
        let mut r = Rng::new();
        r.seed_with(7.0);
        r.next_f64();
        let s = r.stats_json();
        assert!(s.starts_with('{') && s.ends_with('}'));
        assert_eq!(s.matches('{').count(), s.matches('}').count());
        assert!(s.contains("\"draws\":1"), "{}", s);
        assert!(s.contains("\"algo\":\"splitmix64\""));
    }
}