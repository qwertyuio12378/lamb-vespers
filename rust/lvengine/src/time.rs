//! 固定时间步时钟 + 帧率上限节流 + 平滑 FPS 估计
//! 与 src/engine.js 中的 LVEngine.time 保持逐字段一致（JS 侧为无原生库时的回退实现）。

#[derive(Clone, Debug)]
pub struct Time {
    /// 固定逻辑步长（秒），默认 1/60
    pub fixed: f64,
    /// 单帧最多追赶的逻辑步数
    pub max_steps: u32,
    /// 逻辑时间累加器
    pub acc: f64,
    /// 上一帧时间戳（ms）
    pub last: f64,
    /// 本帧真实间隔（秒）
    pub raw_dt: f64,
    /// 本帧钳制后的间隔（秒，≤ 0.05）
    pub tick_dt: f64,
    pub frame: u64,
    pub time: f64,
    pub steps: u32,
    /// 平滑帧间隔（ms）
    pub ms_avg: f64,
    /// 平滑 FPS（每 500ms 刷新一次）
    pub fps: f64,
    pub fps_t: f64,
    /// 帧率上限节流器状态
    pub cap_last: f64,
    pub cap_next: f64,
    /// 最近一帧的原始间隔（ms），供 DRS / 遥测使用
    pub last_raw_ms: f64,
}

impl Default for Time {
    fn default() -> Self {
        Self::new()
    }
}

impl Time {
    pub fn new() -> Self {
        Time {
            fixed: 1.0 / 60.0,
            max_steps: 4,
            acc: 0.0,
            last: 0.0,
            raw_dt: 0.0,
            tick_dt: 0.0,
            frame: 0,
            time: 0.0,
            steps: 0,
            ms_avg: 16.7,
            fps: 60.0,
            fps_t: 0.0,
            cap_last: 0.0,
            cap_next: 0.0,
            last_raw_ms: 0.0,
        }
    }

    /// 同步时钟（切后台 / 恢复时调用）：清空累加器，避免切回来时一次性追帧。
    pub fn resync(&mut self, now: f64) {
        self.last = now;
        self.acc = 0.0;
        self.raw_dt = 0.0;
        self.tick_dt = 0.0;
    }

    fn sample(&mut self, raw_ms: f64, now: f64) {
        if raw_ms > 0.0 && raw_ms < 200.0 {
            self.ms_avg += (raw_ms - self.ms_avg) * 0.06;
        }
        if now - self.fps_t > 500.0 {
            let m = if self.ms_avg > 1.0 { self.ms_avg } else { 1.0 };
            self.fps = 1000.0 / m;
            self.fps_t = now;
        }
    }

