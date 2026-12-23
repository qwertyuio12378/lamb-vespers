//! 输入动作映射子系统（Rust · v1.4.0）
//!
//! 引擎级输入层：物理按键 → 动作名（可自定义键位），提供三种查询语义：
//!   · down(act)     是否按住（等价 JS keyActDown：遍历该动作的按键表，任一物理键按下为真）
//!   · pressed(act)  本帧是否刚按下（边沿，end_frame 后复位；按住不放不会重复触发）
//!   · released(act) 本帧是否刚松开（边沿）
//! 另带摇杆向量整形：死区 dz（默认 0.16）+ 曲线 curve（默认 1.25，输出幅度 = n^curve，n=(mag-dz)/(1-dz)）。
//! 约定：摇杆输入 (x, y) 为屏幕坐标（x 向右、y 向下），输出 (x, y) 为游戏坐标（x 向右、y 向上/北）。

pub const MAX_ACTIONS: usize = 24;
pub const MAX_KEYS: usize = 32;
pub const DEFAULT_DZ: f64 = 0.16;
pub const DEFAULT_CURVE: f64 = 1.25;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StickVec {
    pub x: f64,
    pub y: f64,
    pub len: f64,
    pub raw_x: f64,
    pub raw_y: f64,
}

#[derive(Clone, Debug)]
struct Action {
    name: String,
    keys: Vec<String>,
}

#[derive(Clone, Debug)]
struct KeySlot {
    code: String,
    down: bool,
    edge_down: bool,
    edge_up: bool,
}

#[derive(Clone, Debug)]
pub struct InputState {
    actions: Vec<Action>,
    keys: Vec<KeySlot>,
    pub stick: StickVec,
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

fn default_keys() -> InputState {
    InputState {
        actions: Vec::new(),
        keys: Vec::new(),
        stick: StickVec::default(),
    }
}

impl InputState {
    pub fn new() -> Self {
        default_keys()
    }

    /// 清空全部动作与按键
    pub fn clear_all(&mut self) {
        self.actions.clear();
        self.keys.clear();
    }

    /// 清空按键表（保留已绑定的动作）
    pub fn clear_bindings(&mut self) {
        for a in self.actions.iter_mut() {
            a.keys.clear();
        }
    }

    fn action_index(&self, action: &str) -> Option<usize> {
        self.actions.iter().position(|a| a.name == action)
    }

    fn key_index(&self, code: &str) -> Option<usize> {
        self.keys.iter().position(|k| k.code == code)
    }

    /// 绑定动作 → 物理键码。语义对齐 JS setKeybind：从其它动作里移除同一 code；append=true 时追加而不是独占。
    /// 返回：1 = 新绑定；0 = 该动作已含此键（无变化）；-1 = 动作/按键表已满或参数为空。
    pub fn bind(&mut self, action: &str, code: &str, append: bool) -> i32 {
        if action.is_empty() || code.is_empty() {
            return -1;
        }
        let ai = match self.action_index(action) {
            Some(i) => i,
            None => {
                if self.actions.len() >= MAX_ACTIONS {
                    return -1;
                }
                self.actions.push(Action { name: action.to_string(), keys: Vec::new() });
                self.actions.len() - 1
            }
        };
        // 已有同键 → 只保证其它动作里不再含它（独占语义），本动作不动
        for (i, a) in self.actions.iter_mut().enumerate() {
            if i != ai {
                a.keys.retain(|k| k != code);
            }
        }
        if self.actions[ai].keys.iter().any(|k| k == code) {
            return 0;
        }
        if self.actions[ai].keys.len() >= MAX_KEYS {
            return -1;
        }
        if !append {
            self.actions[ai].keys.clear();
        }
        self.actions[ai].keys.push(code.to_string());
        1
    }

    /// 解除动作上的所有绑定（保留动作）
    pub fn unbind_action(&mut self, action: &str) -> i32 {
        match self.action_index(action) {
            Some(i) => {
                self.actions[i].keys.clear();
                1
            }
            None => 0,
        }
    }

    /// 物理按键按下。返回 1 = 生效；0 = 该键本就按住（无新边沿）；-1 = 按键表满（未绑定的新键被丢弃）
    pub fn key_down(&mut self, code: &str) -> i32 {
        if code.is_empty() {
            return -1;
        }
        if let Some(ki) = self.key_index(code) {
            if self.keys[ki].down {
                return 0;
            }
            self.keys[ki].down = true;
            self.keys[ki].edge_down = true;
            return 1;
        }
        if self.keys.len() >= MAX_KEYS {
            return -1;
        }
        self.keys.push(KeySlot { code: code.to_string(), down: true, edge_down: true, edge_up: false });
        1
    }

