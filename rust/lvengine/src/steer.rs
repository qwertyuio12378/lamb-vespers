//! 转向与群集（v1.6.0）：引擎级智能体运动池。
//!
//! 每个智能体是一个圆形运动体（无碰撞），每帧按 `flags` 位掩码组合若干转向行为：
//!   · SEEK(1)        朝目标点最大速度加速
//!   · FLEE(2)        背离目标点逃离
//!   · ARRIVE(4)      接近目标时按 arrive_slow 半径线性减速（优先于 SEEK/FLEE）
//!   · WANDER(8)      用内核随机源扰动 wander_angle，产生自然游走
//!   · SEPARATION(16) 与同组邻居（neighbor_radius 内）分离
//!   · ALIGNMENT(32)  与同组邻居速度对齐
//!   · COHESION(64)   向同组邻居质心聚拢
//!   · AVOID(128)     沿速度方向对 QueryWorld 做射线探测（avoid_look 长），命中沿法线推开
//!
//! 每个转向力先按 max_force 限幅，再求和并再次限幅；积分后速度按 max_speed 限幅。
//! 邻居关系只看同 group（group < 0 表示不参与群集邻居匹配）。确定性：给定同样的调用
//! 序列与 seed，位置逐位可复现。

use crate::query::QueryWorld;
use crate::rng::Rng;

pub const MAX_STEER_AGENTS: usize = 512;

pub const ATT_SEEK: u32 = 1;
pub const ATT_FLEE: u32 = 2;
pub const ATT_ARRIVE: u32 = 4;
pub const ATT_WANDER: u32 = 8;
pub const ATT_SEPARATION: u32 = 16;
pub const ATT_ALIGNMENT: u32 = 32;
pub const ATT_COHESION: u32 = 64;
pub const ATT_AVOID: u32 = 128;

const DEFAULT_NEIGHBOR_RADIUS: f64 = 120.0;
const DEFAULT_ARRIVE_SLOW: f64 = 80.0;
const DEFAULT_AVOID_LOOK: f64 = 48.0;

#[derive(Clone, Copy, Debug)]
pub struct Agent {
    pub id: i32,
    pub group: i32,
    pub flags: u32,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub max_speed: f64,
    pub max_force: f64,
    pub tx: f64,
    pub ty: f64,
    pub has_target: bool,
    pub neighbor_radius: f64,
    pub arrive_slow: f64,
    pub avoid_look: f64,
    pub wander_angle: f64,
}

#[derive(Clone, Debug, Default)]
pub struct SteerStats {
    pub add: u64,
    pub removed: u64,
    pub steps: u64,
    pub moved_agents: u64,
    pub lookups: u64,
    pub avoid_hits: u64,
    pub wanders: u64,
    pub clears: u64,
}

#[derive(Clone, Debug)]
pub struct SteerSystem {
    pub agents: Vec<Agent>,
    next_id: i32,
    rng: Rng,
    pub stats: SteerStats,
}

#[inline]
fn clamp_len(x: f64, y: f64, max: f64) -> (f64, f64) {
    let l2 = x * x + y * y;
    if l2 > max * max && l2 > 1e-18 {
        let s = max / l2.sqrt();
        (x * s, y * s)
    } else {
        (x, y)
    }
}

/// 方向向量 * 最大速度（零向量返回 0）
#[inline]
fn desired_dir(dx: f64, dy: f64, max_speed: f64) -> (f64, f64) {
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-9 {
        (0.0, 0.0)
    } else {
        (dx / l * max_speed, dy / l * max_speed)
    }
}

/// 单个转向力：限幅 max_force
#[inline]
fn steer_of(des_x: f64, des_y: f64, vx: f64, vy: f64, max_force: f64) -> (f64, f64) {
    clamp_len(des_x - vx, des_y - vy, max_force)
}

impl Default for SteerSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SteerSystem {
    pub fn new() -> Self {
        SteerSystem {
            agents: Vec::new(),
            next_id: 1,
            rng: Rng::new(),
            stats: SteerStats::default(),
        }
    }

    pub fn seed(&mut self, s: f64) {
        self.rng.seed_with(s);
    }

