//! 2D 摄像机子系统（Rust · v1.4.0）
//!
//! 把游戏里 updateCamera / 震屏 / 冲击缩放 的数学搬进 Rust 原生内核：
//!   · 跟随：指数平滑 lerp，k = 1 - exp(-6.5·dt)（与 JS 原式同款，帧率无关）
//!   · 边界钳制：目标点钳在 [vw/2, W - vw/2] × [vh/2, H - vh/2]；视口比世界大时居中
//!   · 震屏：trauma 衰减 dt·(1.9 + 2.3·trauma)，振幅 15px × trauma；偏移由引擎随机源（SplitMix64）采样
//!   · 冲击缩放：punch 指数衰减 exp(-8·dt)，倍率 1 + 0.027·punch
//!
//! 语义与 combat.js updateCamera / addShake / addPunch、render.js 的 shx/shy/zoom 计算逐条对齐。

use crate::rng::Rng;

pub const FOLLOW_K: f64 = 6.5;
pub const TRAUMA_MAX: f64 = 1.8;
pub const PUNCH_MAX: f64 = 1.6;
pub const SHAKE_PX: f64 = 15.0;
pub const PUNCH_ZOOM: f64 = 0.027;

#[derive(Clone, Copy, Debug, Default)]
pub struct CamState {
    pub x: f64,
    pub y: f64,
    pub ox: f64,
    pub oy: f64,
    pub trauma: f64,
    pub punch: f64,
    pub zoom: f64,
}

#[derive(Clone, Debug)]
pub struct Camera {
    pub configured: bool,
    pub vw: f64,
    pub vh: f64,
    pub w: f64,
    pub h: f64,
    pub x: f64,
    pub y: f64,
    pub trauma: f64,
    pub punch: f64,
    pub ox: f64,
    pub oy: f64,
    pub steps: u64,
    pub snaps: u64,
    pub shakes: u64,
    pub punches: u64,
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

fn fmt(v: f64, digits: i32) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let m = 10f64.powi(digits);
    let r = (v * m).round() / m;
    if r == 0.0 {
        "0".to_string()
    } else {
        format!("{}", r)
    }
}

impl Camera {
    pub fn new() -> Self {
        Camera {
            configured: false,
            vw: 0.0,
            vh: 0.0,
            w: 0.0,
            h: 0.0,
            x: 0.0,
            y: 0.0,
            trauma: 0.0,
            punch: 0.0,
            ox: 0.0,
            oy: 0.0,
            steps: 0,
            snaps: 0,
            shakes: 0,
            punches: 0,
        }
    }

    /// 配置视口与摄像机视野尺寸（逻辑像素）：vw/vh = 视口在当前缩放下看到的宽高，w/h = 世界大小
    pub fn configure(&mut self, vw: f64, vh: f64, w: f64, h: f64) -> bool {
        if vw.is_finite() && vh.is_finite() && w.is_finite() && h.is_finite() && vw > 0.0 && vh > 0.0 && w > 0.0 && h > 0.0 {
            self.vw = vw;
            self.vh = vh;
            self.w = w;
            self.h = h;
            self.configured = true;
            true
        } else {
            false
        }
    }

    /// 直接落位（切场景 / 传送 / 过场外部改了相机位置后同步）
    pub fn snap(&mut self, x: f64, y: f64) {
        if x.is_finite() && y.is_finite() {
            self.x = x;
            self.y = y;
            self.snaps += 1;
        }
    }

    /// 清空震屏 / 冲击 / 偏移（新一局开始）
    pub fn reset_fx(&mut self) {
        self.trauma = 0.0;
        self.punch = 0.0;
        self.ox = 0.0;
        self.oy = 0.0;
    }

    /// 加震屏：trauma = min(1.8, trauma + v)
    pub fn shake(&mut self, v: f64) {
        if v.is_finite() && v > 0.0 {
            self.trauma = (self.trauma + v).min(TRAUMA_MAX);
            self.shakes += 1;
        }
    }