    /// 物理按键松开
    pub fn key_up(&mut self, code: &str) -> i32 {
        let ki = match self.key_index(code) {
            Some(ki) => ki,
            None => return 0,
        };
        if !self.keys[ki].down {
            return 0;
        }
        let bound = self.actions.iter().any(|a| a.keys.iter().any(|k| k == code));
        if bound {
            self.keys[ki].down = false;
            self.keys[ki].edge_up = true;
        } else {
            // 未绑定到任何动作的键：松开后无需保留状态，释放槽位
            self.keys.remove(ki);
        }
        1
    }

    /// 清空全部按键状态（失焦 / 暂停时调用）
    pub fn clear_keys(&mut self) {
        self.keys.clear();
    }

    /// 帧结束：本帧的按下 / 松开边沿复位
    pub fn end_frame(&mut self) {
        for k in self.keys.iter_mut() {
            k.edge_down = false;
            k.edge_up = false;
        }
    }

    /// 动作是否按住
    pub fn down(&self, action: &str) -> bool {
        let ai = match self.action_index(action) {
            Some(i) => i,
            None => return false,
        };
        for code in &self.actions[ai].keys {
            if let Some(ki) = self.key_index(code) {
                if self.keys[ki].down {
                    return true;
                }
            }
        }
        false
    }

    /// 动作本帧是否刚按下（边沿）
    pub fn pressed(&self, action: &str) -> bool {
        let ai = match self.action_index(action) {
            Some(i) => i,
            None => return false,
        };
        for code in &self.actions[ai].keys {
            if let Some(ki) = self.key_index(code) {
                if self.keys[ki].down && self.keys[ki].edge_down {
                    return true;
                }
            }
        }
        false
    }

    /// 动作本帧是否刚松开（边沿）：动作至少有一个绑定键，且存在「keys 里有记录且 edge_up」的键
    pub fn released(&self, action: &str) -> bool {
        let ai = match self.action_index(action) {
            Some(i) => i,
            None => return false,
        };
        for code in &self.actions[ai].keys {
            if let Some(ki) = self.key_index(code) {
                if self.keys[ki].edge_up {
                    return true;
                }
            }
        }
        false
    }

    /// v1.6.1：按下标查询按住（省去按名线性扫描；下标 = 动作登记顺序）
    pub fn down_idx(&self, ai: i32) -> bool {
        if ai < 0 {
            return false;
        }
        let ai = ai as usize;
        if ai >= self.actions.len() {
            return false;
        }
        for code in &self.actions[ai].keys {
            if let Some(ki) = self.key_index(code) {
                if self.keys[ki].down {
                    return true;
                }
            }
        }
        false
    }

    /// v1.6.1：按下标查询本帧刚按下
    pub fn pressed_idx(&self, ai: i32) -> bool {
        if ai < 0 {
            return false;
        }
        let ai = ai as usize;
        if ai >= self.actions.len() {
            return false;
        }
        for code in &self.actions[ai].keys {
            if let Some(ki) = self.key_index(code) {
                if self.keys[ki].down && self.keys[ki].edge_down {
                    return true;
                }
            }
        }
        false
    }

    /// v1.6.1：按下标查询本帧刚松开
    pub fn released_idx(&self, ai: i32) -> bool {
        if ai < 0 {
            return false;
        }
        let ai = ai as usize;
        if ai >= self.actions.len() {
            return false;
        }
        for code in &self.actions[ai].keys {
            if let Some(ki) = self.key_index(code) {
                if self.keys[ki].edge_up {
                    return true;
                }
            }
        }
        false
    }

    /// v1.6.3：一次性打包全部动作的按下 / 按下边沿 / 松开边沿位掩码（动作下标 = 登记顺序，最多 32 个）。
    /// 供每帧 tickPack 在单次过桥调用里把输入快照交给宿主，替代逐动作 idx 查询。
    pub fn action_masks(&self) -> (u32, u32, u32) {
        let mut down = 0u32;
        let mut pressed = 0u32;
        let mut released = 0u32;
        let n = self.actions.len().min(32);
        for ai in 0..n {
            let bit = 1u32 << ai;
            if self.down_idx(ai as i32) { down |= bit; }
            if self.pressed_idx(ai as i32) { pressed |= bit; }
            if self.released_idx(ai as i32) { released |= bit; }
        }
        (down, pressed, released)
    }

