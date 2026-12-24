//! DRS 动态分辨率缩放器（Dynamic Resolution Scaler）
//! 三判据（单帧工时 / 帧间隔 / 掉帧计数）按 30 帧窗口聚合（v1.3.4 起：窗口累计到 420ms 且 ≥8 帧也提前结算，
//! 低帧率时不必苦等 30 帧——20fps 下旧逻辑一窗要 1.5s，掉到 0.55 要 9 秒以上）：
//!   · 慢：work > 预算×0.92 或 interval > 预算×1.25 或 掉帧≥3  → 降一档（-0.08；严重卡顿时 -0.14 且冷却缩到 260ms）
//!   · 快：work < 预算×0.45 且 interval < 预算×1.05 连续 2 窗 → 升一档（+0.04）；v1.6.4 起仅在本会话未降过档时允许（降档后锁定，避免反复重建画布）
//! 带预热、升降冷却、降档冷却回退（连续降档时升级所需窗口翻倍，最多 480 帧）。
//! 与 src/engine.js 的 LVEngine.drs 状态机保持一致。

#[derive(Clone, Debug)]
pub struct Drs {
    pub enabled: bool,
    pub scale: f64,
    pub min: f64,
    pub max: f64,
    pub down_step: f64,
    pub up_step: f64,
    pub window: u32,
    pub slow_work: f64,
    pub slow_interval: f64,
    pub fast_work: f64,
    pub fast_interval: f64,
    pub up_streak: u32,
    pub warmup: u32,
    pub miss_ratio: f64,
    pub miss_min: u32,
    pub cooldown_down: f64,
    pub cooldown_up: f64,
    pub up_backoff_ms: f64,
    pub up_streak_max: u32,
    /// 窗口最长时长（ms）：累计帧间隔达到它就提前结算（不再死等 30 帧）——v1.3.4
    pub window_ms: f64,
    /// 窗口最少帧数（提前结算的下限，避免 1~2 帧抖动就触发降档）
    pub window_min_n: u32,
    /// 降档后锁定（v1.6.4）：一旦发生过降档，本次会话不再自动升档。
    /// 升档会触发 resizeView → 画布重建 + 背景/静态层/后期层整屏重烘；在临界设备上「升一档→超时→再降档」
    /// 会让画面周期性卡顿。改为只降不升，显式 drs.reset()（改画质/帧率/关开 DRS）才解锁。
    pub hold_after_drop: bool,
    /// 严重卡顿判据：帧间隔 > 预算×severe_interval 或 工时 > 预算×severe_work → 大步降档 + 短冷却 ——v1.3.4
    pub severe_interval: f64,
    pub severe_work: f64,
    pub down_step_severe: f64,
    pub cooldown_down_severe: f64,

    // —— 运行态 ——
    pub n: u32,
    pub work: f64,
    pub interval: f64,
    pub win_ms: f64,
    pub miss: u32,
    pub cool_until: f64,
    pub fast_streak: u32,
    pub need_streak: u32,
    pub last_drop_at: f64,
    pub warmup_left: u32,
    pub downs: u32,
    pub ups: u32,
    pub last_reason: String,
}

impl Default for Drs {
    fn default() -> Self {
        Self::new()
    }
}

impl Drs {
    pub fn new() -> Self {
        let up_streak = 2;
        let warmup = 12;
        Drs {
            enabled: true,
            scale: 1.0,
            min: 0.85,
            max: 1.0,
            down_step: 0.08,
            up_step: 0.04,
            window: 30,
            slow_work: 0.92,
            slow_interval: 1.25,
            fast_work: 0.45,
            fast_interval: 1.05,
            up_streak,
            warmup,
            miss_ratio: 1.25,
            miss_min: 3,
            cooldown_down: 900.0,
            cooldown_up: 3500.0,
            up_backoff_ms: 15000.0,
            up_streak_max: 480,
            window_ms: 420.0,
            window_min_n: 8,
            hold_after_drop: false,
            severe_interval: 1.9,
            severe_work: 1.5,
            down_step_severe: 0.14,
            cooldown_down_severe: 260.0,
            n: 0,
            work: 0.0,
            interval: 0.0,
            win_ms: 0.0,
            miss: 0,
            cool_until: 0.0,
            fast_streak: 0,
            need_streak: up_streak,
            last_drop_at: 0.0,
            warmup_left: warmup,
            downs: 0,
            ups: 0,
            last_reason: String::from("初始 ×1.00（40ms 预算）"),
        }
    }

