//! 有限状态机（v1.6.0）：数字内核 + 转移/守卫/计时。
//!
//! 设计成纯数字接口（状态 / 事件 / 变量全是整数 ID），便于 wasm / JNI 双桥零字符串传递；
//! 命名层（"idle" → 状态、"hurt" → 事件）由宿主在 JS 侧 `LVEngine.fsm` 外观维护。
//!
//! 约定：
//!   · 状态 `sid` 从 0 递增；timeout < 0 表示无超时（否则进入状态后累计到该秒数即触发超时事件）
//!   · 事件：`EVENT_ALWAYS = 0`（每帧 tick 都会评估，守卫驱动）、`EVENT_TIMEOUT = -1`
//!     （状态超时触发）、`> 0` 为显式事件（由 `fire` 触发）
//!   · 转移按登记顺序匹配：from 匹配（-1 = 任意状态）→ event 匹配 → 守卫通过 → 取第一条
//!   · 守卫：var < 0 或 op = 0 视为无守卫；否则取变量值与 threshold 比较
//!     op：1 >= / 2 <= / 3 > / 4 < / 5 ==（|a-b|<1e-9）/ 6 !=；变量缺失或 NaN → 守卫不通过

pub const MAX_FSM_MACHINES: usize = 16;
pub const MAX_FSM_STATES: usize = 32;
pub const MAX_FSM_TRANSITIONS: usize = 128;
pub const MAX_FSM_VARS: usize = 16;

pub const EVENT_ALWAYS: i32 = 0;
pub const EVENT_TIMEOUT: i32 = -1;

pub const OP_NONE: i32 = 0;
pub const OP_GE: i32 = 1;
pub const OP_LE: i32 = 2;
pub const OP_GT: i32 = 3;
pub const OP_LT: i32 = 4;
pub const OP_EQ: i32 = 5;
pub const OP_NE: i32 = 6;

#[derive(Clone, Copy, Debug)]
pub struct Trans {
    pub from: i32,
    pub to: i32,
    pub event: i32,
    pub var: i32,
    pub op: i32,
    pub threshold: f64,
}

#[derive(Clone, Debug)]
pub struct Machine {
    pub id: i32,
    /// 每个状态的超时秒数（<0 = 无超时）
    pub states: Vec<f64>,
    pub trans: Vec<Trans>,
    pub vars: Vec<f64>,
    /// 当前状态（-1 = 尚未进入任何状态）
    pub current: i32,
    /// 进入当前状态后经过的秒数
    pub time: f64,
    pub timeout_fired: bool,
    pub entered: u64,
    pub taken: u64,
    pub fires: u64,
    pub ticks: u64,
}

#[derive(Clone, Debug, Default)]
pub struct FsmStats {
    pub created: u64,
    pub destroyed: u64,
    pub states: u64,
    pub transitions: u64,
    pub vars: u64,
    pub entered: u64,
    pub taken: u64,
    pub fires: u64,
    pub ticks: u64,
}

#[derive(Clone, Debug)]
pub struct FsmSystem {
    pub machines: Vec<Machine>,
    next_id: i32,
    pub stats: FsmStats,
}

impl Default for FsmSystem {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn guard_ok(m: &Machine, t: &Trans) -> bool {
    if t.var < 0 || t.op == OP_NONE {
        return true;
    }
    let v = match m.vars.get(t.var as usize) {
        Some(x) if x.is_finite() => *x,
        _ => return false,
    };
    match t.op {
        OP_GE => v >= t.threshold,
        OP_LE => v <= t.threshold,
        OP_GT => v > t.threshold,
        OP_LT => v < t.threshold,
        OP_EQ => (v - t.threshold).abs() < 1e-9,
        OP_NE => (v - t.threshold).abs() >= 1e-9,
        _ => false,
    }
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn fnum(v: f64) -> String {
    if !v.is_finite() {
        return String::from("0");
    }
    let r = round4(v);
    if r == 0.0 {
        String::from("0")
    } else {
        format!("{}", r)
    }
}

impl FsmSystem {
    pub fn new() -> Self {
        FsmSystem {
            machines: Vec::new(),
            next_id: 1,
            stats: FsmStats::default(),
        }
    }

    fn idx_of(&self, mid: i32) -> Option<usize> {
        self.machines.iter().position(|m| m.id == mid)
    }

