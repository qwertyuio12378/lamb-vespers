//! LVEngine 原生内核：把 时钟(time) + 动态分辨率(drs) + 帧时间遥测(pacing) + 剖析器(profiler) + 场景上下文 组装成
//! 与 WebView 逐帧对接的引擎对象；所有统计/诊断以 JSON 字符串吐出（JNI / WASM 共用）。

use crate::anim::AnimSystem;
use crate::camera::Camera;
use crate::fsm::FsmSystem;
use crate::noise::Noise;
use crate::steer::SteerSystem;
use crate::drs::Drs;
use crate::hash::{crc32, hex8};
use crate::input::InputState;
use crate::nav::{NavWorld, FOCUS_NONE};
use crate::pacing::Pacing;
use crate::physics::Physics;
use crate::profiler::Profiler;
use crate::query::{QueryWorld, KIND_CIRCLE, KIND_RECT, KIND_WALL};
use crate::rng::Rng;
use crate::scenes::{SceneId, SCENE_COUNT};
use crate::time::Time;
use crate::VERSION;

#[derive(Clone, Copy, Debug, Default)]
struct Pending {
    steps: u32,
    budget_ms: f64,
    raw_ms: f64,
    now: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct TickOut {
    pub skipped: bool,
    pub steps: i32,
    pub dt: f64,
    pub raw_dt: f64,
    pub raw_ms: f64,
    pub fps: f64,
    pub drs: f64,
    pub resized: bool,
    pub active: bool,
}

pub struct Engine {
    pub time: Time,
    pub drs: Drs,
    pub pacing: Pacing,
    pub profiler: Profiler,
    pub rng: Rng,
    pub query: QueryWorld,
    /// v1.4.0：导航网格 + 有界流场寻路
    pub nav: NavWorld,
    /// v1.4.0：2D 摄像机（跟随 / 边界钳制 / 震屏 / 冲击缩放）
    pub camera: Camera,
    /// v1.4.0：输入动作映射（键位绑定 / 按键边沿 / 摇杆整形）
    pub input: InputState,
    /// v1.5.0：补间动画 / 缓动池
    pub anim: AnimSystem,
    /// v1.5.0：运动学圆体碰撞求解（推进 + 两遍顺序推出 + 边界钳制）
    pub physics: Physics,
    /// v1.6.0：程序化噪声（确定性整数哈希 + 纯函数）
    pub noise: Noise,
    /// v1.6.0：转向与群集智能体池
    pub steer: SteerSystem,
    /// v1.6.0：有限状态机（数字内核）
    pub fsm: FsmSystem,
    pub scene: SceneId,
    pub playing: bool,
    pub running: bool,
    pending: Option<Pending>,
    last_fps_cap: i32,
    /// 最近一次 tick 是否因 DRS 档位变化/重置而需要调用方 resizeView
    pub resized_flag: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

fn round_to(v: f64, digits: i32) -> f64 {
    let m = 10f64.powi(digits);
    (v * m).round() / m
}

fn jnum(v: f64) -> String {
    if v.is_finite() {
        let r = round_to(v, 4);
        if r == 0.0 {
            "0".to_string()
        } else {
            format!("{}", r)
        }
    } else {
        "0".to_string()
    }
}

fn jstr(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn jbool(v: bool) -> &'static str {
    if v {
        "true"
    } else {
        "false"
    }
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            time: Time::new(),
            drs: Drs::new(),
            pacing: Pacing::new(),
            profiler: Profiler::new(),
            rng: Rng::new(),
            query: QueryWorld::new(),
            nav: NavWorld::new(),
            camera: Camera::new(),
            input: InputState::new(),
            anim: AnimSystem::new(),
            physics: Physics::new(),
            noise: Noise::new(),
            steer: SteerSystem::new(),
            fsm: FsmSystem::new(),
            scene: SceneId::Boot,
            playing: false,
            running: false,
            pending: None,
            last_fps_cap: 0,
            resized_flag: false,
        }
    }

    pub fn init(&mut self) {
        *self = Engine::new();
    }

    pub fn resync(&mut self, now: f64) {
        self.time.resync(now);
    }

    pub fn set_running(&mut self, r: bool) {
        self.running = r;
    }

    /// 场景切换（对应 JS scenes.set）：同步 gameplay/playing 上下文。
    /// v1.6.4：不再 drs.reset() —— 保留已学到的分辨率系数，避免每次暂停/进出室内/切章节都重建画布并重新降档；
    /// 非 gameplay 场景 DRS 本来就不生效（feed 的 active=false 只清窗口不清系数），显式改画质/帧率时才 reset。
    /// 返回 false（系数未变，无需因本调用 resizeView；JS 侧按 scenes.scale() 生效值自行比较）。
    pub fn set_scene(&mut self, id: i32, playing: bool) -> bool {
        let sc = SceneId::from_i32(id);
        if sc == self.scene && playing == self.playing {
            return false;
        }
        self.scene = sc;
        self.playing = playing;
        false
    }

    /// 对应 JS drs.setEnabled：返回 true 表示状态发生了变化（调用方负责 reset/refreshInfoDom/resizeView）。
    pub fn set_drs_enabled(&mut self, enabled: bool) -> bool {
        if enabled == self.drs.enabled {
            return false;
        }
        self.drs.enabled = enabled;
        self.drs.reset();
        true
    }

    pub fn drs_reset(&mut self) -> bool {
        self.drs.reset()
    }

    /// 播种引擎随机源（对应 JS rng.seed）
    pub fn rng_seed(&mut self, s: f64) {
        self.rng.seed_with(s);
    }

    /// 取下一个 [0,1) 随机数（对应 JS rng.next）
    pub fn rng_next(&mut self) -> f64 {
        self.rng.next_f64()
    }

    /// 随机源诊断 JSON（对应 JS rngStats）
    pub fn rng_stats_json(&self) -> String {
        self.rng.stats_json()
    }

    /// 内容校验和：UTF-8 字节的 CRC32（对应 JS storage.checksum / hash32）
    pub fn hash32(&self, s: &str) -> u32 {
        crc32(s.as_bytes())
    }

    /// —— 碰撞查询（v1.3.8，对应 JS LVEngine.query）——
    /// 开始登记静态碰撞体世界（切图重建碰撞网格时由 JS 调用一次）
    pub fn col_begin(&mut self, cell: f64, max_pad: f64, w: f64, h: f64) {
        self.query.begin(cell, max_pad, w, h);
    }

    /// 登记墙（kind 0）/ 矩形道具（kind 1）：返回 1 成功 / 0 被拒（超容量或非有限坐标）
    pub fn col_add_box(&mut self, kind: u8, id: i32, x0: f64, y0: f64, x1: f64, y1: f64) -> i32 {
        let k = if kind == KIND_WALL { KIND_WALL } else { KIND_RECT };
        if self.query.add_rect(k, id, x0, y0, x1, y1) {
            1
        } else {
            0
        }
    }

    /// 登记圆形道具（kind 2）：返回 1 成功 / 0 被拒
    pub fn col_add_circle(&mut self, id: i32, cx: f64, cy: f64, r: f64) -> i32 {
        if self.query.add_circle(KIND_CIRCLE, id, cx, cy, r) {
            1
        } else {
            0
        }
    }

    /// 结束登记（构建去重戳表、置就绪）；返回碰撞体数量（>0 即就绪）
    pub fn col_end(&mut self) -> i32 {
        self.query.end()
    }

    /// 线段通道是否畅通（true = 无阻挡）；flags bit0 = 跳墙
    pub fn query_clear(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, pad: f64, flags: i32) -> bool {
        !self.query.segment_blocked(x0, y0, x1, y1, pad, flags)
    }

    /// 射线最近命中：true = 命中（结果写入 last_hit，可用 hit_* 读取）；flags bit0 = 跳墙
    pub fn query_ray(&mut self, x0: f64, y0: f64, dx: f64, dy: f64, range: f64, flags: i32) -> bool {
        self.query.raycast(x0, y0, dx, dy, range, flags)
    }

    pub fn hit_t(&self) -> f64 {
        self.query.last_hit().t
    }
    pub fn hit_nx(&self) -> f64 {
        self.query.last_hit().nx
    }
    pub fn hit_ny(&self) -> f64 {
        self.query.last_hit().ny
    }
    pub fn hit_id(&self) -> i32 {
        self.query.last_hit().id
    }
    pub fn hit_kind(&self) -> i32 {
        self.query.last_hit().kind as i32
    }

    /// 碰撞查询诊断 JSON（对应 JS query.stats）
    pub fn query_stats_json(&self) -> String {
        self.query.stats_json()
    }

    // ———————— 导航流场（v1.4.0，对应 JS LVEngine.nav） ————————

