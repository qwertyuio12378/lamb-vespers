//! 补间动画与缓动（v1.5.0）
//!
//! 引擎级 Tween 池：与具体渲染解耦，任何数值（位置 / 透明度 / 缩放 / 镜头参数 / UI 进度）都可以驱动。
//!   · 14 种标准缓动（linear / quad / cubic / quart / sine / expo / back / elastic / bounce / circ）
//!   · 延迟（delay）、往返（yoyo）、循环次数（loops：0 单次、n 额外重复 n 次、-1 无限）
//!   · 单帧可跨越多趟（溢出时间连续结算，不会丢进度）
//!   · 取消：按 id / 按分组（group）/ 全部；已完成补间在下一次 start 时回收槽位
//!   · 无堆分配热路径：tick 只扫活跃补间

pub const MAX_TWEENS: usize = 512;
pub const EASE_COUNT: i32 = 14;
/// 无限循环
pub const LOOP_INF: i32 = -1;
/// 单帧内单补间最多连续结算的趟数（防止 dur 极小 + dt 极大时死循环）
const MAX_LAP_STEPS: i32 = 64;

/// 缓动名称 → 序号（0..13），未知返回 -1
pub fn ease_index(name: &str) -> i32 {
    match name {
        "linear" => 0,
        "quadIn" => 1,
        "quadOut" => 2,
        "quadInOut" => 3,
        "cubicIn" => 4,
        "cubicOut" => 5,
        "cubicInOut" => 6,
        "quartOut" => 7,
        "sineInOut" => 8,
        "expoOut" => 9,
        "backOut" => 10,
        "elasticOut" => 11,
        "bounceOut" => 12,
        "circOut" => 13,
        _ => -1,
    }
}

/// 缓动求值：t ∈ [0,1]（越界 / 非有限自动钳制）；ease 非法按 linear。t=0 → 0，t=1 → 1（back/elastic 中途可越界，端点仍为 0/1）。
pub fn ease(ease_id: i32, t: f64) -> f64 {
    let t = if t.is_nan() {
        0.0
    } else if t <= 0.0 {
        0.0
    } else if t >= 1.0 {
        1.0
    } else {
        t
    };
    match ease_id {
        1 => t * t,
        2 => 1.0 - (1.0 - t) * (1.0 - t),
        3 => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                let u = -2.0 * t + 2.0;
                1.0 - u * u / 2.0
            }
        }
        4 => t * t * t,
        5 => {
            let u = 1.0 - t;
            1.0 - u * u * u
        }
        6 => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                let u = -2.0 * t + 2.0;
                1.0 - u * u * u / 2.0
            }
        }
        7 => {
            let u = 1.0 - t;
            1.0 - u * u * u * u
        }
        8 => -((std::f64::consts::PI * t).cos() - 1.0) / 2.0,
        9 => {
            if t >= 1.0 {
                1.0
            } else {
                1.0 - 2f64.powf(-10.0 * t)
            }
        }
        10 => {
            // backOut（c1 = 1.70158）：中段越过终点再回弹
            let c1 = 1.70158f64;
            let c3 = c1 + 1.0;
            let u = t - 1.0;
            1.0 + c3 * u * u * u + c1 * u * u
        }
        11 => {
            // elasticOut
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                let c4 = (2.0 * std::f64::consts::PI) / 3.0;
                2f64.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c4).sin() + 1.0
            }
        }
        12 => {
            // bounceOut
            let n1 = 7.5625f64;
            let d1 = 2.75f64;
            if t < 1.0 / d1 {
                n1 * t * t
            } else if t < 2.0 / d1 {
                let u = t - 1.5 / d1;
                n1 * u * u + 0.75
            } else if t < 2.5 / d1 {
                let u = t - 2.25 / d1;
                n1 * u * u + 0.9375
            } else {
                let u = t - 2.625 / d1;
                n1 * u * u + 0.984375
            }
        }
        13 => 1.0 - (1.0 - t * t).sqrt(),
        _ => t,
    }
}

#[derive(Clone, Debug)]
pub struct Tween {
    pub id: u32,
    pub group: i32,
    pub from: f64,
    pub to: f64,
    pub dur: f64,
    pub delay: f64,
    pub ease: i32,
    pub yoyo: bool,
    /// 0 = 单次；n = 额外重复 n 趟（yoyo 时 1 趟 = 去 + 回）；-1 = 无限
    pub loops: i32,
    /// 当前趟内已过时间 0..=dur
    pub t: f64,
    /// 剩余延迟（>0 表示尚未开始；期间 value 保持 from）
    pub wait: f64,
    /// +1 正向 / -1 往返返程
    pub dir: i32,
    /// 已完成的完整循环次数（yoyo 完成「去+回」记 1 次）
    pub loop_done: i32,
    pub value: f64,
    pub done: bool,
}

