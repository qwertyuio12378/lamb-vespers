//! 帧时间遥测：180 帧环形缓冲，统计 avg / p95 / p99 / max / 1% low / hitch。
//! 与 src/engine.js 的 pacingStats() 输出字段一致。

use std::cmp::Ordering;

pub const PACING_CAP: usize = 180;

#[derive(Clone)]
pub struct Pacing {
    pub raw: [f64; PACING_CAP],
    pub work: [f64; PACING_CAP],
    pub n: usize,
    pub idx: usize,
    pub total: u64,
    pub hitches: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PacingStats {
    pub samples: u64,
    pub window: usize,
    pub avg_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub fps: f64,
    pub low1_fps: f64,
    pub avg_work_ms: f64,
    pub hitches: u64,
    pub hitch_rate: f64,
}

impl Default for Pacing {
    fn default() -> Self {
        Self::new()
    }
}

fn round_to(v: f64, digits: i32) -> f64 {
    let m = 10f64.powi(digits);
    (v * m).round() / m
}

impl Pacing {
    pub fn new() -> Self {
        Pacing {
            raw: [0.0; PACING_CAP],
            work: [0.0; PACING_CAP],
            n: 0,
            idx: 0,
            total: 0,
            hitches: 0,
        }
    }

    pub fn push(&mut self, raw_ms: f64, work_ms: f64, budget_ms: f64) {
        self.raw[self.idx] = raw_ms;
        self.work[self.idx] = work_ms;
        self.idx = (self.idx + 1) % PACING_CAP;
        if self.n < PACING_CAP {
            self.n += 1;
        }
        self.total += 1;
        if raw_ms > budget_ms * 1.5 {
            self.hitches += 1;
        }
    }

    /// 逐项复刻 JS 的统计口径：
    /// avg=窗口均值；p95/p99 取排序后 floor(q*(len-1)) 位置；1% low = 最慢 ceil(1%) 帧（至少 1 帧）的均值；
    /// hitch = rawMs > 预算×1.5 的帧；输出按 2 位小数（fps / low1Fps 1 位）取整。
    pub fn stats(&self) -> PacingStats {
        if self.n == 0 {
            return PacingStats::default();
        }
        let len = self.n;
        let mut arr = [0.0f64; PACING_CAP];
        let mut sum = 0.0;
        let mut wsum = 0.0;
        for i in 0..len {
            arr[i] = self.raw[i];
            sum += arr[i];
            wsum += self.work[i];
        }
        arr[..len].sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        let pick = |q: f64| -> f64 {
            let idx = ((q * (len as f64 - 1.0)).floor() as usize).min(len - 1);
            arr[idx]
        };
        let avg = sum / len as f64;
        let k = ((len as f64 * 0.01).round() as usize).max(1).min(len);
        let mut slow = 0.0;
        for i in (len - k)..len {
            slow += arr[i];
        }
        let low1 = slow / k as f64;
        PacingStats {
            samples: self.total,
            window: len,
            avg_ms: round_to(avg, 2),
            p95_ms: round_to(pick(0.95), 2),
            p99_ms: round_to(pick(0.99), 2),
            max_ms: round_to(arr[len - 1], 2),
            fps: round_to(1000.0 / avg.max(0.01), 1),
            low1_fps: round_to(1000.0 / low1.max(0.01), 1),
            avg_work_ms: round_to(wsum / len as f64, 2),
            hitches: self.hitches,
            hitch_rate: round_to(1000.0 * self.hitches as f64 / (self.total.max(1) as f64), 2),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_stats() {
        let p = Pacing::new();
        let s = p.stats();
        assert_eq!(s.samples, 0);
        assert_eq!(s.window, 0);
        assert_eq!(s.avg_ms, 0.0);
    }

    #[test]
    fn ring_buffer_keeps_last_180() {
        let mut p = Pacing::new();
        for i in 0..400 {
            p.push(16.0 + (i % 3) as f64, 5.0, 16.6667);
        }
        assert_eq!(p.n, PACING_CAP);
        assert_eq!(p.total, 400);
        let s = p.stats();
        assert_eq!(s.window, 180);
        assert_eq!(s.samples, 400);
        assert!((s.avg_ms - 17.0).abs() < 0.01);
    }

    #[test]
    fn hitches_count_frames_over_1_5_budget() {
        let mut p = Pacing::new();
        let budget = 1000.0 / 60.0;
        for _ in 0..10 {
            p.push(16.0, 8.0, budget);
        }
        for _ in 0..2 {
            p.push(40.0, 30.0, budget);
        }
        let s = p.stats();
        assert_eq!(s.hitches, 2);
        assert!((s.hitch_rate - 1000.0 * 2.0 / 12.0).abs() < 0.01);
        assert!(s.max_ms >= 40.0);
        // 1% low：12 帧 → k = max(1, round(0.12)) = 1 → 最慢 1 帧
        assert!((s.low1_fps - 25.0).abs() < 0.1);
        assert!(s.p95_ms >= 16.0);
        assert!(s.p99_ms >= 40.0 - 1e-9);
    }

    #[test]
    fn one_percent_low_uses_slowest_k_frames() {
        let mut p = Pacing::new();
        for _ in 0..100 {
            p.push(10.0, 4.0, 16.6667);
        }
        for _ in 0..100 {
            p.push(30.0, 20.0, 16.6667);
        }
        // n = 180（环形覆盖）：100 帧 10ms 被覆盖 20 帧 → 80×10 + 100×30
        let s = p.stats();
        // k = round(180*0.01) = 2 → 最慢 2 帧均为 30ms → low1 = 33.3fps
        assert!((s.low1_fps - 33.3).abs() < 0.1, "low1={}", s.low1_fps);
        assert!((s.avg_ms - (80.0 * 10.0 + 100.0 * 30.0) / 180.0).abs() < 0.01);
    }
}