    fn get(&self, mid: i32) -> Option<&Machine> {
        self.idx_of(mid).map(|i| &self.machines[i])
    }

    fn get_mut(&mut self, mid: i32) -> Option<&mut Machine> {
        self.idx_of(mid).map(move |i| &mut self.machines[i])
    }

    /// 新建状态机；mid ≥ 1 成功，-1 = 数量上限
    pub fn create(&mut self) -> i32 {
        if self.machines.len() >= MAX_FSM_MACHINES {
            return -1;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if self.next_id <= 0 {
            self.next_id = 1;
        }
        self.machines.push(Machine {
            id,
            states: Vec::new(),
            trans: Vec::new(),
            vars: Vec::new(),
            current: -1,
            time: 0.0,
            timeout_fired: false,
            entered: 0,
            taken: 0,
            fires: 0,
            ticks: 0,
        });
        self.stats.created += 1;
        id
    }

    pub fn destroy(&mut self, mid: i32) -> i32 {
        if let Some(i) = self.idx_of(mid) {
            self.machines.remove(i);
            self.stats.destroyed += 1;
            1
        } else {
            0
        }
    }

    /// 清空内容但保留状态机（当前状态回到 -1）
    pub fn clear(&mut self, mid: i32) -> i32 {
        match self.get_mut(mid) {
            Some(m) => {
                m.states.clear();
                m.trans.clear();
                m.vars.clear();
                m.current = -1;
                m.time = 0.0;
                m.timeout_fired = false;
                1
            }
            None => 0,
        }
    }

    /// 添加状态；timeout < 0 或非有限 → 无超时。返回状态索引（0 起）或 -1
    pub fn add_state(&mut self, mid: i32, timeout: f64) -> i32 {
        let ok = match self.get_mut(mid) {
            Some(m) => {
                if m.states.len() >= MAX_FSM_STATES {
                    false
                } else {
                    let t = if timeout.is_finite() && timeout >= 0.0 { timeout } else { -1.0 };
                    m.states.push(t);
                    true
                }
            }
            None => false,
        };
        if ok {
            self.stats.states += 1;
            self.machines[self.idx_of(mid).unwrap()].states.len() as i32 - 1
        } else {
            -1
        }
    }

    /// 添加转移。返回转移索引（0 起）或 -1（参数非法 / 超出上限）
    #[allow(clippy::too_many_arguments)]
    pub fn add_transition(&mut self, mid: i32, from: i32, to: i32, event: i32, var: i32, op: i32, threshold: f64) -> i32 {
        let ok = match self.get_mut(mid) {
            Some(m) => {
                let ns = m.states.len() as i32;
                let nv = m.vars.len() as i32;
                let valid = m.trans.len() < MAX_FSM_TRANSITIONS
                    && to >= 0
                    && to < ns
                    && from >= -1
                    && from < ns
                    && event >= EVENT_TIMEOUT
                    && var >= -1
                    && var < nv
                    && (OP_NONE..=OP_NE).contains(&op)
                    && threshold.is_finite()
                    && !(op != OP_NONE && var < 0)
                    && !(op != OP_NONE && op != OP_NE && threshold.is_nan());
                if valid {
                    m.trans.push(Trans { from, to, event, var, op, threshold });
                    true
                } else {
                    false
                }
            }
            None => false,
        };
        if ok {
            self.stats.transitions += 1;
            self.machines[self.idx_of(mid).unwrap()].trans.len() as i32 - 1
        } else {
            -1
        }
    }

    pub fn add_var(&mut self, mid: i32, init: f64) -> i32 {
        let ok = match self.get_mut(mid) {
            Some(m) => {
                if m.vars.len() >= MAX_FSM_VARS {
                    false
                } else {
                    m.vars.push(if init.is_finite() { init } else { 0.0 });
                    true
                }
            }
            None => false,
        };
        if ok {
            self.stats.vars += 1;
            self.machines[self.idx_of(mid).unwrap()].vars.len() as i32 - 1
        } else {
            -1
        }
    }

    pub fn set_var(&mut self, mid: i32, vid: i32, val: f64) -> i32 {
        if !val.is_finite() {
            return 0;
        }
        match self.get_mut(mid) {
            Some(m) => match m.vars.get_mut(vid as usize) {
                Some(slot) if vid >= 0 => {
                    *slot = val;
                    1
                }
                _ => 0,
            },
            None => 0,
        }
    }

    pub fn get_var(&self, mid: i32, vid: i32) -> f64 {
        if vid < 0 {
            return f64::NAN;
        }
        match self.get(mid).and_then(|m| m.vars.get(vid as usize)) {
            Some(v) => *v,
            None => f64::NAN,
        }
    }

    fn enter(m: &mut Machine, sid: i32) -> i32 {
        m.current = sid;
        m.time = 0.0;
        m.timeout_fired = false;
        m.entered += 1;
        sid
    }

    /// 强制进入状态（不计入 taken）；返回 sid 或 -1
    pub fn set_state(&mut self, mid: i32, sid: i32) -> i32 {
        let ok = match self.get_mut(mid) {
            Some(m) => sid >= 0 && (sid as usize) < m.states.len(),
            None => false,
        };
        if !ok {
            return -1;
        }
        let s = {
            let i = self.idx_of(mid).unwrap();
            let m = &mut self.machines[i];
            Self::enter(m, sid)
        };
        self.stats.entered += 1;
        s
    }

    fn try_transitions(m: &mut Machine, event: i32) -> i32 {
        if m.current < 0 {
            return -1;
        }
        for i in 0..m.trans.len() {
            let t = m.trans[i];
            if t.event != event {
                continue;
            }
            if t.from != -1 && t.from != m.current {
                continue;
            }
            if !guard_ok(m, &t) {
                continue;
            }
            m.taken += 1;
            return Self::enter(m, t.to);
        }
        -1
    }

    /// 触发显式事件（event ≥ 1）；返回转移后的状态索引，未转移 -1
    pub fn fire(&mut self, mid: i32, event: i32) -> i32 {
        if event <= 0 {
            return -1;
        }
        let idx = match self.idx_of(mid) {
            Some(i) => i,
            None => return -1,
        };
        let (res, entered) = {
            let m = &mut self.machines[idx];
            m.fires += 1;
            let before = m.entered;
            let r = Self::try_transitions(m, event);
            (r, m.entered > before)
        };
        self.stats.fires += 1;
        if entered {
            self.stats.taken += 1;
            self.stats.entered += 1;
        }
        res
    }

    /// 推进时间：time += dt，先评估 ALWAYS（守卫驱动）转移，再无转移且超时到期时评估 TIMEOUT 转移。
    /// dt 非法/非正 → -1。返回转移后的状态索引，未转移 -1。
    pub fn tick(&mut self, mid: i32, dt: f64) -> i32 {
        if !(dt.is_finite() && dt > 0.0) {
            return -1;
        }
        let idx = match self.idx_of(mid) {
            Some(i) => i,
            None => return -1,
        };
        let (res, entered) = {
            let m = &mut self.machines[idx];
            m.ticks += 1;
            m.time += dt;
            let before = m.entered;
            let mut r = Self::try_transitions(m, EVENT_ALWAYS);
            if r < 0 && m.current >= 0 && !m.timeout_fired {
                let to = m.states[m.current as usize];
                if to >= 0.0 && m.time >= to {
                    m.timeout_fired = true;
                    r = Self::try_transitions(m, EVENT_TIMEOUT);
                }
            }
            (r, m.entered > before)
        };
        self.stats.ticks += 1;
        if entered {
            self.stats.taken += 1;
            self.stats.entered += 1;
        }
        res
    }

    pub fn current(&self, mid: i32) -> i32 {
        self.get(mid).map(|m| m.current).unwrap_or(-1)
    }

    pub fn state_time(&self, mid: i32) -> f64 {
        self.get(mid).map(|m| m.time).unwrap_or(f64::NAN)
    }

    pub fn state_count(&self, mid: i32) -> i32 {
        self.get(mid).map(|m| m.states.len() as i32).unwrap_or(-1)
    }

    pub fn var_count(&self, mid: i32) -> i32 {
        self.get(mid).map(|m| m.vars.len() as i32).unwrap_or(-1)
    }

    fn machine_json(m: &Machine) -> String {
        let states: Vec<String> = m.states.iter().map(|t| if *t < 0.0 { String::from("-1") } else { fnum(*t) }).collect();
        let vars: Vec<String> = m.vars.iter().map(|v| fnum(*v)).collect();
        let trans: Vec<String> = m
            .trans
            .iter()
            .map(|t| {
                format!(
                    "{{\"from\":{},\"to\":{},\"event\":{},\"var\":{},\"op\":{},\"threshold\":{}}}",
                    t.from, t.to, t.event, t.var, t.op, fnum(t.threshold)
                )
            })
            .collect();
        format!(
            "{{\"id\":{},\"current\":{},\"time\":{},\"timeoutFired\":{},\"entered\":{},\"taken\":{},\"fires\":{},\"ticks\":{},\"states\":[{}],\"transitions\":[{}],\"vars\":[{}]}}",
            m.id,
            m.current,
            fnum(m.time),
            if m.timeout_fired { "true" } else { "false" },
            m.entered,
            m.taken,
            m.fires,
            m.ticks,
            states.join(","),
            trans.join(","),
            vars.join(",")
        )
    }

    pub fn machine_json_of(&self, mid: i32) -> String {
        match self.get(mid) {
            Some(m) => Self::machine_json(m),
            None => String::from("{}"),
        }
    }

    pub fn dump_json(&self) -> String {
        let mut out = String::from("{\"machines\":[");
        for (i, m) in self.machines.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&Self::machine_json(m));
        }
        out.push_str("]}");
        out
    }