impl Tween {
    /// 当前趟的进度比例 0..=1（考虑方向）
    pub fn progress(&self) -> f64 {
        if self.dur <= 0.0 {
            return 1.0;
        }
        let r = (self.t / self.dur).clamp(0.0, 1.0);
        if self.dir >= 0 {
            r
        } else {
            1.0 - r
        }
    }

    /// 由当前状态计算 value
    fn eval(&mut self) {
        if self.wait > 0.0 {
            self.value = self.from;
            return;
        }
        let r = self.progress();
        let e = ease(self.ease, r);
        self.value = if self.dir >= 0 {
            self.from + (self.to - self.from) * e
        } else {
            self.to + (self.from - self.to) * e
        };
    }

    /// 前进一步（remaining 为可用时间），返回是否到达终点（done）
    fn advance(&mut self, mut rem: f64) -> bool {
        if self.done {
            return true;
        }
        if self.wait > 0.0 {
            if rem < self.wait {
                self.wait -= rem;
                self.value = self.from;
                return false;
            }
            rem -= self.wait;
            self.wait = 0.0;
        }
        let mut guard = 0;
        loop {
            guard += 1;
            let need = if self.dir >= 0 {
                self.dur - self.t
            } else {
                self.t
            };
            if rem < need - 1e-12 {
                self.t += if self.dir >= 0 { rem } else { -rem };
                self.eval();
                return false;
            }
            // 到达本趟终点
            rem -= need.max(0.0);
            if self.dir >= 0 {
                self.t = self.dur;
                if self.yoyo {
                    // 转向返程（不记完成，回到起点才算一次完整循环）
                    self.dir = -1;
                    self.eval();
                    if guard >= MAX_LAP_STEPS {
                        return false;
                    }
                    continue;
                }
                self.loop_done += 1;
                if self.loops == LOOP_INF || self.loop_done <= self.loops {
                    self.t = 0.0;
                    self.dir = 1;
                    if guard >= MAX_LAP_STEPS {
                        self.eval();
                        return false;
                    }
                    continue;
                }
                self.done = true;
                self.value = self.to;
                return true;
            } else {
                self.t = 0.0;
                self.loop_done += 1;
                self.dir = 1;
                if self.loops == LOOP_INF || self.loop_done <= self.loops {
                    self.eval();
                    if guard >= MAX_LAP_STEPS {
                        return false;
                    }
                    continue;
                }
                self.done = true;
                self.value = self.from; // 往返结束停在起点
                return true;
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AnimStats {
    pub active: usize,
    pub total: usize,
    pub started: u64,
    pub finished: u64,
    pub cancelled: u64,
}

#[derive(Clone, Debug)]
pub struct AnimSystem {
    pub tweens: Vec<Tween>,
    next_id: u32,
    pub total_started: u64,
    pub total_finished: u64,
    pub total_cancelled: u64,
    pub ticks: u64,
}

impl Default for AnimSystem {
    fn default() -> Self {
        Self::new()
    }
}

fn finite(v: f64) -> bool {
    v.is_finite()
}

fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let r = (v * 10000.0).round() / 10000.0;
    if r == 0.0 {
        "0".to_string()
    } else {
        format!("{}", r)
    }
}

impl AnimSystem {
    pub fn new() -> Self {
        AnimSystem { tweens: Vec::new(), next_id: 1, total_started: 0, total_finished: 0, total_cancelled: 0, ticks: 0 }
    }

    fn prune_done(&mut self) {
        self.tweens.retain(|t| !t.done);
    }

    fn active_count(&self) -> usize {
        self.tweens.iter().filter(|t| !t.done).count()
    }

    /// 新建补间：返回 id（>=1）或 -1（失败：参数非法 / 池满）。
    /// from/to/dur 必须有限，dur > 0；ease 越界回退 0；delay < 0 → 0；loops < -1 → -1。
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, from: f64, to: f64, dur: f64, ease_id: i32, delay: f64, yoyo: bool, loops: i32, group: i32) -> i32 {
        if !finite(from) || !finite(to) || !finite(dur) || dur <= 0.0 || !finite(delay) {
            return -1;
        }
        self.prune_done();
        if self.active_count() >= MAX_TWEENS {
            return -1;
        }
        let ez = if (0..EASE_COUNT).contains(&ease_id) { ease_id } else { 0 };
        let delay = if delay > 0.0 { delay } else { 0.0 };
        let loops = if loops < LOOP_INF { LOOP_INF } else { loops };
        let mut id = self.next_id;
        if id == 0 {
            id = 1;
        }
        // 保证活动 id 不重复（极端回绕时线性探测）
        while self.tweens.iter().any(|t| t.id == id) {
            id = id.wrapping_add(1);
            if id == 0 {
                id = 1;
            }
        }
        self.next_id = id.wrapping_add(1);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let tw = Tween {
            id,
            group,
            from,
            to,
            dur,
            delay,
            ease: ez,
            yoyo,
            loops,
            t: 0.0,
            wait: delay,
            dir: 1,
            loop_done: 0,
            value: from,
            done: false,
        };
        self.tweens.push(tw);
        self.total_started += 1;
        id as i32
    }

    /// 推进 dt 秒：返回本次推进中「刚完成」的补间数量；返回活跃补间总数通过 active() 取
    pub fn tick(&mut self, dt: f64) -> i32 {
        self.ticks += 1;
        if !finite(dt) || dt <= 0.0 {
            return 0;
        }
        let mut finished_now = 0;
        for tw in self.tweens.iter_mut() {
            if tw.done {
                continue;
            }
            if tw.advance(dt) {
                finished_now += 1;
            }
        }
        if finished_now > 0 {
            self.total_finished += finished_now as u64;
        }
        finished_now
    }

    fn find(&self, id: i32) -> Option<&Tween> {
        if id < 0 {
            return None;
        }
        let id = id as u32;
        self.tweens.iter().find(|t| t.id == id)
    }

    /// 当前值；id 不存在返回 None
    pub fn value(&self, id: i32) -> Option<f64> {
        self.find(id).map(|t| t.value)
    }

    /// 当前趟进度 0..1（未开始为 0，完成按终点方向为 1/0）；不存在返回 None
    pub fn progress(&self, id: i32) -> Option<f64> {
        self.find(id).map(|t| if t.wait > 0.0 { 0.0 } else { t.progress() })
    }

    /// 状态：1 已完成 / 0 进行中 / -1 不存在
    pub fn done(&self, id: i32) -> i32 {
        match self.find(id) {
            Some(t) => {
                if t.done {
                    1
                } else {
                    0
                }
            }
            None => -1,
        }
    }

    /// 取消单个：1 成功 / 0 不存在
    pub fn cancel(&mut self, id: i32) -> i32 {
        if id < 0 {
            return 0;
        }
        let id = id as u32;
        let before = self.tweens.len();
        let was_active = self.tweens.iter().any(|t| t.id == id && !t.done);
        self.tweens.retain(|t| t.id != id);
        if self.tweens.len() != before {
            if was_active {
                self.total_cancelled += 1;
            }
            1
        } else {
            0
        }
    }

    /// 取消某分组（group==0 表示无分组，忽略返回 0）的全部补间；返回取消数量
    pub fn cancel_group(&mut self, group: i32) -> i32 {
        if group == 0 {
            return 0;
        }
        let before = self.tweens.len();
        let active_before = self.tweens.iter().filter(|t| t.group == group && !t.done).count();
        self.tweens.retain(|t| t.group != group);
        let removed = before - self.tweens.len();
        self.total_cancelled += active_before as u64;
        removed as i32
    }

    /// 取消全部（含已完成未回收）；返回取消的活动补间数量
    pub fn cancel_all(&mut self) -> i32 {
        let active = self.active_count();
        self.tweens.clear();
        self.total_cancelled += active as u64;
        active as i32
    }

    /// 活跃（未完成）补间数
    pub fn active(&self) -> i32 {
        self.active_count() as i32
    }

    pub fn stats(&self) -> AnimStats {
        AnimStats {
            active: self.active_count(),
            total: self.tweens.len(),
            started: self.total_started,
            finished: self.total_finished,
            cancelled: self.total_cancelled,
        }
    }

    pub fn stats_json(&self) -> String {
        let s = self.stats();
        format!(
            "{{\"active\":{},\"total\":{},\"started\":{},\"finished\":{},\"cancelled\":{},\"ticks\":{},\"capacity\":{},\"eases\":{}}}",
            s.active, s.total, s.started, s.finished, s.cancelled, self.ticks, MAX_TWEENS, EASE_COUNT
        )
    }

    /// 活跃 + 已完成（未回收）补间明细
    pub fn dump_json(&self) -> String {
        let mut out = String::from("{\"tweens\":[");
        for (i, t) in self.tweens.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"id\":{},\"group\":{},\"value\":{},\"from\":{},\"to\":{},\"t\":{},\"dur\":{},\"p\":{},\"ease\":{},\"dir\":{},\"loop\":{},\"loops\":{},\"yoyo\":{},\"done\":{}}}",
                t.id,
                t.group,
                fmt_num(t.value),
                fmt_num(t.from),
                fmt_num(t.to),
                fmt_num(t.t),
                fmt_num(t.dur),
                fmt_num(if t.wait > 0.0 { 0.0 } else { t.progress() }),
                t.ease,
                t.dir,
                t.loop_done,
                t.loops,
                if t.yoyo { "true" } else { "false" },
                if t.done { "true" } else { "false" }
            ));
        }
        out.push_str("]}");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, eps: f64) {
        assert!((a - b).abs() <= eps, "{} vs {} (eps {})", a, b, eps);
    }

    #[test]
    fn ease_names_and_endpoints() {
        let names = ["linear", "quadIn", "quadOut", "quadInOut", "cubicIn", "cubicOut", "cubicInOut", "quartOut", "sineInOut", "expoOut", "backOut", "elasticOut", "bounceOut", "circOut"];
        for (i, n) in names.iter().enumerate() {
            assert_eq!(ease_index(n), i as i32);
            approx(ease(i as i32, 0.0), 0.0, 1e-12);
            approx(ease(i as i32, 1.0), 1.0, 1e-9);
            // 越界 / 非有限钳制
            approx(ease(i as i32, -5.0), 0.0, 1e-12);
            approx(ease(i as i32, 9.0), 1.0, 1e-9);
            approx(ease(i as i32, f64::NAN), 0.0, 1e-12);
            approx(ease(i as i32, f64::INFINITY), 1.0, 1e-9);
        }
        assert_eq!(ease_index("nope"), -1);
        // 未知 ease 序号回退 linear
        approx(ease(99, 0.37), 0.37, 1e-12);
    }

    #[test]
    fn ease_known_values() {
        approx(ease(0, 0.25), 0.25, 1e-12);
        approx(ease(1, 0.5), 0.25, 1e-12);
        approx(ease(2, 0.5), 0.75, 1e-12);
        approx(ease(3, 0.25), 0.125, 1e-12);
        approx(ease(3, 0.75), 0.875, 1e-12);
        approx(ease(4, 0.5), 0.125, 1e-12);
        approx(ease(5, 0.5), 0.875, 1e-12);
        approx(ease(6, 0.25), 0.0625, 1e-12);
        approx(ease(6, 0.75), 0.9375, 1e-12);
        approx(ease(7, 0.5), 0.9375, 1e-12);
        approx(ease(8, 0.5), 0.5, 1e-12);
        approx(ease(9, 0.5), 1.0 - 2f64.powf(-5.0), 1e-12);
        approx(ease(10, 0.5), 1.087_697_5, 1e-6); // backOut 中点越界 >1
        approx(ease(11, 0.5), 1.015_625_9, 1e-5);
        approx(ease(12, 0.5), 0.765_625, 1e-12);
        approx(ease(13, 0.5), 1.0 - (0.75f64).sqrt(), 1e-12);
    }

    #[test]
    fn single_tween_lifecycle() {
        let mut a = AnimSystem::new();
        let id = a.start(0.0, 10.0, 1.0, 0, 0.0, false, 0, 0);
        assert_eq!(id, 1);
        assert_eq!(a.active(), 1);
        assert_eq!(a.done(id), 0);
        assert_eq!(a.tick(0.25), 0);
        approx(a.value(id).unwrap(), 2.5, 1e-12);
        approx(a.progress(id).unwrap(), 0.25, 1e-12);
        assert_eq!(a.tick(0.25), 0);
        approx(a.value(id).unwrap(), 5.0, 1e-12);
        assert_eq!(a.tick(0.5), 1);
        assert_eq!(a.done(id), 1);
        approx(a.value(id).unwrap(), 10.0, 1e-12);
        assert_eq!(a.active(), 0);
        assert_eq!(a.tick(1.0), 0);
        // 已完成补间保留终值直到被回收
        approx(a.value(id).unwrap(), 10.0, 1e-12);
        // 下一次 start 回收槽位
        let id2 = a.start(0.0, 1.0, 0.5, 0, 0.0, false, 0, 0);
        assert_eq!(id2, 2);
        assert_eq!(a.value(id), None);
        let s = a.stats();
        assert_eq!(s.active, 1);
        assert_eq!(s.started, 2);
        assert_eq!(s.finished, 1);
    }

    #[test]
    fn delay_holds_start_value() {
        let mut a = AnimSystem::new();
        let id = a.start(5.0, 15.0, 1.0, 0, 0.4, false, 0, 0);
        a.tick(0.1);
        approx(a.value(id).unwrap(), 5.0, 1e-12);
        approx(a.progress(id).unwrap(), 0.0, 1e-12);
        a.tick(0.35); // 越过了延迟 0.05s → 已推进 0.05/1
        approx(a.value(id).unwrap(), 5.5, 1e-9);
        approx(a.progress(id).unwrap(), 0.05, 1e-9);
        assert_eq!(a.done(id), 0);
        assert_eq!(a.tick(0.95), 1);
        approx(a.value(id).unwrap(), 15.0, 1e-12);
    }

    #[test]
    fn yoyo_and_loops() {
        let mut a = AnimSystem::new();
        // yoyo + loops=1：去 0→10、回 10→0、再去、再回 → 共 4 趟
        let id = a.start(0.0, 10.0, 1.0, 0, 0.0, true, 1, 7);
        a.tick(0.5);
        approx(a.value(id).unwrap(), 5.0, 1e-12);
        a.tick(0.75); // 0.5→1.0 正向到 10，返程走 0.25 → t=0.75 → progress = 1-0.75 = 0.25 → value = 10 + (0-10)*0.25 = 7.5
        approx(a.value(id).unwrap(), 7.5, 1e-9);
        assert_eq!(a.done(id), 0);
        a.tick(2.0); // 返程剩 0.75 到 0（完成 1 轮 loop_done=1）→ 正向 1.0 到 10（dir 翻 -1）→ 返程 0.25 → 又回到 t=0.75 / value=7.5
        approx(a.value(id).unwrap(), 7.5, 1e-9);
        assert_eq!(a.done(id), 0);
        assert_eq!(a.tick(0.8), 1); // 返程剩 0.75 回到起点 → loop_done=2 > loops=1 → done，停在 from
        approx(a.value(id).unwrap(), 0.0, 1e-12);
        assert_eq!(a.tick(5.0), 0);
    }

    #[test]
    fn non_yoyo_loop_and_infinite() {
        let mut a = AnimSystem::new();
        let id = a.start(0.0, 4.0, 1.0, 0, 0.0, false, 2, 0); // 共 3 趟
        a.tick(1.0);
        approx(a.value(id).unwrap(), 0.0, 1e-12); // 第 1 趟结束立即回到起点开始第 2 趟
        assert_eq!(a.done(id), 0);
        a.tick(1.5); // 第 2 趟完成（loop_done=2）→ 第 3 趟走到一半
        approx(a.value(id).unwrap(), 2.0, 1e-9);
        assert_eq!(a.done(id), 0);
        assert_eq!(a.tick(1.0), 1); // 第 3 趟完成（loop_done=3 > loops=2）→ done
        assert_eq!(a.done(id), 1);
        approx(a.value(id).unwrap(), 4.0, 1e-12);
        // 无限循环：永不完结
        let inf = a.start(0.0, 1.0, 0.25, 0, 0.0, false, -1, 0);
        assert_eq!(a.tick(10.0), 0);
        assert_eq!(a.done(inf), 0);
        assert_eq!(a.active(), 1);
    }

    #[test]
    fn zero_dt_and_bad_args() {
        let mut a = AnimSystem::new();
        assert_eq!(a.start(0.0, 1.0, 0.0, 0, 0.0, false, 0, 0), -1);
        assert_eq!(a.start(0.0, 1.0, -1.0, 0, 0.0, false, 0, 0), -1);
        assert_eq!(a.start(f64::NAN, 1.0, 1.0, 0, 0.0, false, 0, 0), -1);
        assert_eq!(a.start(0.0, f64::INFINITY, 1.0, 0, 0.0, false, 0, 0), -1);
        assert_eq!(a.start(0.0, 1.0, 1.0, 0, f64::NAN, false, 0, 0), -1);
        let id = a.start(0.0, 1.0, 1.0, 99, -3.0, false, 0, 0); // ease 越界→linear，负延迟→0
        assert!(id > 0);
        assert_eq!(a.tick(0.0), 0);
        assert_eq!(a.tick(f64::NAN), 0);
        assert_eq!(a.tick(-1.0), 0);
        a.tick(0.5);
        approx(a.value(id).unwrap(), 0.5, 1e-12);
        assert_eq!(a.value(9999), None);
        assert_eq!(a.progress(9999), None);
        assert_eq!(a.done(-1), -1);
    }

    #[test]
    fn cancel_paths_and_capacity() {
        let mut a = AnimSystem::new();
        let ids: Vec<i32> = (0..MAX_TWEENS as i32).map(|i| a.start(0.0, 1.0, 10.0, 0, 0.0, false, 0, if i % 2 == 0 { 3 } else { 4 })).collect();
        assert!(ids.iter().all(|&i| i > 0));
        assert_eq!(a.active(), MAX_TWEENS as i32);
        assert_eq!(a.start(0.0, 1.0, 1.0, 0, 0.0, false, 0, 0), -1); // 满了
        // 分组取消
        let c = a.cancel_group(3);
        assert_eq!(c, (MAX_TWEENS / 2) as i32);
        assert_eq!(a.active(), (MAX_TWEENS / 2) as i32);
        assert_eq!(a.cancel_group(0), 0);
        // 单个取消
        assert_eq!(a.cancel(ids[1]), 1);
        assert_eq!(a.cancel(ids[1]), 0);
        assert_eq!(a.cancel(-5), 0);
        assert_eq!(a.cancel(99999), 0);
        // 取消后能再创建
        let nid = a.start(0.0, 1.0, 1.0, 0, 0.0, false, 0, 0);
        assert!(nid > 0);
        // 全部取消
        let expect_active = a.active();
        let left = a.cancel_all();
        assert_eq!(left, expect_active);
        assert_eq!(a.active(), 0);
        assert_eq!(a.stats().cancelled, (MAX_TWEENS / 2) as u64 + 1 + expect_active as u64);
        // 空池后再次启动正常
        let z = a.start(0.0, 1.0, 1.0, 0, 0.0, false, 0, 0);
        assert!(z > 0);
        assert_eq!(a.active(), 1);
    }

    #[test]
    fn json_shapes() {
        let mut a = AnimSystem::new();
        let empty = a.dump_json();
        assert_eq!(empty, "{\"tweens\":[]}");
        let id = a.start(0.0, 10.0, 2.0, 4, 0.0, true, 0, 9);
        a.tick(0.5);
        let d = a.dump_json();
        assert!(d.contains(&format!("\"id\":{}", id)) && d.contains("\"group\":9") && d.contains("\"done\":false") && d.contains("\"yoyo\":true") && d.contains("\"dir\":1"), "{}", d);
        assert_eq!(d.matches('{').count(), d.matches('}').count());
        let s = a.stats_json();
        assert!(s.contains("\"active\":1") && s.contains("\"capacity\":512") && s.contains("\"eases\":14") && s.contains("\"started\":1"), "{}", s);
        assert_eq!(s.matches('{').count(), s.matches('}').count());
    }

    #[test]
    fn many_small_ticks_match_one_big_tick() {
        let mut a = AnimSystem::new();
        let mut b = AnimSystem::new();
        let ida = a.start(3.0, -7.0, 0.8, 3, 0.1, false, 1, 0);
        let idb = b.start(3.0, -7.0, 0.8, 3, 0.1, false, 1, 0);
        for _ in 0..130 {
            a.tick(1.0 / 60.0);
        }
        b.tick(130.0 / 60.0);
        assert_eq!(a.done(ida), 1);
        assert_eq!(b.done(idb), 1);
        approx(a.value(ida).unwrap(), b.value(idb).unwrap(), 1e-9);
        approx(a.value(ida).unwrap(), -7.0, 1e-12);
        let mut c = AnimSystem::new();
        let idc = c.start(0.0, 100.0, 0.5, 0, 0.0, false, 0, 0);
        for _ in 0..15 {
            c.tick(1.0 / 60.0);
        }
        approx(c.value(idc).unwrap(), 50.0, 1e-9);
    }
}