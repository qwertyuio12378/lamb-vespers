//! 帧节拍对齐时钟（v1.8.7）
//!
//! 旧实现写死 1/60s 累加器 + 按毫秒间隔丢 rAF 帧，在高刷屏上会产生节拍抖动：
//!   · 144Hz 屏 + 60 上限：rAF 在 16.67ms 网格上被抽成 13.89/20.83ms 交替（2/3 帧交替）
//!   · 90Hz 屏 + 60 上限：11.11/22.22ms 交替；120Hz 屏（不限帧）每两帧才推进一步逻辑
//!   · 累加器在 0/1/2 步之间摆动，镜头与角色位移一顿一顿
//!
//! 新实现把“帧上限”变成屏幕 vsync 的整数倍节拍（stride）：
//!   · 用最近 rAF 间隔的低分位估计屏幕刷新周期 vsync_ms（60 / 90 / 120 / 144Hz 自适应）
//!   · stride = ceil(刷新率 / fpsCap)，且在整拍上才执行一次更新+渲染（其余 rAF 回调直接跳过）
//!   · 固定逻辑步长 fixed = stride × vsync_ms：每个执行帧恒定 1 步（异常跳拍时按整数步补齐）
//!   · 帧率上限 0（不限）= 跟随屏幕刷新率，每拍一帧
//! 例：144Hz 屏 + 60 上限 → stride 3 → 48 FPS 整拍（每帧 20.83ms）；120Hz + 60 → 60 FPS 整拍。
//! 与 src/engine.js 的帧循环字段保持一致。

#[derive(Clone, Debug)]
pub struct Time {
    /// 当前整拍固定逻辑步长（秒）＝ stride × vsync_ms / 1000
    pub fixed: f64,
    /// 单帧最多追赶的逻辑步数（异常跳拍时）
    pub max_steps: u32,
    /// 兼容字段：新实现不再累积残帧，恒为 0
    pub acc: f64,
    /// 上一执行帧（已接受帧）的时间戳（ms）
    pub last: f64,
    /// 本执行帧的真实间隔（秒）
    pub raw_dt: f64,
    /// 本执行帧的逻辑步长（秒，等于 fixed）
    pub tick_dt: f64,
    /// 已执行帧数
    pub frame: u64,
    /// 累计逻辑时间（秒）
    pub time: f64,
    /// 本执行帧推进的固定步数（正常为 1）
    pub steps: u32,
    /// 平滑帧间隔（ms）
    pub ms_avg: f64,
    /// 平滑 FPS（每 500ms 刷新一次，按整拍执行帧统计）
    pub fps: f64,
    pub fps_t: f64,
    /// 兼容字段：最近执行帧时间戳
    pub cap_last: f64,
    /// 兼容字段：新节拍器不使用
    pub cap_next: f64,
    /// 最近一个执行帧的原始间隔（ms）
    pub last_raw_ms: f64,