    /// 摇杆向量整形：屏幕坐标 (x, y)（右 / 下为正），死区 dz，曲线 curve。
    /// 输出游戏坐标（x 右、y 上）：幅度 n^curve，n = clamp((mag - dz) / (1 - dz), 0, 1)；死区内输出 0。
    pub fn stick(&mut self, x: f64, y: f64, dz: f64, curve: f64) -> StickVec {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = if y.is_finite() { y } else { 0.0 };
        let dz = if dz.is_finite() && dz > 0.0 { dz.min(0.95) } else { DEFAULT_DZ };
        let curve = if curve.is_finite() && curve > 0.0 { curve } else { DEFAULT_CURVE };
        let mag = (x * x + y * y).sqrt();
        let out = if mag <= dz || mag <= 1e-12 {
            StickVec { x: 0.0, y: 0.0, len: 0.0, raw_x: x, raw_y: y }
        } else {
            let n = ((mag - dz) / (1.0 - dz)).min(1.0);
            let a = n.powf(curve);
            StickVec { x: x / mag * a, y: -y / mag * a, len: a, raw_x: x, raw_y: y }
        };
        self.stick = out.clone();
        out
    }

    /// 已登记动作数（含未绑定键的空动作）
    pub fn stats_actions(&self) -> usize {
        self.actions.len()
    }

    /// 已绑定键位条目总数（动作 × 键）
    pub fn stats_bound_codes(&self) -> usize {
        self.actions.iter().map(|a| a.keys.len()).sum()
    }

    /// 当前按键状态表里记录的数量（按住过 / 正按住的物理键）
    pub fn stats_keys(&self) -> usize {
        self.keys.len()
    }

    pub fn stats_json(&self) -> String {
        let mut s = String::new();
        s.push_str("{\"actions\":[");
        for (i, a) in self.actions.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"name\":\"");
            push_esc(&mut s, &a.name);
            s.push_str("\",\"keys\":[");
            for (j, k) in a.keys.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                s.push('"');
                push_esc(&mut s, k);
                s.push('"');
            }
            s.push_str("],\"down\":");
            s.push_str(if self.down(&a.name) { "true" } else { "false" });
            s.push_str(",\"pressed\":");
            s.push_str(if self.pressed(&a.name) { "true" } else { "false" });
            s.push_str(",\"released\":");
            s.push_str(if self.released(&a.name) { "true" } else { "false" });
            s.push('}');
        }
        s.push_str("],\"keysDown\":[");
        let mut first = true;
        for k in self.keys.iter().filter(|k| k.down) {
            if !first {
                s.push(',');
            }
            first = false;
            s.push('"');
            push_esc(&mut s, &k.code);
            s.push('"');
        }
        s.push_str("],\"stick\":{\"x\":");
        s.push_str(&g(self.stick.x));
        s.push_str(",\"y\":");
        s.push_str(&g(self.stick.y));
        s.push_str(",\"len\":");
        s.push_str(&g(self.stick.len));
        s.push_str("},\"bound\":");
        s.push_str(&self.actions.len().to_string());
        s.push_str(",\"keys\":");
        s.push_str(&self.keys.len().to_string());
        s.push_str(",\"maxActions\":");
        s.push_str(&MAX_ACTIONS.to_string());
        s.push_str(",\"maxKeys\":");
        s.push_str(&MAX_KEYS.to_string());
        s.push_str(",\"dz\":");
        s.push_str(&g(DEFAULT_DZ));
        s.push_str(",\"curve\":");
        s.push_str(&g(DEFAULT_CURVE));
        s.push('}');
        s
    }
}