    /// 加冲击缩放：punch = min(1.6, punch + v)
    pub fn punch_add(&mut self, v: f64) {
        if v.is_finite() && v > 0.0 {
            self.punch = (self.punch + v).min(PUNCH_MAX);
            self.punches += 1;
        }
    }

    /// 每帧步进：钳制目标 → 指数平滑跟随 → 衰减 trauma / punch → 采样震动偏移。
    /// 与 JS 原实现对齐：先衰减再采样（震屏最后一次衰减到 0 时当帧偏移为 0）。
    pub fn step(&mut self, dt: f64, tx: f64, ty: f64, rng: &mut Rng) {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        let mut tx = if tx.is_finite() { tx } else { self.x };
        let mut ty = if ty.is_finite() { ty } else { self.y };
        if self.configured {
            if self.vw >= self.w {
                tx = self.w * 0.5;
            } else {
                tx = clamp(tx, self.vw * 0.5, self.w - self.vw * 0.5);
            }
            if self.vh >= self.h {
                ty = self.h * 0.5;
            } else {
                ty = clamp(ty, self.vh * 0.5, self.h - self.vh * 0.5);
            }
        }
        let k = 1.0 - (-FOLLOW_K * dt).exp();
        self.x += (tx - self.x) * k;
        self.y += (ty - self.y) * k;
        self.trauma = (self.trauma - dt * (1.9 + self.trauma * 2.3)).max(0.0);
        self.punch *= (-8.0 * dt).exp();
        if self.trauma > 0.0 {
            self.ox = (rng.next_f64() * 2.0 - 1.0) * self.trauma * SHAKE_PX;
            self.oy = (rng.next_f64() * 2.0 - 1.0) * self.trauma * SHAKE_PX;
        } else {
            self.ox = 0.0;
            self.oy = 0.0;
        }
        self.steps += 1;
    }

    pub fn zoom(&self) -> f64 {
        1.0 + self.punch * PUNCH_ZOOM
    }

    pub fn state(&self) -> CamState {
        CamState {
            x: self.x,
            y: self.y,
            ox: self.ox,
            oy: self.oy,
            trauma: self.trauma,
            punch: self.punch,
            zoom: self.zoom(),
        }
    }

    pub fn state_json(&self) -> String {
        let s = self.state();
        format!(
            "{{\"x\":{},\"y\":{},\"ox\":{},\"oy\":{},\"trauma\":{},\"punch\":{},\"zoom\":{},\"steps\":{}}}",
            fmt(s.x, 3),
            fmt(s.y, 3),
            fmt(s.ox, 3),
            fmt(s.oy, 3),
            fmt(s.trauma, 4),
            fmt(s.punch, 4),
            fmt(s.zoom, 4),
            self.steps
        )
    }