    /// 帧预算（ms）：帧率上限低于 60 时按上限算，否则按 60fps 的 16.7ms。
    pub fn budget(&self, fps_cap: i32) -> f64 {
        let cap = if fps_cap > 0 && fps_cap < 60 { fps_cap as f64 } else { 60.0 };
        1000.0 / cap
    }

    /// 只在 gameplay 场景且 appState === 'playing' 时生效。
    pub fn active(&self, scene_gameplay: bool, playing: bool) -> bool {
        self.enabled && scene_gameplay && playing
    }

    /// 重置到 ×1.00；返回 true 表示重置前不是 1（调用方需要 resizeView）。
    pub fn reset(&mut self) -> bool {
        let was = if self.enabled { self.scale } else { 1.0 };
        self.scale = 1.0;
        self.n = 0;
        self.work = 0.0;
        self.interval = 0.0;
        self.win_ms = 0.0;
        self.miss = 0;
        self.cool_until = 0.0;
        self.fast_streak = 0;
        self.need_streak = self.up_streak;
        self.last_drop_at = 0.0;
        self.warmup_left = self.warmup;
        self.hold_after_drop = false;
        (was - 1.0).abs() > 1e-9
    }

    /// 喂入一帧的工时 work_ms 与帧间隔 interval_ms；返回 true 表示缩放档位发生了变化（需要 resizeView）。
    pub fn feed(&mut self, now: f64, work_ms: f64, interval_ms: f64, fps_cap: i32, active: bool) -> bool {
        let budget = self.budget(fps_cap);
        self.feed_budget(now, work_ms, interval_ms, budget, active)
    }

    /// v1.8.7：按真实整拍帧预算（ms）喂入 DRS —— 与帧节拍对齐后的 fixed 步长一致，
    /// 避免 144Hz 屏 48 FPS 整拍（20.83ms）被旧 16.7ms 预算误判为慢帧而反复降分辨率。
    pub fn feed_budget(&mut self, now: f64, work_ms: f64, interval_ms: f64, budget: f64, active: bool) -> bool {
        if !active {
            self.n = 0;
            self.work = 0.0;
            self.interval = 0.0;
            self.win_ms = 0.0;
            self.miss = 0;
            return false;
        }
        // 页面切前台 / 长卡顿产生的异常间隔直接丢弃
        if !(work_ms >= 0.0) || !(interval_ms > 0.0) || interval_ms > 150.0 {
            self.n = 0;
            self.work = 0.0;
            self.interval = 0.0;
            self.win_ms = 0.0;
            self.miss = 0;
            return false;
        }
        if self.warmup_left > 0 {
            self.warmup_left -= 1;
            return false;
        }
        self.work += work_ms;
        self.interval += interval_ms;
        self.win_ms += interval_ms;
        self.n += 1;
        if interval_ms > budget * self.miss_ratio {
            self.miss += 1;
        }
        // v1.3.4：30 帧上限 或 累计 ≥ window_ms 且 ≥ window_min_n 帧 → 结算（低帧率下提前反应）
        if self.n < self.window && !(self.n >= self.window_min_n && self.win_ms >= self.window_ms) {
            return false;
        }
        let work = self.work / self.n as f64;
        let interval = self.interval / self.n as f64;
        let miss = self.miss;
        self.work = 0.0;
        self.interval = 0.0;
        self.win_ms = 0.0;
        self.n = 0;
        self.miss = 0;

        let slow = work > budget * self.slow_work || interval > budget * self.slow_interval || miss >= self.miss_min;
        let fast = work < budget * self.fast_work && interval < budget * self.fast_interval;
        // 严重卡顿（例如 20fps = 间隔 50ms > 预算×1.9）：大步降档 + 短冷却，1~2 秒内把分辨率压到能跑的范围
        let severe = interval > budget * self.severe_interval || work > budget * self.severe_work;
        self.fast_streak = if fast { self.fast_streak + 1 } else { 0 };
        let mut changed = false;
        if slow && self.scale > self.min + 1e-6 && now >= self.cool_until {
            // 连续降档 → 升级所需窗口翻倍（迟滞，避免刚升就掉）
            self.need_streak = if now - self.last_drop_at < self.up_backoff_ms {
                std::cmp::min(self.up_streak_max, self.need_streak * 2)
            } else {
                self.up_streak
            };
            self.last_drop_at = now;
            let step = if severe { self.down_step_severe } else { self.down_step };
            self.scale = f64::max(self.min, ((self.scale - step) * 100.0).round() / 100.0);
            self.cool_until = now + if severe { self.cooldown_down_severe } else { self.cooldown_down };
            self.downs += 1;
            self.hold_after_drop = true;
            self.fast_streak = 0;
            self.last_reason = format!("slow {:.1}ms / 间隔 {:.1}ms / 掉帧 {}{}", work, interval, miss, if severe { " / 严重" } else { "" });
            changed = true;
        } else if fast && !self.hold_after_drop && self.fast_streak >= self.need_streak && self.scale < self.max - 1e-6 && now >= self.cool_until {
            self.scale = f64::min(self.max, ((self.scale + self.up_step) * 100.0).round() / 100.0);
            self.cool_until = now + self.cooldown_up;
            self.ups += 1;
            self.fast_streak = 0;
            self.last_reason = format!("fast {:.1}ms / 间隔 {:.1}ms", work, interval);
            changed = true;
        }
        changed
    }