    pub fn count(&self) -> i32 {
        self.agents.len() as i32
    }

    fn idx_of(&self, id: i32) -> Option<usize> {
        self.agents.binary_search_by_key(&id, |a| a.id).ok()
    }

    /// 加入智能体；id ≥ 1 成功，-1 = 池满或参数非法
    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, x: f64, y: f64, vx: f64, vy: f64, max_speed: f64, max_force: f64, group: i32) -> i32 {
        if self.agents.len() >= MAX_STEER_AGENTS {
            return -1;
        }
        if !(x.is_finite() && y.is_finite() && max_speed.is_finite() && max_force.is_finite()) {
            return -1;
        }
        if max_speed <= 0.0 || max_force <= 0.0 {
            return -1;
        }
        let vx = if vx.is_finite() { vx } else { 0.0 };
        let vy = if vy.is_finite() { vy } else { 0.0 };
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if self.next_id <= 0 {
            self.next_id = 1;
        }
        let angle = (self.rng.next_f64() * 2.0 - 1.0) * std::f64::consts::PI;
        self.agents.push(Agent {
            id,
            group,
            flags: 0,
            x,
            y,
            vx,
            vy,
            max_speed,
            max_force,
            tx: x,
            ty: y,
            has_target: false,
            neighbor_radius: DEFAULT_NEIGHBOR_RADIUS,
            arrive_slow: DEFAULT_ARRIVE_SLOW,
            avoid_look: DEFAULT_AVOID_LOOK,
            wander_angle: angle,
        });
        self.stats.add += 1;
        id
    }

    pub fn remove(&mut self, id: i32) -> i32 {
        if let Some(i) = self.idx_of(id) {
            self.agents.remove(i);
            self.stats.removed += 1;
            1
        } else {
            0
        }
    }

    pub fn clear(&mut self) -> i32 {
        let n = self.agents.len() as i32;
        self.agents.clear();
        self.stats.removed += n as u64;
        self.stats.clears += 1;
        n
    }

    pub fn set_target(&mut self, id: i32, tx: f64, ty: f64) -> i32 {
        if !(tx.is_finite() && ty.is_finite()) {
            return 0;
        }
        if let Some(i) = self.idx_of(id) {
            self.agents[i].tx = tx;
            self.agents[i].ty = ty;
            self.agents[i].has_target = true;
            1
        } else {
            0
        }
    }

    pub fn set_flags(&mut self, id: i32, flags: u32) -> i32 {
        if let Some(i) = self.idx_of(id) {
            self.agents[i].flags = flags;
            1
        } else {
            0
        }
    }

    pub fn set_params(&mut self, id: i32, radius: f64, arrive_slow: f64, avoid_look: f64) -> i32 {
        if let Some(i) = self.idx_of(id) {
            let a = &mut self.agents[i];
            if radius.is_finite() && radius > 0.0 {
                a.neighbor_radius = radius;
            }
            if arrive_slow.is_finite() && arrive_slow > 0.0 {
                a.arrive_slow = arrive_slow;
            }
            if avoid_look.is_finite() && avoid_look > 0.0 {
                a.avoid_look = avoid_look;
            }
            1
        } else {
            0
        }
    }

    fn x_of(&self, id: i32) -> f64 {
        self.idx_of(id).map(|i| self.agents[i].x).unwrap_or(f64::NAN)
    }
    fn y_of(&self, id: i32) -> f64 {
        self.idx_of(id).map(|i| self.agents[i].y).unwrap_or(f64::NAN)
    }
    fn vx_of(&self, id: i32) -> f64 {
        self.idx_of(id).map(|i| self.agents[i].vx).unwrap_or(f64::NAN)
    }
    fn vy_of(&self, id: i32) -> f64 {
        self.idx_of(id).map(|i| self.agents[i].vy).unwrap_or(f64::NAN)
    }
    pub fn pos(&self, id: i32) -> (f64, f64) {
        (self.x_of(id), self.y_of(id))
    }
    pub fn vel(&self, id: i32) -> (f64, f64) {
        (self.vx_of(id), self.vy_of(id))
    }
    pub fn get_agent(&self, id: i32) -> Option<Agent> {
        self.idx_of(id).map(|i| self.agents[i])
    }

    /// 推进一步：所有智能体同时计算转向力（用步前快照做邻居查询），再积分。
    /// 返回本次推进的智能体数量（池空返回 0）；dt 非法/非正 → -1（不计步）。
    pub fn step(&mut self, q: &mut QueryWorld, dt: f64) -> i32 {
        if !(dt.is_finite() && dt > 0.0) {
            return -1;
        }
        let n = self.agents.len();
        if n == 0 {
            self.stats.steps += 1;
            return 0;
        }
        let snap: Vec<Agent> = self.agents.clone();
        let mut acc: Vec<(f64, f64)> = Vec::with_capacity(n);
        let mut new_angles: Vec<f64> = Vec::with_capacity(n);
        for a in snap.iter() {
            let (mut ax, mut ay) = (0.0, 0.0);

            // —— 目标行为（ARRIVE 优先于 SEEK，再 FLEE）——
            if a.has_target {
                let dx = a.tx - a.x;
                let dy = a.ty - a.y;
                if (a.flags & ATT_ARRIVE) != 0 {
                    let d = (dx * dx + dy * dy).sqrt();
                    let (des_x, des_y) = if d < 1e-9 {
                        (0.0, 0.0)
                    } else {
                        let sp = if a.arrive_slow > 0.0 && d < a.arrive_slow { a.max_speed * (d / a.arrive_slow) } else { a.max_speed };
                        (dx / d * sp, dy / d * sp)
                    };
                    let (sx, sy) = steer_of(des_x, des_y, a.vx, a.vy, a.max_force);
                    ax += sx;
                    ay += sy;
                } else if (a.flags & ATT_SEEK) != 0 {
                    let (dx_, dy_) = desired_dir(dx, dy, a.max_speed);
                    let (sx, sy) = steer_of(dx_, dy_, a.vx, a.vy, a.max_force);
                    ax += sx;
                    ay += sy;
                } else if (a.flags & ATT_FLEE) != 0 {
                    let (dx_, dy_) = desired_dir(-dx, -dy, a.max_speed);
                    let (sx, sy) = steer_of(dx_, dy_, a.vx, a.vy, a.max_force);
                    ax += sx;
                    ay += sy;
                }
            }

            // —— 游走：角度由内核随机源扰动 ——
            let mut angle = a.wander_angle;
            if (a.flags & ATT_WANDER) != 0 {
                let jitter = (self.rng.next_f64() * 2.0 - 1.0) * 2.4 * dt;
                angle += jitter;
                let (wx, wy) = (angle.cos() * a.max_speed * 0.5, angle.sin() * a.max_speed * 0.5);
                // 期望 = 当前朝向(归一化) * max_speed + 圆周偏移
                let sp = (a.vx * a.vx + a.vy * a.vy).sqrt();
                let (hx, hy) = if sp > 1e-9 { (a.vx / sp * a.max_speed, a.vy / sp * a.max_speed) } else { (0.0, 0.0) };
                let (sx, sy) = steer_of(hx + wx, hy + wy, a.vx, a.vy, a.max_force);
                ax += sx;
                ay += sy;
                self.stats.wanders += 1;
            }
            new_angles.push(angle);

            // —— 群集邻居（同组、neighbor_radius 内）——
            let flock = a.flags & (ATT_SEPARATION | ATT_ALIGNMENT | ATT_COHESION);
            if flock != 0 && a.group >= 0 {
                let (mut sep_x, mut sep_y) = (0.0, 0.0);
                let (mut al_x, mut al_y) = (0.0, 0.0);
                let (mut co_x, mut co_y) = (0.0, 0.0);
                let mut cnt = 0i32;
                for b in snap.iter() {
                    if b.id == a.id || b.group != a.group {
                        continue;
                    }
                    let dx = a.x - b.x;
                    let dy = a.y - b.y;
                    let d2 = dx * dx + dy * dy;
                    if d2 > a.neighbor_radius * a.neighbor_radius {
                        continue;
                    }
                    self.stats.lookups += 1;
                    cnt += 1;
                    if d2 > 1e-12 {
                        let d = d2.sqrt();
                        sep_x += dx / d;
                        sep_y += dy / d;
                    }
                    al_x += b.vx;
                    al_y += b.vy;
                    co_x += b.x;
                    co_y += b.y;
                }
                if cnt > 0 {
                    let cf = cnt as f64;
                    if (flock & ATT_SEPARATION) != 0 {
                        let (dx_, dy_) = desired_dir(sep_x, sep_y, a.max_speed);
                        let (sx, sy) = steer_of(dx_, dy_, a.vx, a.vy, a.max_force);
                        ax += sx;
                        ay += sy;
                    }
                    if (flock & ATT_ALIGNMENT) != 0 {
                        let (dx_, dy_) = desired_dir(al_x / cf, al_y / cf, a.max_speed);
                        let (sx, sy) = steer_of(dx_, dy_, a.vx, a.vy, a.max_force);
                        ax += sx;
                        ay += sy;
                    }
                    if (flock & ATT_COHESION) != 0 {
                        let (dx_, dy_) = desired_dir(co_x / cf - a.x, co_y / cf - a.y, a.max_speed);
                        let (sx, sy) = steer_of(dx_, dy_, a.vx, a.vy, a.max_force);
                        ax += sx;
                        ay += sy;
                    }
                }
            }

            // —— 障碍规避：沿速度方向射线探测，命中沿法线推开 ——
            if (a.flags & ATT_AVOID) != 0 {
                let sp = (a.vx * a.vx + a.vy * a.vy).sqrt();
                if sp > 1e-6 && a.avoid_look > 0.0 {
                    if q.raycast(a.x, a.y, a.vx, a.vy, a.avoid_look, 0) {
                        let h = q.last_hit();
                        let (dx_, dy_) = desired_dir(h.nx, h.ny, a.max_speed);
                        let (sx, sy) = steer_of(dx_, dy_, a.vx, a.vy, a.max_force);
                        ax += sx;
                        ay += sy;
                        self.stats.avoid_hits += 1;
                    }
                }
            }

            let (fx, fy) = clamp_len(ax, ay, a.max_force);
            acc.push((fx, fy));
        }

        // —— 积分 ——
        for (i, a) in self.agents.iter_mut().enumerate() {
            let (ax, ay) = acc[i];
            let mut vx = a.vx + ax * dt;
            let mut vy = a.vy + ay * dt;
            let (cx, cy) = clamp_len(vx, vy, a.max_speed);
            vx = cx;
            vy = cy;
            if vx.is_finite() && vy.is_finite() {
                a.vx = vx;
                a.vy = vy;
                let nx = a.x + vx * dt;
                let ny = a.y + vy * dt;
                if nx.is_finite() && ny.is_finite() {
                    a.x = nx;
                    a.y = ny;
                }
            }
            a.wander_angle = new_angles[i];
            self.stats.moved_agents += 1;
        }
        self.stats.steps += 1;
        n as i32
    }

    fn agent_json(a: &Agent) -> String {
        format!(
            "{{\"id\":{},\"group\":{},\"flags\":{},\"x\":{},\"y\":{},\"vx\":{},\"vy\":{},\"speed\":{},\"maxSpeed\":{},\"maxForce\":{},\"neighborRadius\":{},\"arriveSlow\":{},\"avoidLook\":{},\"wanderAngle\":{},\"tx\":{},\"ty\":{},\"hasTarget\":{}}}",
            a.id,
            a.group,
            a.flags,
            fnum(a.x),
            fnum(a.y),
            fnum(a.vx),
            fnum(a.vy),
            fnum((a.vx * a.vx + a.vy * a.vy).sqrt()),
            fnum(a.max_speed),
            fnum(a.max_force),
            fnum(a.neighbor_radius),
            fnum(a.arrive_slow),
            fnum(a.avoid_look),
            fnum(a.wander_angle),
            fnum(a.tx),
            fnum(a.ty),
            if a.has_target { "true" } else { "false" }
        )
    }

    pub fn agent_json_of(&self, id: i32) -> String {
        match self.get_agent(id) {
            Some(a) => Self::agent_json(&a),
            None => String::from("{}"),
        }
    }

    pub fn dump_json(&self) -> String {
        let mut out = String::from("{\"agents\":[");
        for (i, a) in self.agents.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&Self::agent_json(a));
        }
        out.push_str("]}");
        out
    }

    pub fn stats_json(&self) -> String {
        let s = &self.stats;
        format!(
            "{{\"agents\":{},\"capacity\":{},\"add\":{},\"removed\":{},\"steps\":{},\"movedAgents\":{},\"lookups\":{},\"avoidHits\":{},\"wanders\":{},\"clears\":{},\"att\":{{\"seek\":1,\"flee\":2,\"arrive\":4,\"wander\":8,\"separation\":16,\"alignment\":32,\"cohesion\":64,\"avoid\":128}},\"js\":{{\"steps\":{}}}}}",
            self.agents.len(),
            MAX_STEER_AGENTS,
            s.add,
            s.removed,
            s.steps,
            s.moved_agents,
            s.lookups,
            s.avoid_hits,
            s.wanders,
            s.clears,
            s.steps
        )
    }
}