    /// 从当前碰撞世界烘焙导航网格（cell 格边长、pad 膨胀量、w×h 世界尺寸）；返回阻挡格数，-1 = 失败
    pub fn nav_build(&mut self, cell: f64, pad: f64, w: f64, h: f64) -> i32 {
        let q = &self.query;
        self.nav.build(q, cell, pad, w, h)
    }

    /// 重算流场（max_d <= 0 表示不限层数）；返回本轮访问格数
    pub fn nav_flow(&mut self, tx: f64, ty: f64, max_d: i32) -> i32 {
        self.nav.flow(tx, ty, max_d)
    }

    /// 某点的流场方向（单位向量，写入 last_dir）
    pub fn nav_dir(&mut self, x: f64, y: f64) -> (f64, f64) {
        self.nav.dir(x, y)
    }

    pub fn nav_stats_json(&self) -> String {
        self.nav.stats_json()
    }

    /// 导出当前流场：`d,..`（各行距离，-1 未访问）。从行 rows-1 往下输出（屏幕坐标：低行在下、先输出）
    pub fn nav_dump_flow(&self) -> String {
        let mut out = String::with_capacity(self.nav.cols * self.nav.rows * 3 + 8);
        out.push_str("d;");
        for row in (0..self.nav.rows).rev() {
            if row + 1 < self.nav.rows {
                out.push('/');
            }
            for col in 0..self.nav.cols {
                if col > 0 {
                    out.push(',');
                }
                out.push_str(&self.nav.dist_at(col as i32, row as i32).to_string());
            }
        }
        out
    }

    /// 导出可走性网格：`w;` + 各行 '0'/'1'（1 = 阻挡），同样从最后一行往上
    pub fn nav_dump_grid(&self) -> String {
        let mut out = String::with_capacity(self.nav.cols * self.nav.rows + 8);
        out.push_str("w;");
        let rows = self.nav.rows;
        let cols = self.nav.cols;
        for row in (0..rows).rev() {
            if row + 1 < rows {
                out.push('/');
            }
            for col in 0..cols {
                out.push(if self.nav.blocked_at(col as i32, row as i32) != 0 { '1' } else { '0' });
            }
        }
        out
    }

    /// 最近一次 flow() 记录的 focus（无则回退 FOCUS_NONE）
    pub fn nav_focus_x(&self) -> f64 {
        if self.nav.focus_x.is_finite() { self.nav.focus_x } else { FOCUS_NONE }
    }
    pub fn nav_focus_y(&self) -> f64 {
        if self.nav.focus_y.is_finite() { self.nav.focus_y } else { FOCUS_NONE }
    }

    // ———————— 摄像机（v1.4.0，对应 JS LVEngine.camera） ————————

    /// 配置视口与摄像机视野尺寸（逻辑像素）；1 = 成功
    pub fn cam_configure(&mut self, vw: f64, vh: f64, w: f64, h: f64) -> i32 {
        if self.camera.configure(vw, vh, w, h) {
            1
        } else {
            0
        }
    }

    pub fn cam_snap(&mut self, x: f64, y: f64) {
        self.camera.snap(x, y);
    }

    /// 清空震屏 / 冲击 / 偏移
    pub fn cam_reset(&mut self) {
        self.camera.reset_fx();
    }

    pub fn cam_shake(&mut self, v: f64) {
        self.camera.shake(v);
    }

    pub fn cam_punch(&mut self, v: f64) {
        self.camera.punch_add(v);
    }

    /// 每帧步进：钳制目标 → 指数平滑 → 衰减震动/冲击 → 采样震动偏移；返回状态 JSON
    pub fn cam_step_json(&mut self, dt: f64, tx: f64, ty: f64) -> String {
        let rng = &mut self.rng;
        self.camera.step(dt, tx, ty, rng);
        self.camera.state_json()
    }

    /// v1.6.1 快路径：每帧步进并直接返回状态结构 + 步数（不生成 JSON）
    pub fn cam_step_raw(&mut self, dt: f64, tx: f64, ty: f64) -> (crate::camera::CamState, u64) {
        let rng = &mut self.rng;
        self.camera.step(dt, tx, ty, rng);
        (self.camera.state(), self.camera.steps)
    }

    pub fn cam_stats_json(&self) -> String {
        self.camera.stats_json()
    }
    pub fn cam_x(&self) -> f64 {
        self.camera.x
    }
    pub fn cam_y(&self) -> f64 {
        self.camera.y
    }
    pub fn cam_ox(&self) -> f64 {
        self.camera.ox
    }
    pub fn cam_oy(&self) -> f64 {
        self.camera.oy
    }
    pub fn cam_zoom(&self) -> f64 {
        self.camera.zoom()
    }

    // ———————— 输入映射（v1.4.0，对应 JS LVEngine.input） ————————

    pub fn input_bind(&mut self, action: &str, code: &str, append: bool) -> i32 {
        self.input.bind(action, code, append)
    }
    pub fn input_unbind_action(&mut self, action: &str) -> i32 {
        self.input.unbind_action(action)
    }
    pub fn input_key_down(&mut self, code: &str) -> i32 {
        self.input.key_down(code)
    }
    pub fn input_key_up(&mut self, code: &str) -> i32 {
        self.input.key_up(code)
    }
    pub fn input_clear(&mut self) {
        self.input.clear_keys();
    }
    pub fn input_end_frame(&mut self) {
        self.input.end_frame();
    }
    pub fn input_down(&self, action: &str) -> bool {
        self.input.down(action)
    }
    pub fn input_pressed(&self, action: &str) -> bool {
        self.input.pressed(action)
    }
    pub fn input_released(&self, action: &str) -> bool {
        self.input.released(action)
    }
    /// v1.6.1 快路径：按下标查询（下标 = input_stats().actions 数组顺序）
    pub fn input_down_idx(&self, ai: i32) -> bool {
        self.input.down_idx(ai)
    }
    pub fn input_pressed_idx(&self, ai: i32) -> bool {
        self.input.pressed_idx(ai)
    }
    pub fn input_released_idx(&self, ai: i32) -> bool {
        self.input.released_idx(ai)
    }
    /// 摇杆整形：输入屏幕坐标 (x 右, y 下)，返回 (x, y, len)（游戏坐标，y 上）
    pub fn input_stick(&mut self, x: f64, y: f64, dz: f64, curve: f64) -> (f64, f64, f64) {
        let s = self.input.stick(x, y, dz, curve);
        (s.x, s.y, s.len)
    }
    pub fn input_clear_bindings(&mut self) {
        self.input.clear_bindings();
    }
    pub fn input_stats_json(&self) -> String {
        self.input.stats_json()
    }

    // ———————— 补间动画（v1.5.0，对应 JS LVEngine.anim） ————————