    pub fn stats_json(&self) -> String {
        format!(
            "{{\"configured\":{},\"x\":{},\"y\":{},\"ox\":{},\"oy\":{},\"trauma\":{},\"punch\":{},\"zoom\":{},\"steps\":{},\"snaps\":{},\"shakes\":{},\"punches\":{},\"vw\":{},\"vh\":{},\"w\":{},\"h\":{}}}",
            if self.configured { "true" } else { "false" },
            fmt(self.x, 3),
            fmt(self.y, 3),
            fmt(self.ox, 3),
            fmt(self.oy, 3),
            fmt(self.trauma, 4),
            fmt(self.punch, 4),
            fmt(self.zoom(), 4),
            self.steps,
            self.snaps,
            self.shakes,
            self.punches,
            fmt(self.vw, 2),
            fmt(self.vh, 2),
            fmt(self.w, 2),
            fmt(self.h, 2)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: f64) -> Rng {
        let mut r = Rng::new();
        r.seed_with(seed);
        r
    }

    #[test]
    fn follow_converges_with_exponential_lerp() {
        let mut cam = Camera::new();
        cam.configure(800.0, 600.0, 4000.0, 4000.0);
        cam.snap(1000.0, 1000.0);
        let mut r = rng(1.0);
        cam.step(0.016, 2000.0, 1000.0, &mut r);
        let k = 1.0 - (-6.5f64 * 0.016).exp();
        assert!((cam.x - (1000.0 + 1000.0 * k)).abs() < 1e-9, "x={}", cam.x);
        assert!((cam.y - 1000.0).abs() < 1e-9);
        for _ in 0..600 {
            cam.step(1.0 / 60.0, 2000.0, 1000.0, &mut r);
        }
        assert!((cam.x - 2000.0).abs() < 1e-4, "应收敛到目标: {}", cam.x);
        assert_eq!(cam.steps, 601);
        assert_eq!(cam.snaps, 1);
    }

    #[test]
    fn target_is_clamped_to_world_bounds_and_centered_when_view_larger() {
        let mut cam = Camera::new();
        cam.configure(1000.0, 700.0, 2000.0, 2000.0);
        let mut r = rng(2.0);
        // 目标在左上角外：最终应收敛到 (500, 350)
        for _ in 0..2000 {
            cam.step(1.0 / 60.0, -999.0, -999.0, &mut r);
        }
        assert!((cam.x - 500.0).abs() < 1e-3 && (cam.y - 350.0).abs() < 1e-3, "{} {}", cam.x, cam.y);
        // 目标在右下角外：收敛到 (W-500, H-350)
        for _ in 0..2000 {
            cam.step(1.0 / 60.0, 99999.0, 99999.0, &mut r);
        }
        assert!((cam.x - 1500.0).abs() < 1e-3 && (cam.y - 1650.0).abs() < 1e-3, "{} {}", cam.x, cam.y);
        // 视口比世界大：强制居中
        let mut cam2 = Camera::new();
        cam2.configure(3000.0, 4000.0, 2000.0, 2000.0);
        cam2.snap(10.0, 10.0);
        for _ in 0..4000 {
            cam2.step(1.0 / 60.0, 10.0, 10.0, &mut r);
        }
        assert!((cam2.x - 1000.0).abs() < 1e-3 && (cam2.y - 1000.0).abs() < 1e-3, "{} {}", cam2.x, cam2.y);
    }

    #[test]
    fn shake_decays_uses_engine_rng_and_stays_within_amplitude() {
        let mut cam = Camera::new();
        cam.configure(800.0, 600.0, 4000.0, 4000.0);
        cam.snap(2000.0, 2000.0);
        let mut r = rng(42.0);
        let draws0 = r.draws();
        cam.shake(1.0);
        assert_eq!(cam.trauma, 1.0);
        cam.shake(1.5);
        assert_eq!(cam.trauma, 1.8, "trauma 上限 1.8");
        cam.shake(-3.0);
        assert_eq!(cam.trauma, 1.8, "负值忽略");
        let mut max_abs = 0.0f64;
        let mut shaking_frames = 0u64;
        for _ in 0..40 {
            let t = cam.trauma;
            cam.step(1.0 / 60.0, 2000.0, 2000.0, &mut r);
            let lim = t * SHAKE_PX + 1e-9;
            assert!(cam.ox.abs() <= lim && cam.oy.abs() <= lim, "偏移不应超过振幅: {} {} vs {}", cam.ox, cam.oy, lim);
            if cam.trauma > 0.0 {
                shaking_frames += 1;
            } else {
                assert_eq!((cam.ox, cam.oy), (0.0, 0.0), "衰减到 0 后当帧偏移归零");
            }
            max_abs = max_abs.max(cam.ox.abs()).max(cam.oy.abs());
        }
        assert!(max_abs > 1.0, "应产生可见抖动: {}", max_abs);
        assert!(shaking_frames >= 5 && shaking_frames < 40, "1.8 的 trauma 会在 40 帧内衰减到 0: {}", shaking_frames);
        assert_eq!(r.draws() - draws0, shaking_frames * 2, "每帧震动中两次采样");
        assert!(cam.trauma < 0.2, "1.8 的 trauma 40 帧后应大幅衰减: {}", cam.trauma);
        // 衰减到 0 后偏移归零、不再消耗随机数
        for _ in 0..400 {
            cam.step(1.0 / 60.0, 2000.0, 2000.0, &mut r);
        }
        assert_eq!(cam.trauma, 0.0);
        assert_eq!((cam.ox, cam.oy), (0.0, 0.0));
        let d1 = r.draws();
        cam.step(1.0 / 60.0, 2000.0, 2000.0, &mut r);
        assert_eq!(r.draws(), d1, "无震屏时不抽随机数");
    }

    #[test]
    fn shake_decay_rate_matches_js() {
        let mut cam = Camera::new();
        cam.configure(800.0, 600.0, 4000.0, 4000.0);
        cam.trauma = 1.0;
        let mut r = rng(7.0);
        let dt = 0.02;
        let expect = 1.0 - dt * (1.9 + 1.0 * 2.3);
        cam.step(dt, 2000.0, 2000.0, &mut r);
        assert!((cam.trauma - expect).abs() < 1e-12, "{} vs {}", cam.trauma, expect);
    }

    #[test]
    fn punch_zoom_decays_exponentially_and_caps() {
        let mut cam = Camera::new();
        let mut r = rng(3.0);
        cam.punch_add(0.5);
        assert!((cam.zoom() - (1.0 + 0.5 * 0.027)).abs() < 1e-12);
        cam.punch_add(9.0);
        assert_eq!(cam.punch, 1.6, "punch 上限 1.6");
        cam.step(0.05, 0.0, 0.0, &mut r);
        assert!((cam.punch - 1.6 * (-8.0f64 * 0.05).exp()).abs() < 1e-12);
        cam.reset_fx();
        assert_eq!((cam.trauma, cam.punch, cam.ox, cam.oy), (0.0, 0.0, 0.0, 0.0));
        assert_eq!(cam.zoom(), 1.0);
    }

    #[test]
    fn unconfigured_camera_follows_without_clamp_and_bad_inputs_are_safe() {
        let mut cam = Camera::new();
        let mut r = rng(5.0);
        cam.snap(0.0, 0.0);
        cam.step(0.016, 100.0, 50.0, &mut r);
        assert!(cam.x > 0.0 && cam.x < 100.0 && cam.y > 0.0 && cam.y < 50.0);
        // NaN / Inf / 负 dt 不应污染状态
        let (x0, y0) = (cam.x, cam.y);
        cam.step(f64::NAN, f64::NAN, f64::INFINITY, &mut r);
        assert_eq!((cam.x, cam.y), (x0, y0));
        cam.step(-1.0, 500.0, 500.0, &mut r);
        assert_eq!((cam.x, cam.y), (x0, y0));
        assert!(!cam.configure(f64::NAN, 10.0, 10.0, 10.0));
        cam.snap(f64::NAN, 5.0);
        assert_eq!(cam.y, y0);
    }

    #[test]
    fn json_shapes_are_consistent() {
        let mut cam = Camera::new();
        cam.configure(1280.0, 720.0, 14080.0, 10240.0);
        cam.snap(3000.0, 3000.0);
        cam.shake(0.4);
        cam.punch_add(0.3);
        let mut r = rng(9.0);
        cam.step(0.016, 3100.0, 3050.0, &mut r);
        let sj = cam.state_json();
        assert!(sj.contains("\"x\":") && sj.contains("\"zoom\":") && sj.contains("\"trauma\":"), "{}", sj);
        assert_eq!(sj.matches('{').count(), sj.matches('}').count());
        let st = cam.stats_json();
        assert!(st.contains("\"configured\":true") && st.contains("\"vw\":1280") && st.contains("\"steps\":1"), "{}", st);
        assert_eq!(st.matches('{').count(), st.matches('}').count());
    }
}