fn fnum(v: f64) -> String {
    if !v.is_finite() {
        return String::from("0");
    }
    let r = (v * 10000.0).round() / 10000.0;
    if r == 0.0 {
        String::from("0")
    } else {
        format!("{}", r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_world;

    fn approx(a: f64, b: f64, eps: f64) {
        assert!((a - b).abs() <= eps, "{} vs {} (eps {})", a, b, eps);
    }

    fn free_world() -> QueryWorld {
        test_world(&[], &[], 2000.0, 2000.0)
    }

    #[test]
    fn add_remove_clear_capacity() {
        let mut s = SteerSystem::new();
        assert_eq!(s.count(), 0);
        let mut ids = Vec::new();
        for i in 0..MAX_STEER_AGENTS {
            let id = s.add(i as f64 * 3.0, 5.0, 0.0, 0.0, 100.0, 200.0, 0);
            assert!(id >= 1);
            ids.push(id);
        }
        assert_eq!(s.count(), MAX_STEER_AGENTS as i32);
        assert_eq!(s.add(0.0, 0.0, 0.0, 0.0, 100.0, 200.0, 0), -1); // 池满
        assert_eq!(s.add(f64::NAN, 0.0, 0.0, 0.0, 100.0, 200.0, 0), -1);
        assert_eq!(s.add(0.0, 0.0, 0.0, 0.0, 0.0, 200.0, 0), -1);
        assert_eq!(s.add(0.0, 0.0, 0.0, 0.0, 100.0, -1.0, 0), -1);
        assert_eq!(s.remove(ids[10]), 1);
        assert_eq!(s.remove(ids[10]), 0);
        assert_eq!(s.count(), MAX_STEER_AGENTS as i32 - 1);
        assert!(s.get_agent(ids[10]).is_none());
        assert!(s.x_of(ids[10]).is_nan());
        // 删除后可再加，id 继续递增
        let nid = s.add(1.0, 2.0, 0.0, 0.0, 50.0, 60.0, 1);
        assert!(nid > *ids.last().unwrap());
        assert_eq!(s.count(), MAX_STEER_AGENTS as i32);
        assert_eq!(s.clear(), MAX_STEER_AGENTS as i32);
        assert_eq!(s.count(), 0);
        assert_eq!(s.stats.add, MAX_STEER_AGENTS as u64 + 1);
        assert_eq!(s.stats.removed, MAX_STEER_AGENTS as u64 + 1);
        assert_eq!(s.stats.clears, 1);
    }

    #[test]
    fn seek_accelerates_and_clamps_speed() {
        let mut s = SteerSystem::new();
        let mut q = free_world();
        let id = s.add(0.0, 0.0, 0.0, 0.0, 100.0, 1000.0, 0);
        assert_eq!(s.set_target(id, 500.0, 0.0), 1);
        assert_eq!(s.set_flags(id, ATT_SEEK), 1);
        let dt = 1.0 / 60.0;
        assert_eq!(s.step(&mut q, dt), 1);
        // desired = (100,0)，steer = (100,0)（< max_force）→ vx = 100/60
        approx(s.vx_of(id), 100.0 / 60.0, 1e-9);
        approx(s.vy_of(id), 0.0, 1e-12);
        let a = s.get_agent(id).unwrap();
        approx(a.x, 100.0 / 3600.0, 1e-12);
        // 跑 10 秒后停在目标附近（无阻尼 seek 会以 ≤ v²/2a = 5px 的幅度过冲/折返）且速度不超过上限
        for _ in 0..600 {
            s.step(&mut q, dt);
            let aa = s.get_agent(id).unwrap();
            assert!((aa.vx * aa.vx + aa.vy * aa.vy).sqrt() <= 100.0 + 1e-9);
        }
        let a = s.get_agent(id).unwrap();
        assert!((a.x - 500.0).abs() <= 6.0, "x={}", a.x);
    }

    #[test]
    fn speed_clamped_at_max_speed() {
        let mut s = SteerSystem::new();
        let mut q = free_world();
        // 初速超过上限：一帧积分后速度被钳回 30
        let id = s.add(0.0, 0.0, 500.0, 0.0, 30.0, 100000.0, 0);
        s.set_flags(id, 0);
        s.step(&mut q, 1.0 / 30.0);
        let a = s.get_agent(id).unwrap();
        approx((a.vx * a.vx + a.vy * a.vy).sqrt(), 30.0, 1e-9);
        approx(a.vx, 30.0, 1e-9);
        // 斜向超速同样按模长钳制
        let id2 = s.add(0.0, 0.0, 30.0, 40.0, 25.0, 1000.0, 0);
        s.set_flags(id2, 0);
        s.step(&mut q, 1.0 / 60.0);
        let b = s.get_agent(id2).unwrap();
        approx((b.vx * b.vx + b.vy * b.vy).sqrt(), 25.0, 1e-9);
        approx(b.vx, 15.0, 1e-9);
        approx(b.vy, 20.0, 1e-9);
    }

    #[test]
    fn arrive_slows_down() {
        let mut s = SteerSystem::new();
        let mut q = free_world();
        let id = s.add(0.0, 0.0, 0.0, 0.0, 100.0, 1000.0, 0);
        s.set_params(id, 120.0, 50.0, 48.0);
        s.set_target(id, 25.0, 0.0);
        s.set_flags(id, ATT_ARRIVE); // 即便 SEEK 同时点亮，也由 ARRIVE 接管
        s.set_flags(id, ATT_ARRIVE | ATT_SEEK);
        s.step(&mut q, 1.0 / 60.0);
        // dist = 25 < slow 50 → 期望速度 = 100 * 25/50 = 50 → vx = 50/60
        approx(s.vx_of(id), 50.0 / 60.0, 1e-9);
        // 远离减速半径时全速
        let id2 = s.add(0.0, 0.0, 0.0, 0.0, 100.0, 1000.0, 0);
        s.set_params(id2, 120.0, 50.0, 48.0);
        s.set_target(id2, 500.0, 0.0);
        s.set_flags(id2, ATT_ARRIVE);
        s.step(&mut q, 1.0 / 60.0);
        approx(s.vx_of(id2), 100.0 / 60.0, 1e-9);
    }

    #[test]
    fn flee_moves_away_and_force_clamped() {
        let mut s = SteerSystem::new();
        let mut q = free_world();
        let id = s.add(10.0, 0.0, 0.0, 0.0, 100.0, 10.0, 0);
        s.set_target(id, 0.0, 0.0);
        s.set_flags(id, ATT_FLEE);
        s.step(&mut q, 1.0 / 60.0);
        // desired = (+100,0)（背离目标在左的目标点）→ steer=(100,0) 被 max_force=10 限幅
        approx(s.vx_of(id), 10.0 / 60.0, 1e-9);
        assert!(s.vx_of(id) > 0.0);
    }

    #[test]
    fn separation_pushes_neighbors_apart() {
        let mut s = SteerSystem::new();
        let mut q = free_world();
        let a = s.add(0.0, 0.0, 0.0, 0.0, 100.0, 200.0, 0);
        let b = s.add(10.0, 0.0, 0.0, 0.0, 100.0, 200.0, 0);
        s.set_flags(a, ATT_SEPARATION);
        s.set_flags(b, ATT_SEPARATION);
        s.step(&mut q, 1.0 / 60.0);
        approx(s.vx_of(a), -100.0 / 60.0, 1e-9);
        approx(s.vx_of(b), 100.0 / 60.0, 1e-9);
        assert!(s.stats.lookups >= 2);
    }

    #[test]
    fn alignment_and_cohesion() {
        let mut s = SteerSystem::new();
        let mut q = free_world();
        // 对齐：静止者向邻居速度方向加速
        let a = s.add(0.0, 0.0, 100.0, 0.0, 100.0, 500.0, 3);
        let b = s.add(40.0, 0.0, 0.0, 0.0, 100.0, 500.0, 3);
        s.set_flags(a, ATT_ALIGNMENT);
        s.set_flags(b, ATT_ALIGNMENT);
        s.step(&mut q, 1.0 / 60.0);
        approx(s.vx_of(b), 100.0 / 60.0, 1e-9);
        approx(s.vy_of(b), 0.0, 1e-12);
        // 聚拢：两者相向加速，质心不变（等大反向）
        let mut s2 = SteerSystem::new();
        let a2 = s2.add(0.0, 0.0, 0.0, 0.0, 100.0, 500.0, 5);
        let b2 = s2.add(60.0, 0.0, 0.0, 0.0, 100.0, 500.0, 5);
        s2.set_flags(a2, ATT_COHESION);
        s2.set_flags(b2, ATT_COHESION);
        s2.step(&mut q, 1.0 / 60.0);
        approx(s2.vx_of(a2), 100.0 / 60.0, 1e-9);
        approx(s2.vx_of(b2), -100.0 / 60.0, 1e-9);
        // 不同组互不影响
        let mut s3 = SteerSystem::new();
        let a3 = s3.add(0.0, 0.0, 0.0, 0.0, 100.0, 500.0, 1);
        let _b3 = s3.add(20.0, 0.0, 0.0, 0.0, 100.0, 500.0, 2);
        s3.set_flags(a3, ATT_SEPARATION | ATT_ALIGNMENT | ATT_COHESION);
        s3.step(&mut q, 1.0 / 60.0);
        approx(s3.vx_of(a3), 0.0, 1e-12);
        assert_eq!(s3.stats.lookups, 0);
        // group < 0 不参与群集
        let mut s4 = SteerSystem::new();
        let a4 = s4.add(0.0, 0.0, 0.0, 0.0, 100.0, 500.0, -1);
        let _b4 = s4.add(20.0, 0.0, 0.0, 0.0, 100.0, 500.0, -1);
        s4.set_flags(a4, ATT_SEPARATION);
        s4.step(&mut q, 1.0 / 60.0);
        approx(s4.vx_of(a4), 0.0, 1e-12);
        assert_eq!(s4.stats.lookups, 0);
    }

    #[test]
    fn avoid_steers_along_hit_normal() {
        // 墙 x∈[300,340]；智能体在 (250,300) 向右移动 100px/s，探测 60 → 命中，法线 (-1,0)
        let mut q = test_world(&[(300.0, 200.0, 340.0, 420.0)], &[], 1000.0, 600.0);
        let mut s = SteerSystem::new();
        let id = s.add(250.0, 300.0, 100.0, 0.0, 100.0, 1000.0, 0);
        s.set_params(id, 120.0, 80.0, 60.0);
        s.set_flags(id, ATT_AVOID);
        s.step(&mut q, 1.0 / 60.0);
        // desired=(-100,0)，v=(100,0) → steer=(-200,0) → vx = 100 - 200/60
        approx(s.vx_of(id), 100.0 - 200.0 / 60.0, 1e-9);
        assert_eq!(s.stats.avoid_hits, 1);
        // 不点亮 AVOID 时不探测
        let mut s2 = SteerSystem::new();
        let id2 = s2.add(250.0, 300.0, 100.0, 0.0, 100.0, 1000.0, 0);
        s2.set_flags(id2, 0);
        s2.step(&mut q, 1.0 / 60.0);
        approx(s2.vx_of(id2), 100.0, 1e-12);
        assert_eq!(s2.stats.avoid_hits, 0);
        // 反向离开时射线打不到墙
        let mut s3 = SteerSystem::new();
        let id3 = s3.add(250.0, 300.0, -100.0, 0.0, 100.0, 1000.0, 0);
        s3.set_flags(id3, ATT_AVOID);
        s3.step(&mut q, 1.0 / 60.0);
        assert_eq!(s3.stats.avoid_hits, 0);
        approx(s3.vx_of(id3), -100.0, 1e-12);
    }

    #[test]
    fn wander_is_deterministic_per_seed() {
        let mut q = free_world();
        let mut run = |seed: f64| -> (f64, f64, u64) {
            let mut s = SteerSystem::new();
            s.seed(seed);
            let id = s.add(500.0, 500.0, 40.0, 0.0, 60.0, 80.0, 0);
            s.set_flags(id, ATT_WANDER);
            for _ in 0..120 {
                s.step(&mut q, 1.0 / 60.0);
            }
            let a = s.get_agent(id).unwrap();
            (a.x, a.y, s.stats.wanders)
        };
        let r1 = run(42.0);
        let r2 = run(42.0);
        let r3 = run(7.0);
        assert_eq!(r1, r2);
        assert_ne!(r1, r3);
        assert_eq!(r1.2, 120);
        // 速度始终不超过上限
        let mut s = SteerSystem::new();
        s.seed(3.0);
        let id = s.add(0.0, 0.0, 0.0, 0.0, 50.0, 500.0, 0);
        s.set_flags(id, ATT_WANDER);
        for _ in 0..300 {
            s.step(&mut q, 1.0 / 60.0);
            let a = s.get_agent(id).unwrap();
            assert!((a.vx * a.vx + a.vy * a.vy).sqrt() <= 50.0 + 1e-9);
            assert!(a.x.is_finite() && a.y.is_finite());
        }
        // dt 非法 → 不推进并返回 -1（不计步）
        let steps0 = s.stats.steps;
        assert_eq!(s.step(&mut q, 0.0), -1);
        assert_eq!(s.step(&mut q, f64::NAN), -1);
        assert_eq!(s.step(&mut q, -0.1), -1);
        assert_eq!(s.stats.steps, steps0);
    }

    #[test]
    fn setters_validation_and_json() {
        let mut s = SteerSystem::new();
        let id = s.add(1.0, 2.0, 3.0, 4.0, 50.0, 60.0, 2);
        assert_eq!(s.set_target(id, f64::NAN, 1.0), 0);
        assert_eq!(s.set_target(id, 7.0, 8.0), 1);
        assert_eq!(s.set_target(999, 1.0, 1.0), 0);
        assert_eq!(s.set_flags(999, 1), 0);
        assert_eq!(s.set_params(id, -5.0, f64::NAN, 100.0), 1);
        let a = s.get_agent(id).unwrap();
        assert_eq!(a.neighbor_radius, DEFAULT_NEIGHBOR_RADIUS);
        assert_eq!(a.arrive_slow, DEFAULT_ARRIVE_SLOW);
        assert_eq!(a.avoid_look, 100.0);
        let js = s.agent_json_of(id);
        for key in ["\"id\":", "\"x\":1", "\"y\":2", "\"vx\":3", "\"vy\":4", "\"hasTarget\":true", "\"group\":2"] {
            assert!(js.contains(key), "缺少 {} in {}", key, js);
        }
        assert_eq!(s.agent_json_of(999), "{}");
        let dump = s.dump_json();
        assert!(dump.starts_with("{\"agents\":[{") && dump.ends_with("}]}"));
        let st = s.stats_json();
        assert!(st.contains("\"capacity\":512") && st.contains("\"agents\":1") && st.contains("\"seek\":1") && st.contains("\"avoid\":128"));
    }
}