    pub fn stats_json(&self) -> String {
        let s = &self.stats;
        let mut states = 0usize;
        let mut transitions = 0usize;
        let mut vars = 0usize;
        for m in &self.machines {
            states += m.states.len();
            transitions += m.trans.len();
            vars += m.vars.len();
        }
        format!(
            "{{\"machines\":{},\"states\":{},\"transitions\":{},\"vars\":{},\"created\":{},\"destroyed\":{},\"entered\":{},\"taken\":{},\"fires\":{},\"ticks\":{},\"capacity\":{},\"limits\":{{\"states\":{},\"transitions\":{},\"vars\":{}}},\"js\":{{\"machines\":{}}}}}",
            self.machines.len(),
            states,
            transitions,
            vars,
            s.created,
            s.destroyed,
            s.entered,
            s.taken,
            s.fires,
            s.ticks,
            MAX_FSM_MACHINES,
            MAX_FSM_STATES,
            MAX_FSM_TRANSITIONS,
            MAX_FSM_VARS,
            self.machines.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_destroy_limits() {
        let mut f = FsmSystem::new();
        let mut ids = Vec::new();
        for _ in 0..MAX_FSM_MACHINES {
            let id = f.create();
            assert!(id >= 1);
            ids.push(id);
        }
        assert_eq!(f.create(), -1);
        assert_eq!(f.destroy(ids[3]), 1);
        assert_eq!(f.destroy(ids[3]), 0);
        assert_eq!(f.current(ids[3]), -1);
        let nid = f.create();
        assert!(nid > *ids.last().unwrap());
        assert_eq!(f.destroy(nid), 1);
        assert_eq!(f.destroy(99999), 0);
    }

    #[test]
    fn add_limits_and_validation() {
        let mut f = FsmSystem::new();
        let m = f.create();
        for i in 0..MAX_FSM_STATES {
            assert_eq!(f.add_state(m, if i == 0 { -1.0 } else { 0.5 }), i as i32);
        }
        assert_eq!(f.add_state(m, -1.0), -1);
        for _ in 0..MAX_FSM_TRANSITIONS {
            assert!(f.add_transition(m, -1, 0, 1, -1, 0, 0.0) >= 0);
        }
        assert_eq!(f.add_transition(m, 0, 0, 1, -1, 0, 0.0), -1);
        let m2 = f.create();
        f.add_state(m2, -1.0);
        f.add_state(m2, -1.0);
        let v = f.add_var(m2, 1.0);
        assert_eq!(v, 0);
        // 非法：to 越界 / from 越界 / var 越界 / op 越界 / op 需要 var / NaN 阈值
        assert_eq!(f.add_transition(m2, 0, 5, 1, -1, 0, 0.0), -1);
        assert_eq!(f.add_transition(m2, -2, 1, 1, -1, 0, 0.0), -1);
        assert_eq!(f.add_transition(m2, 0, 1, 1, 3, 0, 0.0), -1);
        assert_eq!(f.add_transition(m2, 0, 1, 1, -1, 9, 0.0), -1);
        assert_eq!(f.add_transition(m2, 0, 1, 1, -1, OP_GE, 0.0), -1);
        assert_eq!(f.add_transition(m2, 0, 1, 1, 0, OP_GE, f64::NAN), -1);
        assert_eq!(f.add_transition(m2, 0, 1, -2, -1, 0, 0.0), -1);
        // 合法：OP_NONE 可无视 var
        assert!(f.add_transition(m2, 0, 1, 1, 0, OP_NONE, 0.0) >= 0);
        // 变量上限
        for _ in 1..MAX_FSM_VARS {
            assert!(f.add_var(m2, 0.0) >= 0);
        }
        assert_eq!(f.add_var(m2, 0.0), -1);
        assert_eq!(f.set_var(m2, 99, 1.0), 0);
        assert_eq!(f.set_var(m2, 0, f64::NAN), 0);
        assert_eq!(f.set_var(m2, 0, 5.0), 1);
        assert_eq!(f.get_var(m2, 0), 5.0);
        assert!(f.get_var(m2, 99).is_nan());
    }

    #[test]
    fn event_transitions_in_order() {
        let mut f = FsmSystem::new();
        let m = f.create();
        let idle = f.add_state(m, -1.0);
        let run = f.add_state(m, -1.0);
        let jump = f.add_state(m, -1.0);
        // 未进入状态时 fire 无效
        assert_eq!(f.add_transition(m, idle, run, 1, -1, 0, 0.0), 0);
        assert!(f.add_transition(m, idle, jump, 1, -1, 0, 0.0) > 0); // 同事件第二条永不会被选中
        assert!(f.add_transition(m, run, idle, 2, -1, 0, 0.0) > 0);
        assert_eq!(f.fire(m, 1), -1);
        assert_eq!(f.set_state(m, idle), idle);
        assert_eq!(f.current(m), idle);
        assert_eq!(f.fire(m, 0), -1);
        assert_eq!(f.fire(m, 2), -1);
        assert_eq!(f.fire(m, 1), run);
        assert_eq!(f.current(m), run);
        assert_eq!(f.fire(m, 2), idle);
        let mm = f.get(m).unwrap();
        assert_eq!(mm.taken, 2);
        assert_eq!(mm.fires, 4);
        // 记录顺序：第一条匹配优先
        assert_eq!(f.get(m).unwrap().trans[0].to, run);
    }

    #[test]
    fn guards_all_ops() {
        let mut f = FsmSystem::new();
        let m = f.create();
        let a = f.add_state(m, -1.0);
        let b = f.add_state(m, -1.0);
        let v = f.add_var(m, 5.0);
        let cases = [
            (OP_GE, 5.0, true),
            (OP_GE, 5.5, false),
            (OP_LE, 5.0, true),
            (OP_LE, 4.5, false),
            (OP_GT, 4.9, true),
            (OP_GT, 5.0, false),
            (OP_LT, 5.1, true),
            (OP_LT, 5.0, false),
            (OP_EQ, 5.0, true),
            (OP_EQ, 5.0000000001, true),
            (OP_EQ, 5.0000001, false),
            (OP_EQ, 5.01, false),
            (OP_NE, 5.01, true),
            (OP_NE, 5.0, false),
        ];
        for (k, (op, thr, expect)) in cases.iter().enumerate() {
            f.clear(m);
            let a = f.add_state(m, -1.0);
            let b = f.add_state(m, -1.0);
            let v0 = f.add_var(m, 5.0);
            let ev = 100 + k as i32;
            assert!(f.add_transition(m, a, b, ev, v0, *op, *thr) >= 0);
            assert_eq!(f.set_state(m, a), a);
            let r = f.fire(m, ev);
            assert_eq!(r == b, *expect, "op={} thr={}", op, thr);
            assert_eq!(f.set_state(m, a), a);
        }
        let _ = (v, b, a);
        // 守卫读的是当前变量值
        f.clear(m);
        f.add_state(m, -1.0);
        f.add_state(m, -1.0);
        let vv = f.add_var(m, 0.0);
        f.add_transition(m, 0, 1, 9, vv, OP_GE, 3.0);
        f.set_state(m, 0);
        assert_eq!(f.fire(m, 9), -1);
        f.set_var(m, vv, 3.0);
        assert_eq!(f.fire(m, 9), 1);
    }

    #[test]
    fn wildcard_from_and_always_tick() {
        let mut f = FsmSystem::new();
        let m = f.create();
        let a = f.add_state(m, -1.0);
        let b = f.add_state(m, -1.0);
        let c = f.add_state(m, -1.0);
        let v = f.add_var(m, 0.0);
        // 具体转移登记在前 → 命中 a→b；通配（from=-1）登记在后，作为其余状态的兜底
        f.add_transition(m, a, b, 5, -1, 0, 0.0);
        f.add_transition(m, -1, c, 5, -1, 0, 0.0);
        // ALWAYS 守卫：var >= 2 → a
        f.add_transition(m, b, a, EVENT_ALWAYS, v, OP_GE, 2.0);
        f.set_state(m, a);
        assert_eq!(f.fire(m, 5), b);
        assert_eq!(f.set_state(m, c), c);
        assert_eq!(f.fire(m, 5), c); // c 无具体转移，匹配通配 → c（重入）
        // tick：var 未达标不转移
        f.set_state(m, b);
        assert_eq!(f.tick(m, 0.016), -1);
        assert!((f.state_time(m) - 0.016).abs() < 1e-12);
        f.set_var(m, v, 2.5);
        assert_eq!(f.tick(m, 0.016), a);
        assert_eq!(f.current(m), a);
        // 转移后时间清零
        assert!(f.state_time(m).abs() < 1e-12);
        // 非法 dt
        assert_eq!(f.tick(m, 0.0), -1);
        assert_eq!(f.tick(m, f64::NAN), -1);
        assert_eq!(f.tick(m, -1.0), -1);
    }

    #[test]
    fn timeout_transitions_and_retrigger() {
        let mut f = FsmSystem::new();
        let m = f.create();
        let idle = f.add_state(m, -1.0);
        let flash = f.add_state(m, 0.2);
        let cool = f.add_state(m, 0.5);
        f.add_transition(m, idle, flash, 1, -1, 0, 0.0);
        f.add_transition(m, flash, idle, EVENT_TIMEOUT, -1, 0, 0.0);
        // cool 的超时没有转移：到期后只触发一次，不会反复评估
        f.add_transition(m, idle, cool, 2, -1, 0, 0.0);
        f.set_state(m, idle);
        assert_eq!(f.fire(m, 1), flash);
        assert_eq!(f.tick(m, 0.1), -1);
        assert_eq!(f.tick(m, 0.1), idle); // 0.2 到期
        // cool：0.5 到期无转移 → timeout_fired = true
        assert_eq!(f.fire(m, 2), cool);
        assert_eq!(f.tick(m, 0.3), -1);
        assert_eq!(f.tick(m, 0.3), -1);
        assert!(f.get(m).unwrap().timeout_fired);
        assert_eq!(f.current(m), cool);
        // 无超时状态永远不会触发 TIMEOUT
        f.set_state(m, idle);
        for _ in 0..1000 {
            assert_eq!(f.tick(m, 1.0), -1);
        }
        assert!(!f.get(m).unwrap().timeout_fired);
    }

    #[test]
    fn stats_and_json() {
        let mut f = FsmSystem::new();
        let m = f.create();
        f.add_state(m, -1.0);
        f.add_state(m, 1.5);
        let v = f.add_var(m, 0.0);
        f.add_transition(m, 0, 1, 7, v, OP_GE, 1.0);
        f.set_state(m, 0);
        let _ = f.fire(m, 7); // 守卫不过
        f.set_var(m, v, 2.0);
        let _ = f.fire(m, 7); // 成功
        f.tick(m, 0.25);
        let st = f.stats_json();
        for key in ["\"machines\":1", "\"states\":2", "\"transitions\":1", "\"vars\":1", "\"entered\":2", "\"taken\":1", "\"fires\":2", "\"ticks\":1", "\"capacity\":16"] {
            assert!(st.contains(key), "缺少 {} in {}", key, st);
        }
        let dj = f.dump_json();
        assert!(dj.contains("\"states\":[-1,1.5]"));
        assert!(dj.contains("\"vars\":[2]"));
        assert!(dj.contains("\"current\":1"));
        assert!(dj.contains("\"threshold\":1"));
        assert_eq!(f.machine_json_of(999), "{}");
        // 第 1 个状态（timeout 1.5）在 1.5s 后 timeoutFired（没有 TIMEOUT 转移，状态不变）
        let _ = f.tick(m, 1.3);
        assert!(f.dump_json().contains("\"timeoutFired\":true"));
    }
}