fn g(v: f64) -> String {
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

fn push_esc(s: &mut String, t: &str) {
    for ch in t.chars() {
        match ch {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            c if (c as u32) < 0x20 => s.push(' '),
            c => s.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> InputState {
        let mut inp = InputState::new();
        assert_eq!(inp.bind("up", "KeyW", false), 1);
        assert_eq!(inp.bind("down", "KeyS", false), 1);
        assert_eq!(inp.bind("left", "KeyA", false), 1);
        assert_eq!(inp.bind("right", "KeyD", false), 1);
        assert_eq!(inp.bind("dash", "Space", false), 1);
        assert_eq!(inp.bind("dash", "ShiftLeft", true), 1);
        inp
    }

    #[test]
    fn bind_and_rebind_semantics() {
        let mut inp = setup();
        assert_eq!(inp.bind("up", "KeyW", false), 0, "重复绑定同键为无变化");
        // 把 Space 改绑到 up：应从 dash 中移除
        assert_eq!(inp.bind("up", "Space", false), 1);
        assert!(inp.down("up") == false);
        inp.key_down("Space");
        assert!(inp.down("up") && inp.pressed("up"), "改绑后 Space 触发 up");
        assert!(!inp.down("dash"), "Space 已从 dash 移除");
        inp.key_up("Space");
        inp.end_frame();
        inp.key_down("ShiftLeft");
        assert!(inp.down("dash") && inp.pressed("dash"), "dash 仍保留 ShiftLeft");
        // 追加绑定不会清掉旧键
        assert_eq!(inp.bind("dash", "KeyK", true), 1);
        inp.key_up("ShiftLeft");
        inp.key_down("KeyK");
        assert!(inp.down("dash"));
        // 空参数 / 超限
        assert_eq!(inp.bind("", "KeyX", false), -1);
        assert_eq!(inp.bind("up", "", false), -1);
        assert_eq!(inp.bind("up", "KeyBase", false), 1, "独占重绑后 up 只含 1 个键");
        for i in 1..MAX_KEYS {
            assert_eq!(inp.bind("up", &format!("Key{}", i), true), 1, "第 {} 个键", i);
        }
        assert_eq!(inp.bind("up", "F13", true), -1, "单动作按键数上限");
        for i in 0..(MAX_ACTIONS - 5) {
            let r = inp.bind(&format!("act{}", i), &format!("F{}", i), false);
            assert_eq!(r, 1, "act{}", i);
        }
        assert_eq!(inp.bind("overflow", "F20", false), -1, "动作数上限");
        // unbind
        assert_eq!(inp.unbind_action("dash"), 1);
        assert!(!inp.down("dash"));
        assert_eq!(inp.unbind_action("nope"), 0);
    }

    #[test]
    fn edge_semantics_down_pressed_released() {
        let mut inp = setup();
        assert!(!inp.down("dash") && !inp.pressed("dash") && !inp.released("dash"));
        // 按下（多键动作：ShiftLeft 是 dash 的第二个键）
        assert_eq!(inp.key_down("ShiftLeft"), 1);
        assert!(inp.down("dash") && inp.pressed("dash") && !inp.released("dash"));
        // 按住期间重复 keydown 不再产生 pressed
        inp.end_frame();
        assert!(inp.down("dash") && !inp.pressed("dash"), "end_frame 后边沿复位");
        assert_eq!(inp.key_down("ShiftLeft"), 0, "重复 keydown 返回 0");
        assert!(!inp.pressed("dash"), "重复 keydown 不产生新的按下边沿");
        // 松开
        assert_eq!(inp.key_up("ShiftLeft"), 1);
        assert!(!inp.down("dash") && !inp.pressed("dash") && inp.released("dash"));
        assert_eq!(inp.key_up("ShiftLeft"), 0, "重复 keyup 返回 0");
        inp.end_frame();
        assert!(!inp.released("dash"));
        // 再按
        inp.key_down("ShiftLeft");
        assert!(inp.pressed("dash"));
        // 多键：同时按住两个键，松开其中一个仍为 down
        inp.key_down("Space");
        assert!(inp.down("dash"));
        assert!(inp.pressed("dash"), "同一帧第二个键新按下仍为 pressed");
    }

    #[test]
    fn multi_key_any_down_and_edges() {
        let mut inp = setup();
        inp.key_down("Space");
        inp.end_frame();
        inp.key_down("ShiftLeft");
        assert!(inp.pressed("dash"), "第二个键新按下也是按下边沿");
        inp.end_frame();
        inp.key_up("Space");
        assert!(inp.down("dash"), "还有一个键按住 → 仍 down");
        assert!(inp.released("dash"), "任一键松开即 released 边沿");
        inp.end_frame();
        assert!(!inp.released("dash"));
        inp.key_up("ShiftLeft");
        assert!(!inp.down("dash"));
    }

    #[test]
    fn unbound_keys_are_tracked_with_limit_and_clear() {
        let mut inp = InputState::new();
        for i in 0..MAX_KEYS {
            assert_eq!(inp.key_down(&format!("K{}", i)), 1);
        }
        assert_eq!(inp.key_down("Kover"), -1, "按键表满：未绑定的新键丢弃");
        assert_eq!(inp.key_down("K0"), 0, "已记录的键仍可重复按下");
        assert!(!inp.down("anything"));
        inp.key_up("K0");
        assert_eq!(inp.key_down("Knew"), 1, "有槽位后可继续记录");
        inp.clear_keys();
        assert!(!inp.down("dash"));
        assert!(!inp.pressed("dash"));
        inp.clear_bindings();
        inp.key_down("KeyW");
        assert!(!inp.down("up"), "绑定清空后不再映射");
        assert_eq!(inp.bind("up", "KeyW", false), 1);
        assert!(inp.down("up"), "重新绑定后已按住的键立即生效");
        inp.clear_all();
        assert!(!inp.down("up"));
    }

    #[test]
    fn rebind_while_key_held_has_no_false_edge() {
        let mut inp = setup();
        inp.key_down("KeyW");
        assert!(inp.pressed("up"));
        inp.end_frame();
        // 把已按住的 KeyW 改绑到 down：不应出现「刚按下」边沿
        inp.bind("down", "KeyW", false);
        assert!(inp.down("down"));
        assert!(!inp.pressed("down"), "改绑已按住的键不应产生边沿");
        assert!(!inp.down("up"));
    }

    #[test]
    fn stick_deadzone_curve_and_sign() {
        let mut inp = InputState::new();
        // 死区内 → 0
        let s = inp.stick(0.1, 0.1, 0.0, 0.0);
        assert_eq!((s.x, s.y, s.len), (0.0, 0.0, 0.0));
        assert_eq!(inp.stick.len, 0.0);
        // 正中心
        let s = inp.stick(0.0, 0.0, 0.0, 0.0);
        assert_eq!((s.x, s.y, s.len), (0.0, 0.0, 0.0));
        // 正右满偏：默认死区 0.16、曲线 1.25 → 幅度 1
        let s = inp.stick(1.0, 0.0, 0.0, 0.0);
        assert!((s.x - 1.0).abs() < 1e-9 && s.y.abs() < 1e-9 && (s.len - 1.0).abs() < 1e-9, "{:?}", s);
        // 屏幕上推（y=-1）→ 游戏坐标向前（y=+1）
        let s = inp.stick(0.0, -0.6, 0.0, 0.0);
        let n: f64 = (0.6 - 0.16) / 0.84;
        let a = n.powf(1.25);
        assert!(s.x.abs() < 1e-9 && (s.y - a).abs() < 1e-9 && (s.len - a).abs() < 1e-9, "{:?}", s);
        // 自定义死区 / 曲线：线性
        let s = inp.stick(0.0, 0.6, 0.2, 1.0);
        assert!((s.y + 0.5).abs() < 1e-9, "屏幕下推 → 游戏 y 为负: {:?}", s);
        // 超出圆外 → 钳到 1
        let s = inp.stick(3.0, 4.0, 0.0, 1.0);
        assert!((s.len - 1.0).abs() < 1e-9 && (s.x - 0.6).abs() < 1e-9 && (s.y + 0.8).abs() < 1e-9, "{:?}", s);
        assert!((s.raw_x - 3.0).abs() < 1e-12 && (s.raw_y - 4.0).abs() < 1e-12);
        // 非法输入不污染
        let s = inp.stick(f64::NAN, f64::INFINITY, f64::NAN, -1.0);
        assert_eq!((s.x, s.y, s.len), (0.0, 0.0, 0.0));
        assert!((inp.stick.raw_x - 0.0).abs() < 1e-12);
        // 单调性：与中心距离同方向时幅度单调不减
        let mut prev = 0.0;
        for i in 1..=20 {
            let v = i as f64 * 0.05;
            let s = inp.stick(v, 0.0, 0.0, 0.0);
            assert!(s.len + 1e-12 >= prev, "幅度应单调不减");
            prev = s.len;
        }
    }

    #[test]
    fn stats_json_shape_is_valid_and_escaped() {
        let mut inp = setup();
        let empty = InputState::new().stats_json();
        assert!(empty.starts_with("{\"actions\":[],\"keysDown\":[]"), "{}", empty);
        inp.key_down("KeyW");
        inp.key_down("KeyQ");
        inp.stick(0.0, -1.0, 0.0, 0.0);
        let js = inp.stats_json();
        assert!(js.contains("\"name\":\"up\",\"keys\":[\"KeyW\"],\"down\":true,\"pressed\":true"), "{}", js);
        assert!(js.contains("\"name\":\"dash\",\"keys\":[\"Space\",\"ShiftLeft\"]"), "{}", js);
        assert!(js.contains("\"keysDown\":[\"KeyW\",\"KeyQ\"]"), "{}", js);
        assert!(js.contains("\"stick\":{\"x\":0,\"y\":1,\"len\":1}"), "{}", js);
        assert_eq!(js.matches('{').count(), js.matches('}').count());
        assert_eq!(js.matches('[').count(), js.matches(']').count());
        // 引号 / 反斜杠转义
        let mut inp2 = InputState::new();
        inp2.bind("we\"ird\\act", "Key\"X", false);
        let js2 = inp2.stats_json();
        assert!(js2.contains("we\\\"ird\\\\act") && js2.contains("Key\\\"X"), "{}", js2);
    }
}