    // —— v1.8.7 帧节拍对齐 ——
    /// 估计的屏幕刷新周期（ms；0 = 尚未测到）
    pub vsync_ms: f64,
    /// 整拍跨度：每 N 个 vsync 执行一次更新+渲染
    pub stride: u32,
    /// 已累积的 vsync 拍数（0..stride）
    pub phase: u32,
    /// 当前整拍帧率（1000 / (stride × vsync_ms)）
    pub paced_fps: f64,
    /// 上一次使用的帧率上限（用于检测设置变化）
    pub last_cap: i32,
    /// 上一次 rAF 回调时间戳（ms，含被跳过的回调）
    pub raf_last: f64,
    /// 最近 rAF 间隔环形缓冲（12 个样本）
    pub hist: [f64; 12],
    pub hist_n: usize,
    pub hist_i: usize,
    /// 节拍/上限变化后强制接受下一帧
    pub need_accept: bool,
    /// 节拍跨度切换次数
    pub pace_changes: u64,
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
            vsync_ms: 0.0,
            stride: 1,
            phase: 0,
            paced_fps: 60.0,
            last_cap: i32::MIN,
            raf_last: 0.0,
            hist: [0.0; 12],
            hist_n: 0,
            hist_i: 0,
            need_accept: true,
            pace_changes: 0,
        }
    }

    /// 同步时钟（切后台 / 恢复 / 重开循环时调用）：只清相位与直方图，保留已学到的刷新周期。
    pub fn resync(&mut self, now: f64) {
        self.last = now;
        self.raf_last = now;
        self.raw_dt = 0.0;
        self.tick_dt = 0.0;
        self.acc = 0.0;
        self.phase = 0;
        self.cap_next = 0.0;
        self.hist_n = 0;
        self.hist_i = 0;
        self.need_accept = true;
    }

    fn hist_push(&mut self, d: f64) {
        self.hist[self.hist_i] = d;
        self.hist_i = (self.hist_i + 1) % self.hist.len();
        if self.hist_n < self.hist.len() {
            self.hist_n += 1;
        }
    }

    /// 用最近 rAF 间隔估计 vsync：取低分位样本（过滤掉偶发的 2×/3× 跳拍）再求均值
    fn vsync_candidate(&self) -> Option<f64> {
        let n = self.hist_n;
        if n == 0 {
            return None;
        }
        let mut arr = self.hist;
        arr[..n].sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let base = arr[(n - 1) / 4];
        if !(base >= 2.0 && base <= 45.0) {
            return None;
        }
        let lo = base * 0.82;
        let hi = base * 1.35;
        let mut sum = 0.0;
        let mut cnt = 0usize;
        for &v in arr[..n].iter() {
            if v >= lo && v <= hi {
                sum += v;
                cnt += 1;
            }
        }
        if cnt == 0 || sum <= 0.0 {
            None
        } else {
            Some(sum / cnt as f64)
        }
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

    /// 每个 rAF 回调调用一次（包括被节拍跳过的回调，用于持续估计 vsync）。
    /// 返回：
    ///   · < 0：本拍不执行（落在整拍间隙里，调用方直接返回、保留上一帧画面）
    ///   · ≥ 1：执行帧，返回本次推进的固定步数（正常为 1；异常跳拍时 2..max_steps）
    pub fn begin_frame(&mut self, now: f64, fps_cap: i32) -> i32 {
        // —— 1) 持续估计屏幕刷新周期（每个 rAF 回调都喂样本）——
        let raf_delta = if self.raf_last > 0.0 && now > self.raf_last {
            now - self.raf_last
        } else {
            0.0
        };
        let mut stalled = false;
        if raf_delta > 0.0 && raf_delta < 50.0 {
            self.hist_push(raf_delta);
            if let Some(cand) = self.vsync_candidate() {
                if self.vsync_ms <= 0.0 {
                    self.vsync_ms = cand;
                } else {
                    let diff = (cand - self.vsync_ms).abs();
                    let a = if diff > self.vsync_ms * 0.12 { 0.5 } else { 0.15 };
                    self.vsync_ms += (cand - self.vsync_ms) * a;
                }
                self.vsync_ms = self.vsync_ms.clamp(3.0, 45.0);
            }
        } else if raf_delta >= 200.0 {
            // 切后台 / 长卡顿：丢掉这一段的相位与样本，避免把长间隔当成 vsync
            stalled = true;
            self.hist_n = 0;
            self.hist_i = 0;
            self.phase = 0;
            self.need_accept = true;
            self.last = now;
        }
        self.raf_last = now;

        // —— 2) 节拍跨度：把帧率上限量化到 vsync 整数倍（整拍）——
        let vsync = if self.vsync_ms > 0.0 { self.vsync_ms } else { 1000.0 / 60.0 };
        let refresh = 1000.0 / vsync;
        let mut want_stride = 1u32;
        if fps_cap > 0 {
            let ratio = refresh / fps_cap as f64;
            // 0.04 容差防止 120.0/60 算成 2.000001 → 3 拍
            want_stride = ((ratio - 0.04).ceil().max(1.0).min(8.0)) as u32;
        }
        let cap_changed = fps_cap != self.last_cap;
        let stride_changed = want_stride != self.stride;
        if cap_changed {
            self.last_cap = fps_cap;
            self.phase = 0;
            self.need_accept = true;
        }
        if stride_changed {
            self.phase = 0;
            self.need_accept = true;
            self.pace_changes += 1;
        }
        self.stride = want_stride;
        let target_sec = ((want_stride as f64) * vsync / 1000.0).clamp(1.0 / 240.0, 0.05);
        self.fixed = target_sec;
        self.paced_fps = 1.0 / target_sec;

        // —— 3) 相位推进：只有落在整拍上的 rAF 才执行 ——
        let elapsed_vsyncs: u32 = if stalled {
            1
        } else if raf_delta > 0.0 {
            let k = (raf_delta / vsync).round();
            if k.is_finite() && k >= 1.0 {
                (k as u32).min(8)
            } else {
                1
            }
        } else {
            1
        };
        self.phase = self.phase.saturating_add(elapsed_vsyncs);
        let accept = self.need_accept || self.phase >= self.stride;
        if !accept {
            return -1;
        }
        self.phase %= self.stride.max(1);
        self.need_accept = false;
        self.cap_next = 0.0;

        // —— 4) 执行帧：真实间隔只用于遥测与异常跳拍补步，逻辑步长恒为 fixed ——
        let target_ms = target_sec * 1000.0;
        let raw_measured = if self.last > 0.0 && now > self.last { now - self.last } else { 0.0 };
        let mut raw_ms = raw_measured;
        if stalled || raw_ms > 200.0 {
            raw_ms = 0.0;
            self.last = now;
        } else if self.last == 0.0 && self.frame == 0 {
            raw_ms = 0.0;
        }
        self.last = now;
        let mut steps = 1u32;
        if raw_ms > target_ms * 1.6 {
            steps = ((raw_ms / target_ms).round() as u32).clamp(1, self.max_steps);
        }
        let dt = target_sec;
        self.acc = 0.0;
        self.raw_dt = if raw_ms > 0.0 { raw_ms / 1000.0 } else { dt };
        self.tick_dt = dt;
        self.last_raw_ms = if raw_ms > 0.0 { raw_ms } else { target_ms };
        self.frame += 1;
        self.time += dt * steps as f64;
        self.sample(if raw_ms > 0.0 { raw_ms } else { target_ms }, now);
        self.cap_last = now;
        self.steps = steps;
        steps as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(t: &mut Time, start_ms: f64, hz: f64, frames: usize, cap: i32) -> (Vec<f64>, Vec<i32>) {
        let step = 1000.0 / hz;
        let mut ts = Vec::new();
        let mut ss = Vec::new();
        for i in 0..frames {
            let now = start_ms + i as f64 * step;
            let s = t.begin_frame(now, cap);
            if s >= 0 {
                ts.push(now);
                ss.push(s);
            }
        }
        (ts, ss)
    }

    #[test]
    fn sixty_hz_cap60_one_step_each_frame() {
        let mut t = Time::new();
        t.resync(0.0);
        let (ts, ss) = feed(&mut t, 16.6667, 60.0, 180, 60);
        assert_eq!(ts.len(), 180);
        assert_eq!(t.stride, 1);
        assert!((t.fixed - 1.0 / 60.0).abs() < 5e-4, "fixed={}", t.fixed);
        assert!((t.paced_fps - 60.0).abs() < 0.5, "paced={}", t.paced_fps);
        assert!(ss.iter().all(|&s| s == 1), "{:?}", ss);
    }

    #[test]
    fn one_fourty_four_hz_cap60_aligns_to_even_48fps() {
        let mut t = Time::new();
        t.resync(0.0);
        let step = 1000.0 / 144.0;
        t.begin_frame(0.0, 60);
        // 预热：让 vsync 估计收敛到 6.94ms
        for i in 1..24 {
            t.begin_frame(i as f64 * step, 60);
        }
        assert_eq!(t.stride, 3, "144Hz / 60 → 3 拍对齐");
        let mut ts = Vec::new();
        for i in 24..168 {
            if t.begin_frame(i as f64 * step, 60) >= 0 {
                ts.push(i as f64 * step);
            }
        }
        let gaps: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.len() >= 44, "1 秒应有约 48 个整拍，实际 {}", gaps.len());
        for g in &gaps {
            assert!((g - 3.0 * step).abs() < 0.05, "整拍间隔应恒为 20.83ms，实际 {}", g);
        }
        assert!((t.paced_fps - 48.0).abs() < 0.8, "paced={}", t.paced_fps);
        assert!((t.fixed - 3.0 * step / 1000.0).abs() < 1e-5);
    }

    #[test]
    fn ninety_hz_cap60_aligns_to_even_45fps() {
        let mut t = Time::new();
        t.resync(0.0);
        let step = 1000.0 / 90.0;
        t.begin_frame(0.0, 60);
        for i in 1..20 {
            t.begin_frame(i as f64 * step, 60);
        }
        assert_eq!(t.stride, 2);
        let mut ts = Vec::new();
        for i in 20..110 {
            if t.begin_frame(i as f64 * step, 60) >= 0 {
                ts.push(i as f64 * step);
            }
        }
        let gaps: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.len() >= 40);
        for g in &gaps {
            assert!((g - 2.0 * step).abs() < 0.05, "整拍间隔应恒为 22.22ms，实际 {}", g);
        }
        assert!((t.paced_fps - 45.0).abs() < 0.8, "paced={}", t.paced_fps);
    }

    #[test]
    fn one_twenty_hz_cap60_and_cap120() {
        // 120Hz 屏：上限 60 → stride2（60 整拍）；上限 120 → stride1（120 整拍）
        let mut t = Time::new();
        t.resync(0.0);
        let step = 1000.0 / 120.0;
        t.begin_frame(0.0, 60);
        for i in 1..20 {
            t.begin_frame(i as f64 * step, 60);
        }
        assert_eq!(t.stride, 2);
        let mut ts = Vec::new();
        for i in 20..140 {
            if t.begin_frame(i as f64 * step, 60) >= 0 {
                ts.push(i as f64 * step);
            }
        }
        for w in ts.windows(2) {
            assert!((w[1] - w[0] - 2.0 * step).abs() < 0.05);
        }
        assert!((t.paced_fps - 60.0).abs() < 0.5);

        // 切到上限 120：立即接受并进入每拍一帧
        let s = t.begin_frame(140.0 * step, 120);
        assert!(s >= 1, "上限变化后应立即接受一帧");
        assert_eq!(t.stride, 1);
        assert!((t.paced_fps - 120.0).abs() < 1.0, "paced={}", t.paced_fps);
        let mut n = 0;
        for i in 141..221 {
            if t.begin_frame(i as f64 * step, 120) >= 0 {
                n += 1;
            }
        }
        assert_eq!(n, 80, "120Hz 不限拍应每帧都执行");
    }

    #[test]
    fn unlimited_follows_refresh_rate() {
        let mut t = Time::new();
        t.resync(0.0);
        let step = 1000.0 / 144.0;
        t.begin_frame(0.0, 0);
        for i in 1..20 {
            t.begin_frame(i as f64 * step, 0);
        }
        assert_eq!(t.stride, 1);
        assert!((t.fixed - step / 1000.0).abs() < 1e-5, "fixed={}", t.fixed);
        let mut n = 0;
        for i in 20..164 {
            if t.begin_frame(i as f64 * step, 0) >= 0 {
                n += 1;
            }
        }
        assert_eq!(n, 144, "不限帧 144Hz 应每拍一帧");
    }

    #[test]
    fn cap45_on_60hz_snaps_to_30_not_juddering_45() {
        let mut t = Time::new();
        t.resync(0.0);
        let step = 1000.0 / 60.0;
        t.begin_frame(0.0, 45);
        for i in 1..12 {
            t.begin_frame(i as f64 * step, 45);
        }
        assert_eq!(t.stride, 2, "60Hz 上 45 上限对齐到 30 FPS 整拍");
        assert!((t.paced_fps - 30.0).abs() < 0.5);
    }

    #[test]
    fn cap30_on_120hz_aligns_to_30() {
        let mut t = Time::new();
        t.resync(0.0);
        let step = 1000.0 / 120.0;
        t.begin_frame(0.0, 30);
        for i in 1..20 {
            t.begin_frame(i as f64 * step, 30);
        }
        assert_eq!(t.stride, 4);
        let mut ts = Vec::new();
        for i in 20..260 {
            if t.begin_frame(i as f64 * step, 30) >= 0 {
                ts.push(i as f64 * step);
            }
        }
        let gaps: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.len() >= 50);
        for g in &gaps {
            assert!((g - 4.0 * step).abs() < 0.05, "g={}", g);
        }
    }

    #[test]
    fn long_gap_is_clamped_no_snowball() {
        let mut t = Time::new();
        t.resync(0.0);
        t.begin_frame(0.0, 0);
        t.begin_frame(16.667, 0);
        let before = t.time;
        let s = t.begin_frame(516.667, 0); // 500ms 卡顿
        assert!(s >= 1 && s <= 4, "长卡顿最多补 {} 步", t.max_steps);
        assert!(t.time - before <= t.fixed * 4.0 + 1e-9, "不能把 500ms 全部补进逻辑");
        assert!(t.acc.abs() < 1e-12);
    }

    #[test]
    fn resync_discards_phase_and_backlog() {
        let mut t = Time::new();
        t.resync(0.0);
        t.begin_frame(16.667, 60);
        t.resync(5000.0);
        assert_eq!(t.phase, 0);
        assert!(t.need_accept);
        let s = t.begin_frame(5011.11, 60);
        assert!(s == 1, "resync 后首帧应直接执行，s={}", s);
    }

    #[test]
    fn slow_display_refresh_is_detected() {
        // 30Hz 屏（33.3ms rAF）：vsync 估计 ≈33.3ms；上限 60 时 stride1 跟随屏幕
        let mut t = Time::new();
        t.resync(0.0);
        let step = 1000.0 / 30.0;
        let (ts, _ss) = feed(&mut t, 0.0, 30.0, 40, 60);
        assert_eq!(ts.len(), 40);
        assert_eq!(t.stride, 1);
        assert!((t.vsync_ms - step).abs() < 1.5, "vsync={}", t.vsync_ms);
        assert!((t.fixed - 1.0 / 30.0).abs() < 0.002, "fixed={}", t.fixed);
    }

    #[test]
    fn fps_smoothing_converges_to_paced_rate() {
        let mut t = Time::new();
        t.resync(0.0);
        let _ = feed(&mut t, 0.0, 60.0, 240, 60);
        assert!((t.fps - 60.0).abs() < 2.0, "fps={}", t.fps);
        let mut t2 = Time::new();
        t2.resync(0.0);
        let step = 1000.0 / 144.0;
        t2.begin_frame(0.0, 60);
        for i in 1..240 {
            t2.begin_frame(i as f64 * step, 60);
        }
        assert!((t2.fps - 48.0).abs() < 3.0, "144Hz/60 上限 → fps≈48，实际 {}", t2.fps);
    }
}