    /// 便于 Java/JS 侧展示的预算（当前 scale 下每帧工时预算 ms）
    pub fn budget_ms(&self, fps_cap: i32) -> f64 {
        self.budget(fps_cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warm(d: &mut Drs, now: &mut f64) {
        // 跳过 warmup 窗口（12 帧）
        for _ in 0..12 {
            *now += 16.7;
            d.feed(*now, 5.0, 16.7, 0, true);
        }
    }

    #[test]
    fn default_state_is_unity_and_warmup() {
        let d = Drs::new();
        assert_eq!(d.scale, 1.0);
        assert!(d.enabled);
        assert_eq!(d.warmup_left, 12);
        assert!((d.budget(0) - 1000.0 / 60.0).abs() < 1e-9);
        assert!((d.budget(30) - 1000.0 / 30.0).abs() < 1e-9);
        assert!((d.budget(120) - 1000.0 / 60.0).abs() < 1e-9, ">60 的 cap 按 60 算");
    }

    #[test]
    fn slow_window_drops_one_step_and_honours_cooldown() {
        let mut d = Drs::new();
        let mut now = 0.0;
        // warmup 12 帧 + window 30 帧慢帧
        for _ in 0..12 {
            now += 16.7;
            assert!(!d.feed(now, 20.0, 16.7, 0, true));
        }
        let mut changes = 0;
        for _ in 0..30 {
            now += 16.7;
            if d.feed(now, 20.0, 16.7, 0, true) {
                changes += 1;
            }
        }
        assert_eq!(changes, 1, "第一个 30 帧慢窗口应降一档");
        assert!((d.scale - 0.92).abs() < 1e-9);
        assert_eq!(d.downs, 1);
        // 冷却 900ms 内的下一个慢窗口不应再降
        for _ in 0..30 {
            now += 16.7;
            assert!(!d.feed(now, 20.0, 16.7, 0, true), "冷却期内不应降档");
        }
        assert!((d.scale - 0.92).abs() < 1e-9);
    }

    #[test]
    fn drops_to_floor_and_not_below() {
        let mut d = Drs::new();
        let mut now = 0.0;
        warm(&mut d, &mut now);
        for _ in 0..40 {
            for _ in 0..30 {
                now += 16.7;
                d.feed(now, 30.0, 16.7, 0, true);
            }
            now += 1000.0; // 越过冷却
        }
        assert!((d.scale - 0.85).abs() < 1e-9, "最小 0.85，实际 {}", d.scale);
        // v1.8.10：下限提到 0.85 后，严重卡顿大步降档 0.14 两次即触底（0.86 → 0.85）
        assert_eq!(d.downs, 2);
    }

    #[test]
    fn low_fps_drops_fast_with_time_window() {
        // v1.3.4：20fps（间隔 50ms、工时 14ms）——旧逻辑一窗 30 帧 = 1.5s、要 6 窗 9 秒才到 0.55；
        // 新逻辑 420ms 时间窗 + 严重卡顿大步降档：2.5 秒内至少降 4 档到 ≤0.72。
        let mut d = Drs::new();
        let mut now = 0.0;
        warm(&mut d, &mut now);
        for _ in 0..50 {
            now += 50.0;
            d.feed(now, 14.0, 50.0, 0, true);
        }
        assert!(d.downs >= 2, "20fps 持续 2.5s 应至少降 2 档，实际 {}", d.downs);
        assert!(d.scale <= 0.86 + 1e-9, "应已降到下限附近，实际 {}", d.scale);
        assert!(d.last_reason.contains("严重"), "严重卡顿应被标记：{}", d.last_reason);
    }

    #[test]
    fn fast_windows_raise_after_backoff() {
        let mut d = Drs::new();
        d.scale = 0.84;
        let mut now = 0.0;
        warm(&mut d, &mut now);
        // 升档冷却已过（cool_until 0）
        let mut changed = false;
        for _ in 0..(30 * 2) {
            now += 16.7;
            changed = d.feed(now, 3.0, 16.7, 0, true) || changed;
        }
        assert!(changed, "两窗快帧应升档");
        assert!((d.scale - 0.88).abs() < 1e-9);
        assert_eq!(d.ups, 1);
    }

    #[test]
    fn no_upscale_after_drop_until_reset() {
        // v1.6.4：降档后保持单向收敛 —— 即使之后帧率恢复也不自动升档（避免反复 resize 重烘）；显式 reset 后解锁
        let mut d = Drs::new();
        let mut now = 0.0;
        warm(&mut d, &mut now);
        // 制造一次降档
        for _ in 0..30 {
            now += 16.7;
            d.feed(now, 20.0, 16.7, 0, true);
        }
        assert_eq!(d.downs, 1);
        let low = d.scale;
        assert!(d.hold_after_drop);
        // 之后长时间快帧（越过所有冷却与退避）也不应升档
        for _ in 0..400 {
            now += 16.7;
            d.feed(now, 2.0, 16.7, 0, true);
        }
        assert!((d.scale - low).abs() < 1e-9, "降档后不应自动升档：{} → {}", low, d.scale);
        assert_eq!(d.ups, 0);
        // 显式 reset 回到 1× 并解锁
        assert!(d.reset());
        assert!(!d.hold_after_drop);
        assert!((d.scale - 1.0).abs() < 1e-9);
    }

    #[test]
    fn inactive_resets_window_and_ignores() {
        let mut d = Drs::new();
        let mut now = 0.0;
        warm(&mut d, &mut now);
        for _ in 0..30 {
            now += 16.7;
            d.feed(now, 30.0, 16.7, 0, true);
        }
        assert!(d.scale < 1.0);
        // 非 gameplay（例如回大厅）不再降档，并清空窗口
        for _ in 0..200 {
            now += 16.7;
            assert!(!d.feed(now, 40.0, 16.7, 0, false));
        }
        assert_eq!(d.n, 0);
    }

    #[test]
    fn abnormal_interval_is_discarded() {
        let mut d = Drs::new();
        let mut now = 0.0;
        warm(&mut d, &mut now);
        for _ in 0..30 {
            now += 16.7;
            assert!(!d.feed(now, 20.0, 200.0, 0, true), ">150ms 的间隔被丢弃");
        }
        assert_eq!(d.n, 0);
        assert_eq!(d.scale, 1.0);
    }

    #[test]
    fn reset_reports_resize() {
        let mut d = Drs::new();
        assert!(!d.reset(), "本来就在 1.0，不需要 resize");
        d.scale = 0.76;
        assert!(d.reset());
        assert_eq!(d.scale, 1.0);
        d.enabled = false;
        d.scale = 0.76;
        assert!(!d.reset(), "禁用时重置不触发 resize");
    }

    #[test]
    fn backoff_doubles_need_streak() {
        let mut d = Drs::new();
        d.scale = 0.9; // v1.8.10：下限 0.85，需高于下限才能触发降档
        let mut now = 0.0;
        warm(&mut d, &mut now);
        // 先降一次（记录 last_drop_at）
        d.work = 0.0;
        d.interval = 0.0;
        d.n = 0;
        d.window = 1;
        d.cool_until = 0.0;
        now += 100.0;
        d.feed(now, 30.0, 16.7, 0, true);
        let ns1 = d.need_streak;
        assert_eq!(ns1, 4, "窗口内降档后立即再降 → need_streak 翻倍到 4");
        d.window = 30;
    }
}