    pub fn anim_ease(&self, ease_id: i32, t: f64) -> f64 {
        crate::anim::ease(ease_id, t)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn anim_start(&mut self, from: f64, to: f64, dur: f64, ease_id: i32, delay: f64, yoyo: bool, loops: i32, group: i32) -> i32 {
        self.anim.start(from, to, dur, ease_id, delay, yoyo, loops, group)
    }

    pub fn anim_tick(&mut self, dt: f64) -> i32 {
        self.anim.tick(dt)
    }

    /// 当前值；不存在返回 NaN
    pub fn anim_value(&self, id: i32) -> f64 {
        self.anim.value(id).unwrap_or(f64::NAN)
    }

    /// 当前趟进度 0..1；不存在返回 NaN
    pub fn anim_progress(&self, id: i32) -> f64 {
        self.anim.progress(id).unwrap_or(f64::NAN)
    }

    pub fn anim_done(&self, id: i32) -> i32 {
        self.anim.done(id)
    }

    pub fn anim_cancel(&mut self, id: i32) -> i32 {
        self.anim.cancel(id)
    }

    pub fn anim_cancel_group(&mut self, group: i32) -> i32 {
        self.anim.cancel_group(group)
    }

    pub fn anim_cancel_all(&mut self) -> i32 {
        self.anim.cancel_all()
    }

    pub fn anim_active(&self) -> i32 {
        self.anim.active()
    }

    pub fn anim_dump_json(&self) -> String {
        self.anim.dump_json()
    }

    pub fn anim_stats_json(&self) -> String {
        self.anim.stats_json()
    }

    // ———————— 运动学碰撞求解（v1.5.0，对应 JS LVEngine.physics） ————————

    /// 移动圆体：返回结果 JSON（含 x/y/hit/pushes/steps/dist）；查询世界未装载 / 参数非法 → ok=0 原样返回
    #[allow(clippy::too_many_arguments)]
    pub fn phys_move_json(&mut self, x: f64, y: f64, r: f64, dx: f64, dy: f64, max_step: f64, w: f64, h: f64, margin: f64) -> String {
        let res = self.physics.move_circle(&mut self.query, x, y, r, dx, dy, max_step, w, h, margin);
        self.physics.move_json(&res)
    }

    pub fn phys_overlap_json(&mut self, x: f64, y: f64, r: f64) -> String {
        let o = self.physics.overlap(&mut self.query, x, y, r);
        self.physics.overlap_json(&o)
    }

    pub fn phys_stats_json(&self) -> String {
        self.physics.stats_json()
    }

    // ———————— A* 网格寻路（v1.5.0，对应 JS LVEngine.nav.findPath） ————————

    pub fn nav_find_path_json(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, max_expand: i32) -> String {
        self.nav.find_path(x0, y0, x1, y1, max_expand)
    }

    pub fn nav_path_stats_json(&self) -> String {
        self.nav.path_stats_json()
    }

    // ———————— 程序化噪声（v1.6.0，对应 JS LVEngine.noise） ————————

    pub fn noise_value(&mut self, x: f64, y: f64, seed: i32) -> f64 {
        self.noise.value(x, y, seed)
    }
    pub fn noise_perlin(&mut self, x: f64, y: f64, seed: i32) -> f64 {
        self.noise.perlin(x, y, seed)
    }
    pub fn noise_fbm(&mut self, x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
        self.noise.fbm(x, y, seed, octaves, lacunarity, gain)
    }
    pub fn noise_ridged(&mut self, x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
        self.noise.ridged(x, y, seed, octaves, lacunarity, gain)
    }
    pub fn noise_billow(&mut self, x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
        self.noise.billow(x, y, seed, octaves, lacunarity, gain)
    }
    pub fn noise_worley(&mut self, x: f64, y: f64, seed: i32) -> f64 {
        self.noise.worley(x, y, seed)
    }
    pub fn noise_stats_json(&self) -> String {
        self.noise.stats_json()
    }

    // ———————— 转向与群集（v1.6.0，对应 JS LVEngine.steer） ————————

    #[allow(clippy::too_many_arguments)]
    pub fn steer_add(&mut self, x: f64, y: f64, vx: f64, vy: f64, max_speed: f64, max_force: f64, group: i32) -> i32 {
        self.steer.add(x, y, vx, vy, max_speed, max_force, group)
    }
    pub fn steer_remove(&mut self, id: i32) -> i32 {
        self.steer.remove(id)
    }
    pub fn steer_clear(&mut self) -> i32 {
        self.steer.clear()
    }
    pub fn steer_count(&self) -> i32 {
        self.steer.count()
    }
    pub fn steer_set_target(&mut self, id: i32, tx: f64, ty: f64) -> i32 {
        self.steer.set_target(id, tx, ty)
    }
    pub fn steer_set_flags(&mut self, id: i32, flags: u32) -> i32 {
        self.steer.set_flags(id, flags)
    }
    pub fn steer_set_params(&mut self, id: i32, radius: f64, arrive_slow: f64, avoid_look: f64) -> i32 {
        self.steer.set_params(id, radius, arrive_slow, avoid_look)
    }
    pub fn steer_seed(&mut self, s: f64) -> i32 {
        self.steer.seed(s);
        1
    }
    pub fn steer_step(&mut self, dt: f64) -> i32 {
        self.steer.step(&mut self.query, dt)
    }
    pub fn steer_x(&self, id: i32) -> f64 {
        self.steer.pos(id).0
    }
    pub fn steer_y(&self, id: i32) -> f64 {
        self.steer.pos(id).1
    }
    pub fn steer_vx(&self, id: i32) -> f64 {
        self.steer.vel(id).0
    }
    pub fn steer_vy(&self, id: i32) -> f64 {
        self.steer.vel(id).1
    }
    pub fn steer_agent_json(&self, id: i32) -> String {
        self.steer.agent_json_of(id)
    }
    pub fn steer_dump_json(&self) -> String {
        self.steer.dump_json()
    }
    pub fn steer_stats_json(&self) -> String {
        self.steer.stats_json()
    }

    // ———————— 有限状态机（v1.6.0，对应 JS LVEngine.fsm） ————————

    pub fn fsm_create(&mut self) -> i32 {
        self.fsm.create()
    }
    pub fn fsm_destroy(&mut self, mid: i32) -> i32 {
        self.fsm.destroy(mid)
    }
    pub fn fsm_clear(&mut self, mid: i32) -> i32 {
        self.fsm.clear(mid)
    }
    pub fn fsm_add_state(&mut self, mid: i32, timeout: f64) -> i32 {
        self.fsm.add_state(mid, timeout)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn fsm_add_transition(&mut self, mid: i32, from: i32, to: i32, event: i32, var: i32, op: i32, threshold: f64) -> i32 {
        self.fsm.add_transition(mid, from, to, event, var, op, threshold)
    }
    pub fn fsm_add_var(&mut self, mid: i32, init: f64) -> i32 {
        self.fsm.add_var(mid, init)
    }
    pub fn fsm_set_var(&mut self, mid: i32, vid: i32, val: f64) -> i32 {
        self.fsm.set_var(mid, vid, val)
    }
    pub fn fsm_get_var(&self, mid: i32, vid: i32) -> f64 {
        self.fsm.get_var(mid, vid)
    }
    pub fn fsm_set_state(&mut self, mid: i32, sid: i32) -> i32 {
        self.fsm.set_state(mid, sid)
    }
    pub fn fsm_fire(&mut self, mid: i32, event: i32) -> i32 {
        self.fsm.fire(mid, event)
    }
    pub fn fsm_tick(&mut self, mid: i32, dt: f64) -> i32 {
        self.fsm.tick(mid, dt)
    }
    pub fn fsm_current(&self, mid: i32) -> i32 {
        self.fsm.current(mid)
    }
    pub fn fsm_state_time(&self, mid: i32) -> f64 {
        self.fsm.state_time(mid)
    }
    pub fn fsm_state_count(&self, mid: i32) -> i32 {
        self.fsm.state_count(mid)
    }
    pub fn fsm_machine_json(&self, mid: i32) -> String {
        self.fsm.machine_json_of(mid)
    }
    pub fn fsm_dump_json(&self) -> String {
        self.fsm.dump_json()
    }
    pub fn fsm_stats_json(&self) -> String {
        self.fsm.stats_json()
    }

    pub fn active(&self) -> bool {
        self.drs.active(self.scene.gameplay(), self.playing)
    }

    pub fn budget_ms(&self) -> f64 {
        // v1.8.7：DRS 预算 = 帧节拍对齐后的固定步长（如 144Hz 屏 60 上限 → 48 FPS 整拍 → 20.83ms）
        if self.time.fixed > 1e-6 {
            self.time.fixed * 1000.0
        } else {
            self.drs.budget(self.last_fps_cap)
        }
    }

    /// 每帧入口：
    ///   1) 用调用方传入的上一帧工时（pu/pr/pp, ms）结算上一帧：profiler.endFrame → pacing.push → drs.feed；
    ///   2) 帧率上限节流 + 时钟推进 + 固定步数计算；
    ///   3) 记录本帧 pending，等下一次 tick 结算。
    pub fn tick(&mut self, now: f64, fps_cap: i32, pu: f64, pr: f64, pp: f64) -> TickOut {
        self.resized_flag = false;
        self.last_fps_cap = fps_cap;

        // —— 1) 结算上一帧 ——
        if let Some(pd) = self.pending.take() {
            let u = if pu.is_finite() && pu >= 0.0 { pu } else { 0.0 };
            let r = if pr.is_finite() && pr >= 0.0 { pr } else { 0.0 };
            let p = if pp.is_finite() && pp >= 0.0 { pp } else { 0.0 };
            let total = self.profiler.end_frame(u, r, p, pd.steps);
            let budget = if pd.budget_ms > 0.0 { pd.budget_ms } else { self.budget_ms() };
            let raw_for_push = if pd.raw_ms > 0.0 { pd.raw_ms } else { total };
            self.pacing.push(raw_for_push, total, budget);
            if self.drs.feed_budget(pd.now, total, pd.raw_ms, budget, self.active()) {
                self.resized_flag = true;
            }
        }

        // —— 2) 帧率上限节流 + 时钟 ——
        let steps = self.time.begin_frame(now, fps_cap);
        if steps < 0 {
            return TickOut {
                skipped: true,
                steps: -1,
                dt: 0.0,
                raw_dt: 0.0,
                raw_ms: 0.0,
                fps: self.time.fps,
                drs: self.drs.scale,
                resized: self.resized_flag,
                active: self.active(),
            };
        }

        // —— 3) 记录本帧 ——
        self.pending = Some(Pending {
            steps: steps as u32,
            budget_ms: self.budget_ms(),
            raw_ms: self.time.last_raw_ms,
            now,
        });
        TickOut {
            skipped: false,
            steps,
            dt: self.time.tick_dt,
            raw_dt: self.time.raw_dt,
            raw_ms: self.time.last_raw_ms,
            fps: self.time.fps,
            drs: self.drs.scale,
            resized: self.resized_flag,
            active: self.active(),
        }
    }

    /// v1.6.3：每帧单次过桥打包（tick 结果 + 输入动作快照）。
    /// 返回逗号分隔：steps,dt,rawDt,rawMs,fps,drs,resized,active,skipped,downMask,pressedMask,releasedMask
    /// · skipped=1 时 steps=-1，不消费按键边沿（边沿留到下一执行帧，避免 30fps 节流丢按下事件）
    /// · 非跳过帧在快照后清除 pressed/released 边沿（替代单独的 inputEndFrame 过桥调用）
    pub fn tick_pack(&mut self, now: f64, fps_cap: i32, pu: f64, pr: f64, pp: f64) -> String {
        let o = self.tick(now, fps_cap, pu, pr, pp);
        let (mut d, mut prs, mut rel) = (0u32, 0u32, 0u32);
        if !o.skipped {
            let m = self.input.action_masks();
            d = m.0;
            prs = m.1;
            rel = m.2;
            self.input.end_frame();
        }
        format!(
            "{},{:.9},{:.9},{:.4},{:.3},{:.3},{},{},{},{},{},{}",
            if o.skipped { -1 } else { o.steps },
            o.dt,
            o.raw_dt,
            o.raw_ms,
            o.fps,
            o.drs,
            if o.resized { 1 } else { 0 },
            if o.active { 1 } else { 0 },
            if o.skipped { 1 } else { 0 },
            d,
            prs,
            rel
        )
    }

    /// v1.6.3：摄像机单次过桥打包（替代 camStepFast + 8×camField）
    /// 返回：x,y,ox,oy,trauma,punch,zoom,steps
    pub fn cam_step_pack(&mut self, dt: f64, tx: f64, ty: f64) -> String {
        let (st, steps) = self.cam_step_raw(dt, tx, ty);
        format!(
            "{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.5},{}",
            st.x, st.y, st.ox, st.oy, st.trauma, st.punch, st.zoom, steps
        )
    }

    // ————————————————————————— JSON 序列化（JNI / WASM 共用） —————————————————————————

    pub fn tick_json(&mut self, now: f64, fps_cap: i32, pu: f64, pr: f64, pp: f64) -> String {
        let o = self.tick(now, fps_cap, pu, pr, pp);
        if o.skipped {
            return String::from("{\"skip\":1}");
        }
        format!(
            "{{\"skip\":0,\"steps\":{},\"dt\":{:.9},\"rawDt\":{:.9},\"rawMs\":{:.4},\"fps\":{:.3},\"drs\":{:.2},\"resized\":{},\"active\":{}}}",
            o.steps,
            o.dt,
            o.raw_dt,
            o.raw_ms,
            o.fps,
            o.drs,
            if o.resized { 1 } else { 0 },
            if o.active { 1 } else { 0 }
        )
    }

    pub fn drs_stats_json(&self) -> String {
        let d = &self.drs;
        format!(
            "{{\"enabled\":{},\"active\":{},\"scale\":{},\"min\":{},\"max\":{},\"downs\":{},\"ups\":{},\"budgetMs\":{},\"lastReason\":{}}}",
            jbool(d.enabled),
            jbool(self.active()),
            jnum(d.scale),
            jnum(d.min),
            jnum(d.max),
            d.downs,
            d.ups,
            jnum(round_to(self.budget_ms(), 2)),
            jstr(&d.last_reason)
        )
    }

    pub fn pacing_json(&self) -> String {
        let s = self.pacing.stats();
        format!(
            "{{\"samples\":{},\"window\":{},\"avgMs\":{},\"p95Ms\":{},\"p99Ms\":{},\"maxMs\":{},\"fps\":{},\"low1Fps\":{},\"avgWorkMs\":{},\"hitches\":{},\"hitchRate\":{}}}",
            s.samples,
            s.window,
            jnum(s.avg_ms),
            jnum(s.p95_ms),
            jnum(s.p99_ms),
            jnum(s.max_ms),
            jnum(s.fps),
            jnum(s.low1_fps),
            jnum(s.avg_work_ms),
            s.hitches,
            jnum(s.hitch_rate)
        )
    }

    pub fn profiler_json(&self) -> String {
        let a = &self.profiler.avg;
        let l = &self.profiler.last;
        format!(
            "{{\"avg\":{{\"update\":{},\"render\":{},\"present\":{},\"total\":{}}},\"last\":{{\"update\":{},\"render\":{},\"present\":{},\"total\":{},\"steps\":{}}},\"samples\":{}}}",
            jnum(round_to(a.update, 3)),
            jnum(round_to(a.render, 3)),
            jnum(round_to(a.present, 3)),
            jnum(round_to(a.total, 3)),
            jnum(round_to(l.update, 3)),
            jnum(round_to(l.render, 3)),
            jnum(round_to(l.present, 3)),
            jnum(round_to(l.total, 3)),
            l.steps,
            self.profiler.samples
        )
    }

    pub fn overlay_json(&self) -> String {
        let p = self.pacing.stats();
        let a = &self.profiler.avg;
        format!(
            "{{\"fps\":{},\"low1\":{},\"total\":{},\"u\":{},\"r\":{},\"p\":{},\"steps\":{},\"samples\":{},\"drs\":{},\"enabled\":{},\"segs\":{},\"rays\":{},\"navFlows\":{},\"navCells\":{},\"animActive\":{},\"physCalls\":{},\"noiseCalls\":{},\"steerAgents\":{},\"fsmMachines\":{}}}",
            jnum(round_to(self.time.fps, 1)),
            jnum(p.low1_fps),
            jnum(round_to(a.total, 1)),
            jnum(round_to(a.update, 1)),
            jnum(round_to(a.render, 1)),
            jnum(round_to(a.present, 1)),
            self.profiler.last.steps,
            self.profiler.samples,
            jnum(self.drs.scale),
            if self.drs.enabled { 1 } else { 0 },
            self.query.segs,
            self.query.rays,
            self.nav.flows,
            self.nav.last_visited,
            self.anim.active(),
            self.physics.stats.calls,
            self.noise.stats.calls,
            self.steer.count(),
            self.fsm.machines.len()
        )
    }

    pub fn info_json(&self) -> String {
        let a = &self.profiler.avg;
        // 载体内核形态：APK = JNI + liblvengine.so；浏览器 = 内嵌 lvengine.wasm（同一份 Rust 代码的 wasm32 构建）
        let (kind, lib) = if cfg!(target_arch = "wasm32") { ("wasm", "lvengine.wasm") } else { ("jni", "liblvengine.so") };
        format!(
            "{{\"version\":{},\"lib\":{},\"kind\":{},\"abi\":{},\"core\":\"rust\",\"fps\":{},\"frame\":{},\"samples\":{},\"avgMs\":{{\"update\":{},\"render\":{},\"present\":{},\"total\":{}}},\"lastSteps\":{},\"drs\":{},\"pacing\":{},\"fixedStepMs\":{},\"maxSteps\":{},\"vsyncMs\":{},\"stride\":{},\"pacedFps\":{},\"paceChanges\":{},\"running\":{},\"scene\":{},\"sceneLabel\":{},\"playing\":{},\"active\":{},\"points\":{},\"rng\":{},\"query\":{},\"nav\":{},\"camera\":{},\"input\":{},\"anim\":{},\"physics\":{},\"noise\":{},\"steer\":{},\"fsm\":{}}}",
            jstr(VERSION),
            jstr(lib),
            jstr(kind),
            jstr(std::env::consts::ARCH),
            jnum(round_to(self.time.fps, 1)),
            self.time.frame,
            self.profiler.samples,
            jnum(round_to(a.update, 3)),
            jnum(round_to(a.render, 3)),
            jnum(round_to(a.present, 3)),
            jnum(round_to(a.total, 3)),
            self.profiler.last.steps,
            self.drs_stats_json(),
            self.pacing_json(),
            jnum(round_to(self.time.fixed * 1000.0, 2)),
            self.time.max_steps,
            jnum(round_to(self.time.vsync_ms, 3)),
            self.time.stride.max(1),
            jnum(round_to(self.time.paced_fps, 2)),
            self.time.pace_changes,
            jbool(self.running),
            self.scene.index(),
            jstr(self.scene.label()),
            jbool(self.playing),
            jbool(self.active()),
            SCENE_COUNT,
            self.rng_stats_json(),
            self.query_stats_json(),
            self.nav_stats_json(),
            self.cam_stats_json(),
            self.input_stats_json(),
            self.anim_stats_json(),
            self.phys_stats_json(),
            self.noise_stats_json(),
            self.steer_stats_json(),
            self.fsm_stats_json()
        )
    }

    /// 原生侧自检项（与 JS 侧 check 同结构：{name, ok, detail}）
    pub fn selftest_json(&self) -> String {
        let t = &self.time;
        let d = &self.drs;
        let pk = self.pacing.stats();
        let hs = if t.fixed > 1e-6 { 1.0 / t.fixed } else { 0.0 };
        let refresh_hz = if t.vsync_ms > 0.0 { 1000.0 / t.vsync_ms } else { 0.0 };
        let mut items: Vec<(String, bool, String)> = Vec::new();

        items.push((
            String::from("固定时间步（Rust）"),
            t.fixed > 0.0 && t.fixed <= 0.05 && t.max_steps >= 1,
            format!(
                "{}Hz × ≤{} 子步 · 屏 {:.0}Hz / {} 拍整拍（{:.1} FPS）· 已跑 {} 帧",
                round_to(hs, 1),
                t.max_steps,
                refresh_hz,
                t.stride.max(1),
                t.paced_fps,
                t.frame
            ),
        ));
        items.push((
            String::from("动态分辨率（Rust）"),
            !d.enabled || (d.scale >= d.min - 1e-9 && d.scale <= d.max + 1e-9),
            format!(
                "{} · ×{:.2} · 预算 {:.1}ms · 降{} / 升{} · {}",
                if d.enabled { "开" } else { "关" },
                d.scale,
                self.budget_ms(),
                d.downs,
                d.ups,
                d.last_reason
            ),
        ));
        items.push((
            String::from("主循环运行中（Rust）"),
            self.running || t.frame > 0,
            format!(
                "{} · 原生帧计数 {} · 场景 {}",
                if self.running { "running" } else { "stopped" },
                t.frame,
                self.scene.label()
            ),
        ));
        items.push((
            String::from("帧时间遥测（Rust）"),
            pk.samples == 0 || (pk.window > 0 && pk.avg_ms > 0.0 && pk.low1_fps > 0.0),
            format!(
                "样本 {} · 均值 {:.1}ms · p95 {:.1} · 1%low {:.0}fps · hitch {}",
                pk.samples, pk.avg_ms, pk.p95_ms, pk.low1_fps, pk.hitches
            ),
        ));
        items.push((
            String::from("剖析器采样（Rust）"),
            self.profiler.samples == 0 || self.profiler.avg.total > 0.0,
            format!(
                "{} 帧 · 均值 {:.1}ms · 步 {}",
                self.profiler.samples,
                self.profiler.avg.total,
                self.profiler.last.steps
            ),
        ));

        // 随机源用副本做一次真实抽样（不改引擎状态）：值须有限且落在 [0,1)，且副本计数 +1
        let mut rr = self.rng;
        let rv = rr.next_f64();
        items.push((
            String::from("随机数发生器（Rust）"),
            rv.is_finite() && (0.0..1.0).contains(&rv) && rr.draws() == self.rng.draws() + 1,
            format!(
                "SplitMix64 · 种子 {} · 已抽 {} 次 · 实测 {:.4}",
                self.rng.seed_value(),
                self.rng.draws(),
                rv
            ),
        ));

        // 内容校验：用标准向量自证 CRC32 实现正确（"123456789" → cbf43926，"a" → e8b7be43）
        let v1 = crc32(b"123456789");
        let v2 = crc32(b"a");
        items.push((
            String::from("内容校验（Rust）"),
            v1 == 0xCBF4_3926 && v2 == 0xE8B7_BE43 && crc32(b"") == 0,
            format!("CRC32 标准向量 123456789 → {} · a → {} · 空串 → 0", hex8(v1), hex8(v2)),
        ));

        // 碰撞查询（v1.3.8）：世界已装载时核对注册表/网格一致性并做一次只读探测（不改状态）
        let qs = self.query.stats();
        let q_ok = if self.query.ready {
            qs.colliders > 0 && qs.cols > 0 && qs.rows > 0 && qs.cells > 0 && qs.non_empty > 0 && qs.entries > 0
        } else {
            qs.colliders == 0
        };
        items.push((
            String::from("碰撞查询（Rust）"),
            q_ok,
            if self.query.ready {
                format!(
                    "碰撞体 {}（墙 {} / 矩形 {} / 圆 {}）· 网格 {}×{} 格（{}px）· 登记 {} 槽 · 已查 段{} / 射线{} · 阻挡{} / 命中{}",
                    qs.colliders, qs.walls, qs.rects, qs.circles, qs.cols, qs.rows, qs.cell, qs.entries, qs.segs, qs.rays, qs.blocked, qs.hits
                )
            } else {
                String::from("尚未装载（当前无活动地图）· 精确射线 / 通道测试待命")
            },
        ));

        // 导航流场（v1.4.0）：就绪时核对统计一致性；未烘焙时待命
        let ns = self.nav.stats();
        let nav_ok = if ns.ready {
            ns.cols > 0 && ns.rows > 0 && ns.cells == ns.cols * ns.rows && ns.blocked + ns.free == ns.cells && (ns.flows == 0 || ns.last_visited > 0)
        } else {
            ns.cells == 0 && ns.flows == 0
        };
        items.push((
            String::from("导航流场（Rust）"),
            nav_ok,
            if ns.ready {
                format!(
                    "网格 {}×{}（{}px · 膨胀 {}）· 阻挡 {}/{} 格 · 流场 {} 次 · 方向 {} 次 · 最近展开 {} 格",
                    ns.cols, ns.rows, ns.cell, ns.pad, ns.blocked, ns.cells, ns.flows, ns.dirs, ns.last_visited
                )
            } else {
                String::from("尚未烘焙（当前无活动地图）· 流场寻路待命")
            },
        ));

        // 摄像机（v1.4.0）
        let cs = &self.camera;
        let cam_ok = if cs.configured {
            cs.vw > 0.0 && cs.vh > 0.0 && cs.w > 0.0 && cs.h > 0.0 && cs.x.is_finite() && cs.y.is_finite() && cs.trauma >= 0.0 && cs.trauma <= crate::camera::TRAUMA_MAX + 1e-9 && cs.punch >= 0.0 && cs.punch <= crate::camera::PUNCH_MAX + 1e-9
        } else {
            cs.steps == 0 && cs.trauma == 0.0 && cs.punch == 0.0
        };
        items.push((
            String::from("摄像机跟随（Rust）"),
            cam_ok,
            if cs.configured {
                format!(
                    "视口 {}×{} · 世界 {}×{} · 步进 {} 帧 · 震屏 {:.2} / 冲击 {:.2} · 位置 ({:.0},{:.0})",
                    round_to(cs.vw, 0), round_to(cs.vh, 0), round_to(cs.w, 0), round_to(cs.h, 0), cs.steps, cs.trauma, cs.punch, cs.x, cs.y
                )
            } else {
                String::from("未配置（当前无活动视口）· 跟随 / 边界钳制 / 震屏待命")
            },
        ));

        // 输入映射（v1.4.0）
        let ia = &self.input;
        let n_act = ia.stats_actions();
        let n_keys = ia.stats_keys();
        let n_bound = ia.stats_bound_codes();
        let inp_ok = n_act <= crate::input::MAX_ACTIONS && n_keys <= crate::input::MAX_KEYS && (n_act == 0 || n_bound > 0);
        items.push((
            String::from("输入映射（Rust）"),
            inp_ok,
            format!(
                "{} 个动作 · {} 个绑定键 · 按住记录 {} 键 · 摇杆死区 {:.2} / 曲线 {:.2}",
                n_act, n_bound, n_keys, crate::input::DEFAULT_DZ, crate::input::DEFAULT_CURVE
            ),
        ));

        // 补间动画（v1.5.0）：clone 副本演练 quadOut 0→10 / 0.5s，不污染引擎状态
        {
            let mut ta = self.anim.clone();
            let tid = ta.start(0.0, 10.0, 0.5, 2, 0.0, false, 0, 0);
            let mid = if tid > 0 {
                ta.tick(0.25);
                ta.value(tid).unwrap_or(f64::NAN)
            } else {
                f64::NAN
            };
            let fin_v = if tid > 0 {
                ta.tick(1.0);
                ta.value(tid).unwrap_or(f64::NAN)
            } else {
                f64::NAN
            };
            let ok = tid > 0 && (mid - 7.5).abs() < 1e-6 && ta.done(tid) == 1 && (fin_v - 10.0).abs() < 1e-9;
            items.push((
                String::from("补间动画（Rust）"),
                ok,
                format!(
                    "缓动 {} 种 · 活跃 {} · 演练 0→10 / 0.5s quadOut：t=0.25s 得 {:.3} · 完结 {:.1}",
                    crate::anim::EASE_COUNT,
                    self.anim.active(),
                    mid,
                    fin_v
                ),
            ));
        }
        // 碰撞求解（v1.5.0）：独立小世界演练（不读写引擎碰撞世界）
        {
            let mut pq = crate::physics::test_world(&[(300.0, 200.0, 340.0, 420.0)], &[], 1000.0, 600.0);
            let mut pp = Physics::new();
            let pr = pp.move_circle(&mut pq, 250.0, 260.0, 10.0, 200.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
            let po = pp.overlap(&mut pq, 293.0, 300.0, 10.0);
            let ok = pr.ok && pr.hit && (pr.x - 290.0).abs() < 0.05 && po.hit && (po.depth - 3.0).abs() < 1e-6;
            items.push((
                String::from("碰撞求解（Rust）"),
                ok,
                format!(
                    "演练：侧撞停于 x={:.1}（墙 x=300 · r=10）· 穿透探测 {:.1}px · 已解算 {} 次",
                    pr.x, po.depth, self.physics.stats.calls
                ),
            ));
        }
        // 网格寻路（v1.5.0）：nav 就绪时 clone 副本演练 A*；未烘焙时待命
        {
            let (ok, detail) = if self.nav.ready && self.nav.cols > 0 && self.nav.rows > 0 {
                let mut nv = self.nav.clone();
                let cols = nv.cols as i32;
                let rows = nv.rows as i32;
                let mut f1: i32 = -1;
                let mut f2: i32 = -1;
                for i in 0..(cols * rows) {
                    if nv.blocked[i as usize] == 0 {
                        if f1 < 0 {
                            f1 = i;
                        }
                        f2 = i;
                    }
                }
                if f1 >= 0 && f2 >= 0 {
                    let (x0, y0) = nv.cell_center(f1);
                    let (x1, y1) = nv.cell_center(f2);
                    let js = nv.find_path(x0, y0, x1, y1, 0);
                    let ok = js.contains("\"ok\":1") && nv.path_len >= 1;
                    (
                        ok,
                        format!(
                            "演练：{} 格自由网格 · 路点 {} 个 / 原始 {} 格 · 展开 {} 格 · 已寻路 {} 次",
                            cols * rows,
                            nv.path_len,
                            nv.path_steps,
                            nv.path_expanded,
                            self.nav.paths
                        ),
                    )
                } else {
                    (true, String::from("网格全阻挡 · 待命"))
                }
            } else {
                (self.nav.paths == 0, String::from("尚未烘焙（当前无活动地图）· A* 寻路待命"))
            };
            items.push((String::from("网格寻路（Rust）"), ok, detail));
        }
        // 程序化噪声（v1.6.0）：纯函数演练
        {
            let v = crate::noise::value2(3.3, 4.7, 9);
            let p = crate::noise::perlin2(3.3, 4.7, 9);
            let f4 = crate::noise::fbm2(3.3, 4.7, 9, 4, 2.0, 0.5);
            let w = crate::noise::worley2(3.3, 4.7, 9);
            let ok = (0.0..1.0).contains(&v) && p.abs() <= 1.0 && f4.abs() <= 1.0 && w >= 0.0 && w < 2.0 && (crate::noise::perlin2(3.0, 5.0, 9)).abs() < 1e-12;
            items.push((
                String::from("程序化噪声（Rust）"),
                ok,
                format!("value={:.3} · perlin={:.3} · fbm4={:.3} · worley={:.3} · 已调用 {} 次", v, p, f4, w, self.noise.stats.calls),
            ));
        }
        // 转向群集（v1.6.0）：独立小池演练（不改引擎群集池）
        {
            let mut ss = SteerSystem::new();
            let sid = ss.add(0.0, 0.0, 0.0, 0.0, 100.0, 1000.0, 0);
            ss.set_target(sid, 500.0, 0.0);
            ss.set_flags(sid, crate::steer::ATT_SEEK);
            let mut dq = crate::physics::test_world(&[], &[], 1000.0, 600.0);
            ss.step(&mut dq, 1.0 / 60.0);
            let vx = ss.vel(sid).0;
            let ok = (vx - 100.0 / 60.0).abs() < 1e-9;
            items.push((
                String::from("转向群集（Rust）"),
                ok,
                format!("演练：seek 1 帧 vx={:.3}（上限 1.667）· 活跃智能体 {}", vx, self.steer.count()),
            ));
        }
        // 状态机（v1.6.0）：独立小机演练（不改引擎状态机池）
        {
            let mut ff = FsmSystem::new();
            let mid = ff.create();
            let a = ff.add_state(mid, -1.0);
            let b = ff.add_state(mid, -1.0);
            let gv = ff.add_var(mid, 0.0);
            let _ = ff.add_transition(mid, a, b, 7, -1, 0, 0.0);
            let _ = ff.add_transition(mid, b, a, crate::fsm::EVENT_ALWAYS, gv, crate::fsm::OP_GE, 1.0);
            ff.set_state(mid, a);
            let s1 = ff.fire(mid, 7);
            ff.set_var(mid, gv, 1.5);
            let s2 = ff.tick(mid, 0.016);
            let ok = s1 == b && s2 == a && ff.current(mid) == a;
            items.push((
                String::from("状态机（Rust）"),
                ok,
                format!("演练：idle --e7--> chase --var≥1--> idle · 切换 {} 次 · 状态机 {}", ff.stats.taken, self.fsm.machines.len()),
            ));
        }


        let mut out = String::from("[");
        for (i, (name, ok, detail)) in items.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"name\":{},\"ok\":{},\"detail\":{}}}",
                jstr(name),
                jbool(*ok),
                jstr(detail)
            ));
        }
        out.push(']');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_flow_feeds_previous_frame_and_tracks_steps() {
        let mut e = Engine::new();
        e.set_scene(2, true); // chapter + playing
        e.set_running(true);
        e.resync(0.0);
        let mut now = 0.0;
        let mut total_steps = 0;
        for i in 1..=90 {
            now = i as f64 * 16.6667;
            let o = e.tick(now, 0, 3.0, 7.0, 4.0); // 上一帧 14ms 工时
            assert!(!o.skipped);
            assert!(o.steps <= 1);
            total_steps += o.steps;
        }
        // 第 1 帧没有上一帧可结算；之后 89 帧被结算
        assert_eq!(e.profiler.samples, 89);
        assert_eq!(e.pacing.total, 89);
        assert!((e.profiler.avg.total - 14.0).abs() < 0.6);
        assert!(total_steps >= 88 && total_steps <= 90);
        assert!(e.time.frame == 90);
    }

    #[test]
    fn drs_only_active_in_gameplay_playing() {
        let mut e = Engine::new();
        e.set_scene(1, false); // attract
        assert!(!e.active());
        e.set_scene(2, false); // chapter but paused
        assert!(!e.active());
        e.set_scene(2, true);
        assert!(e.active());
        // 在 chapter 里减速 12 预热 + 30 帧慢帧 → 降档并在 tick 结果里 resized=1
        e.resync(0.0);
        let mut now = 0.0;
        let mut saw_resize = false;
        for i in 0..60 {
            now = 1000.0 + i as f64 * 16.6667;
            let o = e.tick(now, 0, 18.0, 14.0, 6.0); // 38ms 工时 > 16.7ms 预算 → 慢
            if o.resized {
                saw_resize = true;
            }
        }
        assert!(saw_resize, "慢帧应在某次 tick 里报告 resized");
        assert!(e.drs.scale < 1.0);
        // v1.3.4：时间窗提前结算 + 严重卡顿大步降档 → 60 帧慢帧会降多档；记下当前降档次数
        let downs_before = e.drs.downs;
        assert!(downs_before >= 1);
        // 换成 non-gameplay 场景 → v1.6.4 保留已降档系数（不重建画布），且慢帧不再触发降档
        let learned = e.drs.scale;
        assert!(learned < 1.0);
        e.set_scene(7, false); // boat
        assert_eq!(e.drs.scale, learned, "切场景保留已学到的 DRS 系数");
        for _ in 0..120 {
            now += 16.6667;
            e.tick(now, 0, 15.0, 20.0, 8.0);
        }
        assert_eq!(e.drs.scale, learned, "非 gameplay 场景 DRS 不生效且不改系数");
        assert_eq!(e.drs.downs, downs_before, "离开场景后不再累计降档");
    }

    #[test]
    fn scene_switch_preserves_drs_scale() {
        // v1.6.4：切场景不重置 DRS 系数（防止暂停/切章/进出室内时画布重建 + 整屏重烘造成周期性卡顿）
        let mut e = Engine::new();
        e.set_scene(2, true);
        e.drs.scale = 0.7;
        e.drs.hold_after_drop = true;
        assert!(!e.set_scene(1, false), "保留系数 → 不因本调用要求 resize");
        assert!((e.drs.scale - 0.7).abs() < 1e-9);
        assert!(e.drs.hold_after_drop);
        assert!(!e.set_scene(1, false), "同场景重复设置不触发");
        // 显式 drs_reset 才回到 1× 并解锁升档
        assert!(e.drs_reset());
        assert!((e.drs.scale - 1.0).abs() < 1e-9);
        assert!(!e.drs.hold_after_drop);
    }

    #[test]
    fn fps_cap_skip_returns_skip_json_and_keeps_pending_semantics() {
        let mut e = Engine::new();
        e.set_scene(2, true);
        e.resync(0.0);
        let mut now = 0.0;
        let mut skip = 0;
        let mut ran = 0;
        for i in 1..=120 {
            now = i as f64 * 16.6667;
            let s = e.tick_json(now, 30, 2.0, 5.0, 3.0);
            if s.contains("\"skip\":1") {
                skip += 1;
            } else {
                ran += 1;
                assert!(s.contains("\"steps\""));
            }
        }
        // v1.8.7：首拍先建立刷新估计（1 帧），次拍锁定量化跨度（stride=2 且强制接受 1 帧），之后严格 2 拍 1 执行
        assert_eq!(ran, 61);
        assert_eq!(skip, 59);
        // 60 帧渲染：每帧在「下一次 tick 入口」被结算（即使那次 tick 被节流），故 60 次
        assert_eq!(e.profiler.samples, 60);
    }

    #[test]
    fn json_payloads_are_parseable_structurally() {
        let mut e = Engine::new();
        e.set_scene(2, true);
        e.resync(0.0);
        e.tick(16.0, 0, 0.0, 0.0, 0.0);
        e.tick(33.0, 0, 2.0, 5.0, 3.0);
        for s in [
            e.drs_stats_json(),
            e.pacing_json(),
            e.profiler_json(),
            e.overlay_json(),
            e.info_json(),
            e.selftest_json(),
        ] {
            assert!(s.starts_with('{') || s.starts_with('['));
            assert_eq!(s.matches('{').count(), s.matches('}').count(), "花括号配对: {}", s);
            assert_eq!(s.matches('[').count(), s.matches(']').count());
        }
    }

    #[test]
    fn hash32_matches_crc32_reference() {
        let e = Engine::new();
        assert_eq!(e.hash32("123456789"), 0xCBF4_3926);
        assert_eq!(e.hash32(""), 0);
        assert_ne!(e.hash32("血羔晚祷"), e.hash32("血羔晚祷 "));
        let st = e.selftest_json();
        assert!(st.contains("内容校验（Rust）"), "{}", st);
    }

    #[test]
    fn rng_seed_is_reproducible_through_engine() {
        let mut a = Engine::new();
        let mut b = Engine::new();
        a.rng_seed(99.0);
        b.rng_seed(99.0);
        for _ in 0..8 {
            assert_eq!(a.rng_next(), b.rng_next());
        }
        assert!(a.rng_stats_json().contains("\"draws\":8"), "{}", a.rng_stats_json());
        assert!(a.info_json().contains("\"rng\":{"));
        // selftest 不应改动真实随机源计数
        let before = a.rng.draws();
        let st = a.selftest_json();
        assert!(st.contains("随机数发生器（Rust）"), "{}", st);
        assert_eq!(a.rng.draws(), before);
    }

    #[test]
    fn selftest_all_ok_after_normal_use() {
        let mut e = Engine::new();
        e.set_scene(2, true);
        e.set_running(true);
        e.resync(0.0);
        for i in 1..=30 {
            e.tick(i as f64 * 16.6667, 0, 2.0, 4.0, 3.0);
        }
        let s = e.selftest_json();
        assert!(!s.contains("\"ok\":false"), "selfest 应全部通过: {}", s);
        assert_eq!(s.matches("\"ok\":true").count(), 17);
    }

    #[test]
    fn query_world_through_engine() {
        let mut e = Engine::new();
        // 未装载时 selftest 也带碰撞查询项（待命状态）
        let st0 = e.selftest_json();
        assert!(st0.contains("碰撞查询（Rust）") && st0.contains("尚未装载"), "{}", st0);
        // 登记 1 墙 + 1 矩形 + 1 圆
        e.col_begin(160.0, 40.0, 1000.0, 600.0);
        assert_eq!(e.col_add_box(0, 0, 300.0, 200.0, 340.0, 280.0), 1);
        assert_eq!(e.col_add_box(1, 1, 500.0, 300.0, 560.0, 360.0), 1);
        assert_eq!(e.col_add_circle(2, 150.0, 150.0, 30.0), 1);
        assert_eq!(e.col_end(), 3);
        assert!(e.query.ready);
        // 通道：穿墙被阻 / 墙上方畅通 / skipWalls 放行
        assert!(!e.query_clear(100.0, 240.0, 420.0, 240.0, 0.0, 0));
        assert!(e.query_clear(100.0, 100.0, 420.0, 100.0, 0.0, 0));
        assert!(e.query_clear(100.0, 240.0, 420.0, 240.0, 0.0, 1));
        assert!(!e.query_clear(450.0, 330.0, 600.0, 330.0, 0.0, 1));
        // 射线：从 (0,240) 向右 → 墙左面 t=300，法线 (-1,0)，id 0
        assert!(e.query_ray(0.0, 240.0, 1.0, 0.0, 900.0, 0));
        assert!((e.hit_t() - 300.0).abs() < 1e-9, "t={}", e.hit_t());
        assert!((e.hit_nx() + 1.0).abs() < 1e-9 && e.hit_ny().abs() < 1e-9);
        assert_eq!(e.hit_id(), 0);
        assert_eq!(e.hit_kind(), 0);
        // 从 (0,150) 向右 → 先命中圆 (t = 120)，id 2 kind 2
        assert!(e.query_ray(0.0, 150.0, 1.0, 0.0, 900.0, 0));
        assert!((e.hit_t() - 120.0).abs() < 1e-9, "t={}", e.hit_t());
        assert_eq!((e.hit_id(), e.hit_kind()), (2, 2));
        // skipWalls：从 (0,240) 向右跳过墙 → 无其它碰撞体 → 未命中
        assert!(!e.query_ray(0.0, 240.0, 1.0, 0.0, 900.0, 1));
        // info / overlay / stats JSON 含 query 字段
        let inf = e.info_json();
        assert!(inf.contains("\"query\":{\"ready\":true,\"colliders\":3"), "{}", inf);
        assert!(inf.contains("\"walls\":1,\"rects\":1,\"circles\":1"));
        let ov = e.overlay_json();
        assert!(ov.contains("\"segs\":4,\"rays\":3"), "{}", ov);
        let qs = e.query_stats_json();
        assert!(qs.contains("\"blocked\":2") && qs.contains("\"hits\":2"), "{}", qs);
        // 装载后 selftest 项通过且 detail 给出网格信息（先跑一帧让「主循环运行中」项成立）
        e.set_running(true);
        e.resync(0.0);
        e.tick(16.7, 0, 1.0, 1.0, 1.0);
        let st = e.selftest_json();
        assert!(!st.contains("\"ok\":false"), "{}", st);
        assert!(st.contains("碰撞体 3（墙 1 / 矩形 1 / 圆 1）"), "{}", st);
        // init() 重置引擎时一并清空查询世界
        e.init();
        assert!(!e.query.ready && e.query.colliders.is_empty());
        assert!(e.query_clear(100.0, 240.0, 420.0, 240.0, 0.0, 0), "未装载时 clear 视为畅通");
    }

    #[test]
    fn nav_camera_input_through_engine() {
        let mut e = Engine::new();
        // —— 导航 ——
        assert_eq!(e.nav_build(32.0, 14.0, 1000.0, 600.0), -1, "尚未登记碰撞世界 → 失败");
        e.col_begin(160.0, 40.0, 1000.0, 600.0);
        e.col_add_box(0, 0, 300.0, 200.0, 340.0, 280.0);
        e.col_add_box(1, 1, 500.0, 300.0, 560.0, 360.0);
        e.col_add_circle(2, 150.0, 150.0, 30.0);
        assert_eq!(e.col_end(), 3);
        let n = e.nav_build(32.0, 14.0, 1000.0, 600.0);
        assert!(n > 0 && e.nav.ready, "n={}", n);
        let v = e.nav_flow(950.0, 320.0, 56);
        assert!(v > 0);
        let (dx, dy) = e.nav_dir(100.0, 320.0);
        assert!(dx > 0.0 && (dx * dx + dy * dy - 1.0).abs() < 1e-9, "{} {}", dx, dy);
        let dump = e.nav_dump_flow();
        assert!(dump.starts_with("d;") && dump.matches('/').count() == e.nav.rows - 1, "{}", &dump[..60.min(dump.len())]);
        let grid = e.nav_dump_grid();
        assert!(grid.starts_with("w;") && grid.contains('1') && grid.matches('/').count() == e.nav.rows - 1);
        assert!(e.nav_stats_json().contains("\"ready\":true"));
        assert_eq!(e.nav_focus_x(), 950.0);
        let o1 = e.overlay_json();
        assert!(o1.contains(&format!("\"navFlows\":1,\"navCells\":{}", v)), "{}", o1);
        let i1 = e.info_json();
        assert!(i1.contains("\"nav\":{\"ready\":true") && i1.contains("\"camera\":{") && i1.contains("\"input\":{"), "{}", i1);
        // —— 摄像机 ——
        assert_eq!(e.cam_configure(800.0, 600.0, 1000.0, 600.0), 1);
        assert_eq!(e.cam_configure(f64::NAN, 600.0, 1000.0, 600.0), 0);
        e.cam_snap(500.0, 300.0);
        let j1 = e.cam_step_json(0.016, 5000.0, -50.0);
        assert!(j1.contains("\"x\":") && j1.contains("\"zoom\":1,"), "{}", j1);
        assert!(e.cam_x() <= 600.0 + 1e-9 && e.cam_y() >= 300.0 - 1e-9, "钳制: {} {}", e.cam_x(), e.cam_y());
        let draws_before = e.rng.draws();
        e.cam_shake(1.0);
        e.cam_punch(0.5);
        let j2 = e.cam_step_json(0.016, 500.0, 300.0);
        assert!(j2.contains("\"ox\":") && j2.contains("\"zoom\":"), "{}", j2);
        assert_eq!(e.rng.draws(), draws_before + 2, "震屏偏移走引擎随机源");
        assert!(e.cam_zoom() > 1.0);
        e.cam_reset();
        assert_eq!((e.cam_ox(), e.cam_oy()), (0.0, 0.0));
        assert!(e.cam_stats_json().contains("\"steps\":2,"), "{}", e.cam_stats_json());
        // —— 输入 ——
        assert_eq!(e.input_bind("up", "KeyW", false), 1);
        assert_eq!(e.input_bind("dash", "Space", false), 1);
        assert_eq!(e.input_bind("dash", "ShiftLeft", true), 1);
        assert_eq!(e.input_key_down("KeyW"), 1);
        assert!(e.input_down("up") && e.input_pressed("up") && !e.input_released("up"));
        e.input_end_frame();
        assert!(e.input_down("up") && !e.input_pressed("up"));
        assert_eq!(e.input_key_up("KeyW"), 1);
        assert!(!e.input_down("up") && e.input_released("up"));
        let (sx, sy, sl) = e.input_stick(0.0, -1.0, 0.0, 0.0);
        assert!((sx).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9 && (sl - 1.0).abs() < 1e-9);
        let ij = e.input_stats_json();
        assert!(ij.contains("\"name\":\"dash\",\"keys\":[\"Space\",\"ShiftLeft\"]"), "{}", ij);
        // init() 一并复位三个新子系统
        e.init();
        assert!(!e.nav.ready && e.nav.stats().flows == 0);
        assert!(!e.camera.configured && e.camera.steps == 0);
        assert_eq!(e.input.stats_actions(), 0);
    }

    #[test]
    fn selftest_subsystems_active_and_dormant_states_pass() {
        // 待命状态（新引擎）
        let mut e = Engine::new();
        e.set_running(true);
        e.resync(0.0);
        e.tick(16.7, 0, 1.0, 1.0, 1.0);
        let s0 = e.selftest_json();
        assert!(!s0.contains("\"ok\":false"), "{}", s0);
        assert_eq!(s0.matches("\"ok\":true").count(), 17);
        assert!(s0.contains("尚未烘焙") && s0.contains("未配置") && s0.contains("0 个动作"), "{}", s0);
        // 活动状态
        e.col_begin(160.0, 40.0, 640.0, 640.0);
        e.col_add_box(0, 0, 100.0, 100.0, 200.0, 200.0);
        e.col_end();
        assert!(e.nav_build(32.0, 0.0, 640.0, 640.0) > 0);
        assert!(e.nav_flow(500.0, 500.0, 0) > 0);
        e.cam_configure(640.0, 480.0, 640.0, 640.0);
        e.cam_snap(320.0, 320.0);
        e.cam_step_json(0.016, 400.0, 400.0);
        e.input_bind("up", "KeyW", false);
        e.input_bind("dash", "Space", false);
        e.input_key_down("KeyW");
        let s1 = e.selftest_json();
        assert!(!s1.contains("\"ok\":false"), "{}", s1);
        assert_eq!(s1.matches("\"ok\":true").count(), 17);
        assert!(s1.contains("网格 20×20") && s1.contains("2 个动作 · 2 个绑定键"), "{}", s1);
    }

    #[test]
    fn tick_pack_carries_fields_and_input_masks_then_clears_edges() {
        let mut e = Engine::new();
        e.set_running(true);
        e.resync(1000.0);
        // 两个动作：0=up 绑 KeyW / 1=dash 绑 Space
        assert_eq!(e.input_bind("up", "KeyW", false), 1);
        assert_eq!(e.input_bind("dash", "Space", false), 1);
        e.input_key_down("KeyW");
        let s = e.tick_pack(1016.7, 0, 1.0, 2.0, 3.0);
        let a: Vec<&str> = s.split(',').collect();
        assert_eq!(a.len(), 12, "{}", s);
        assert_eq!(a[0], "1");                       // steps
        assert!(a[1].parse::<f64>().unwrap() > 0.0); // dt
        assert_eq!(a[6], "0");                       // resized
        assert_eq!(a[8], "0");                       // skipped
        let d: u32 = a[9].parse().unwrap();
        let p: u32 = a[10].parse().unwrap();
        let r: u32 = a[11].parse().unwrap();
        assert_eq!(d & 1, 1, "up held");             // up down
        assert_eq!(p & 1, 1, "up pressed edge");     // up pressed
        assert_eq!(r, 0);
        // tick_pack 已消费边沿：第二次快照不再有 pressed，down 仍在
        let s2 = e.tick_pack(1033.4, 0, 1.0, 2.0, 3.0);
        let a2: Vec<&str> = s2.split(',').collect();
        assert_eq!(a2[10].parse::<u32>().unwrap(), 0, "pressed cleared");
        assert_eq!(a2[9].parse::<u32>().unwrap() & 1, 1, "still down");
        // 松开后 released 边沿同样随包下发
        e.input_key_up("KeyW");
        let s3 = e.tick_pack(1050.0, 0, 1.0, 2.0, 3.0);
        let a3: Vec<&str> = s3.split(',').collect();
        assert_eq!(a3[11].parse::<u32>().unwrap() & 1, 1, "released edge");
        // 30fps 节流跳帧（60Hz 屏上限 30 → 整拍 stride=2）：跳过帧 steps=-1 / skipped=1，且不消费边沿（下一执行帧仍能取到）
        e.resync(2000.0);
        e.input_key_down("Space");
        let p1 = e.tick_pack(2000.0, 30, 1.0, 1.0, 1.0);   // 建立刷新估计
        let _ = p1;
        let _ = e.tick_pack(2000.0 + 16.6667, 30, 1.0, 1.0, 1.0); // 锁定整拍 stride=2
        e.input_key_down("KeyW");                           // 整拍锁定后按下
        e.input_key_up("KeyW");                             // 产生边沿
        let mut saw_skip = false;
        let mut kept_edge = false;
        for k in 2..12 {
            let sk = e.tick_pack(2000.0 + k as f64 * 16.6667, 30, 1.0, 1.0, 1.0);
            let ak: Vec<&str> = sk.split(',').collect();
            if ak[0] == "-1" && ak[8] == "1" {
                saw_skip = true;
                continue;
            }
            let rel: u32 = ak[11].parse().unwrap();
            if ak[8] == "0" {
                kept_edge = true;
                assert_eq!(rel & 1, 1, "released edge survived skipped frames: {}", sk);
                break;
            }
        }
        assert!(saw_skip && kept_edge, "expected skipped frame then execution with preserved edge");
    }

    #[test]
    fn cam_step_pack_and_stick_pack_format_expected() {
        let mut e = Engine::new();
        e.cam_configure(640.0, 480.0, 2000.0, 2000.0);
        e.cam_snap(1000.0, 1000.0);
        let s = e.cam_step_pack(0.016, 1020.0, 980.0);
        let a: Vec<&str> = s.split(',').collect();
        assert_eq!(a.len(), 8, "{}", s);
        for v in &a { assert!(v.parse::<f64>().is_ok(), "num {}", v); }
        assert_eq!(a[7], "1");
        e.input_stick(0.0, -1.0, 0.0, 0.0); // 直接校验底层
        let (sx, sy, sl) = e.input_stick(0.0, -1.0, 0.0, 0.0);
        assert!(sx.abs() < 1e-9 && (sy - 1.0).abs() < 1e-9 && (sl - 1.0).abs() < 1e-9);
    }

}