    /// 开始一帧：
    /// 1) 帧率上限节流（fps_cap>0 时按 1000/fps_cap 的节奏丢帧，未到点返回 -1）；
    /// 2) 推进时钟（rawDt / tickDt / frame / time / fps）；
    /// 3) 累加固定步，返回可执行的逻辑步数（≤ max_steps）。
    pub fn begin_frame(&mut self, now: f64, fps_cap: i32) -> i32 {
        if fps_cap > 0 {
            let iv = 1000.0 / fps_cap as f64;
            if self.cap_next == 0.0 {
                self.cap_next = now;
            }
            if now + 0.6 < self.cap_next {
                return -1;
            }
            self.cap_next = f64::max(now - iv * 0.5, self.cap_next + iv);
        } else {
            self.cap_next = 0.0;
        }
        self.cap_last = now;
        if self.last == 0.0 {
            self.last = now;
        }
        let mut raw_ms = now - self.last;
        self.last = now;
        if raw_ms < 0.0 {
            raw_ms = 0.0;
        }
        let raw_dt = raw_ms / 1000.0;
        let dt = if raw_dt > 0.05 { 0.05 } else { raw_dt };
        self.raw_dt = raw_dt;
        self.tick_dt = dt;
        self.frame += 1;
        self.time += dt;
        self.sample(raw_ms, now);
        self.last_raw_ms = raw_ms;
        self.acc += dt;
        let mut steps = 0u32;
        while self.acc >= self.fixed - 1e-6 && steps < self.max_steps {
            self.acc -= self.fixed;
            steps += 1;
        }
        // 自适应步数上限（v1.3.2）：持续低帧（平滑帧间隔 > 28ms ≈ 36fps 以下）时单帧最多补 2 步 ——
        // 防止低端机上「帧慢 → 补 3 步 update → 更慢」的死亡螺旋（代价是低帧时逻辑时间略慢于真实时间，由 acc 清零兜底）
        if steps > 2 && self.ms_avg > 28.0 {
            steps = 2;
        }
        // 防止累加器在长卡顿后“债务雪球”
        if self.acc > self.fixed * 2.0 {
            self.acc = 0.0;
        }
        self.steps = steps;
        steps as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_step_60hz_gives_one_step_per_frame() {
        let mut t = Time::new();
        t.resync(1000.0);
        let mut total = 0;
        for i in 1..=120 {
            let s = t.begin_frame(1000.0 + i as f64 * (1000.0 / 60.0), 0);
            assert!(s == 0 || s == 1, "60Hz 下每帧最多 1 步，实际 {}", s);
            total += s;
        }
        assert!((total - 120).abs() <= 1, "120 帧应推进约 120 步，实际 {}", total);
        assert_eq!(t.frame, 120);
        assert!((t.time - 2.0).abs() < 0.02);
    }

    #[test]
    fn long_gap_is_clamped_and_spiral_protected() {
        let mut t = Time::new();
        t.resync(1000.0);
        let s = t.begin_frame(1500.0, 0); // 500ms 卡顿
        assert_eq!(s, 3, "dt 钳到 0.05s → 最多补 3 步（≤ max_steps=4）");
        assert!((t.tick_dt - 0.05).abs() < 1e-12, "dt 钳制到 50ms");
        assert!(t.acc < 1e-9, "累加器不残留（防雪球），实际 {}", t.acc);
    }

    #[test]
    fn fps_cap_30_skips_half_the_frames() {
        let mut t = Time::new();
        t.resync(1000.0);
        let mut ran = 0;
        let mut skipped = 0;
        for i in 1..=120 {
            let now = 1000.0 + i as f64 * (1000.0 / 60.0);
            let s = t.begin_frame(now, 30);
            if s < 0 {
                skipped += 1;
                assert_eq!(t.frame, ran as u64, "被节流的帧不应推进时钟");
            } else {
                ran += 1;
            }
        }
        assert_eq!(ran, 60, "60Hz 显示器 + 30 上限 → 60 帧里跑 60 次");
        assert_eq!(skipped, 60);
    }

    #[test]
    fn fps_cap_zero_never_skips() {
        let mut t = Time::new();
        t.resync(0.0);
        for i in 1..=200 {
            assert!(t.begin_frame(i as f64 * 8.0, 0) >= 0);
        }
    }

    #[test]
    fn fps_cap_negative_means_auto_and_never_skips() {
        let mut t = Time::new();
        t.resync(0.0);
        for i in 1..=30 {
            assert!(t.begin_frame(i as f64 * 16.0, -1) >= 0);
        }
        assert_eq!(t.frame, 30);
    }

    #[test]
    fn resync_discards_backlog() {
        let mut t = Time::new();
        t.resync(0.0);
        t.begin_frame(100.0, 0);
        t.resync(5000.0);
        assert_eq!(t.acc, 0.0);
        let s = t.begin_frame(5016.0, 0);
        assert!(s <= 1);
    }

    #[test]
    fn slow_frames_cap_catchup_steps() {
        let mut t = Time::new();
        t.resync(0.0);
        let mut last = 0;
        for i in 1..=40 {
            last = t.begin_frame(i as f64 * 50.0, 0); // 20fps 持续掉帧
            if i >= 20 {
                assert!(last >= 1 && last <= 2, "持续低帧时单帧最多补 2 步，实际 {}", last);
            }
        }
        assert_eq!(last, 2);
    }

    #[test]
    fn fps_smoothing_converges_to_60() {
        let mut t = Time::new();
        t.resync(0.0);
        for i in 1..=200 {
            t.begin_frame(i as f64 * 16.6667, 0);
        }
        assert!((t.fps - 60.0).abs() < 1.5, "fps 应收敛到 60 附近，实际 {}", t.fps);
    }
}