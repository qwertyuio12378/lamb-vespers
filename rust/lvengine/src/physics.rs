//! 运动学圆形碰撞求解（v1.5.0）
//!
//! 角色 / 子弹 / 载具等「圆体 + 静态矩形/圆形碰撞体」的移动求解，全在 Rust：
//!   · overlap_deepest：当前位置的最深穿透（法线 + 深度 + 碰撞体 id/kind）
//!   · move_circle：直线位移分步推进（默认每子步 ≤ 7px，防薄墙隧穿），每子步做 2 遍顺序推出
//!     （与 JS resolveEntity 的 WALLS → RECT_PROPS → CIRCLE_PROPS 两遍推出语义逐位对齐：
//!      pushOutRect 的「圆角向外推 / 圆心在内按最近面推出（左→右→上→下）」规则镜像实现）
//!   · 世界边界钳制（可选 w/h + margin，等价 JS wr = r + 2）
//! 动态规则（闸门开合 / 海岸 / 水域等）不在静态碰撞世界里，由调用方在引擎解算后再叠加。

use super::query::{Collider, QueryWorld, KIND_CIRCLE};

/// 默认最大子步长（px）；超过则拆分子步
pub const MAX_SUBSTEP_PX: f64 = 7.0;
/// 单次移动最大子步数
pub const MAX_SUBSTEPS: i32 = 4096;
/// 每子步顺序推出遍数（与 JS resolveEntity 一致）
pub const RESOLVE_PASSES: i32 = 2;

#[derive(Clone, Copy, Debug, Default)]
pub struct Overlap {
    pub hit: bool,
    pub nx: f64,
    pub ny: f64,
    pub depth: f64,
    pub id: i32,
    pub kind: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MoveResult {
    pub ok: bool,
    pub x: f64,
    pub y: f64,
    pub hit: bool,
    pub pushes: i32,
    pub steps: i32,
    pub dist: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PhysStats {
    pub calls: u64,
    pub steps: u64,
    pub pushes: u64,
    pub clamps: u64,
    pub overlaps: u64,
    pub hit_moves: u64,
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

fn finite(v: f64) -> bool {
    v.is_finite()
}

/// 圆 vs 矩形：穿透则返回 (nx, ny, depth)（法线指向应推出方向；depth 为沿法线推出距离）。
/// 完全镜像 JS pushOutRect：
///   · 最近点距离 d ≥ r → 无穿透
///   · 0.0001 < d² < r² → 沿 (dx/d, dy/d) 推出 (r - d)
///   · d² ≤ 0.0001（圆心在矩形内 / 贴角 0.01px 内）→ 按最近面推出，相等时顺序 dl → dr → dt → db
pub fn rect_overlap(x: f64, y: f64, r: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> Option<(f64, f64, f64)> {
    let (ax, bx) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (ay, by) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    let qx = x.max(ax).min(bx);
    let qy = y.max(ay).min(by);
    let dx = x - qx;
    let dy = y - qy;
    let d2 = dx * dx + dy * dy;
    if d2 >= r * r {
        return None;
    }
    if d2 > 1e-4 {
        let d = d2.sqrt();
        let push = r - d;
        if d > 0.0 {
            return Some((dx / d, dy / d, push));
        }
        return None;
    }
    let dl = x - ax;
    let dr = bx - x;
    let dt = y - ay;
    let db = by - y;
    let m = dl.min(dr).min(dt).min(db);
    if m == dl {
        Some((-1.0, 0.0, dl + r))
    } else if m == dr {
        Some((1.0, 0.0, dr + r))
    } else if m == dt {
        Some((0.0, -1.0, dt + r))
    } else {
        Some((0.0, 1.0, db + r))
    }
}

/// 圆 vs 圆：镜像 JS 圆碰撞体推出（rr = r + c.r；d² < rr² 时推出 rr - d；d² ≤ 1e-4 强制沿 +x）
pub fn circle_overlap(x: f64, y: f64, r: f64, cx: f64, cy: f64, cr: f64) -> Option<(f64, f64, f64)> {
    let rr = r + cr;
    if rr <= 0.0 {
        return None;
    }
    let dx = x - cx;
    if dx >= rr || dx <= -rr {
        return None;
    }
    let dy = y - cy;
    if dy >= rr || dy <= -rr {
        return None;
    }
    let d2 = dx * dx + dy * dy;
    if d2 >= rr * rr {
        return None;
    }
    let d = if d2 > 0.0 { d2.sqrt() } else { 0.001 };
    let (nx, ny) = if d2 > 1e-4 { (dx / d, dy / d) } else { (1.0, 0.0) };
    Some((nx, ny, rr - d))
}

fn collider_overlap(c: &Collider, x: f64, y: f64, r: f64) -> Option<(f64, f64, f64)> {
    if c.kind == KIND_CIRCLE {
        circle_overlap(x, y, r, c.x0, c.y0, c.r)
    } else {
        rect_overlap(x, y, r, c.x0, c.y0, c.x1, c.y1)
    }
}

/// 收集圆体附近候选（按碰撞体索引升序返回，顺序 = 注册序 = JS WALLS → RECT_PROPS → CIRCLE_PROPS）
fn gather(q: &mut QueryWorld, x: f64, y: f64, r: f64, out: &mut Vec<u32>) -> bool {
    q.candidates(x - r, y - r, x + r, y + r, 0.0, out);
    out.sort_unstable();
    true
}

/// 最深穿透：返回穿透最深的碰撞体（并列取索引最小）；无穿透 hit=false
pub fn overlap_deepest(q: &mut QueryWorld, x: f64, y: f64, r: f64) -> Overlap {
    let mut res = Overlap::default();
    if !q.ready || !finite(x) || !finite(y) || !finite(r) || r <= 0.0 {
        return res;
    }
    let mut cand: Vec<u32> = Vec::with_capacity(32);
    gather(q, x, y, r, &mut cand);
    let n = q.colliders.len();
    for &ci in cand.iter() {
        let idx = ci as usize;
        if idx >= n {
            continue;
        }
        let c = q.colliders[idx];
        if let Some((nx, ny, depth)) = collider_overlap(&c, x, y, r) {
            if depth > res.depth + 1e-12 {
                res.hit = true;
                res.nx = nx;
                res.ny = ny;
                res.depth = depth;
                res.id = c.id;
                res.kind = c.kind;
            }
        }
    }
    res
}

/// 单遍顺序推出（与 JS resolveEntity 的一遍等价）：按索引升序遍历候选，随位置变化逐个推出。
/// 返回本遍发生推出的次数。
fn resolve_pass(q: &mut QueryWorld, x: &mut f64, y: &mut f64, r: f64, cand: &mut Vec<u32>) -> i32 {
    let mut hits = 0;
    if !gather(q, *x, *y, r, cand) {
        return 0;
    }
    let n = q.colliders.len();
    for i in 0..cand.len() {
        let idx = cand[i] as usize;
        if idx >= n {
            continue;
        }
        let c = q.colliders[idx];
        // 与 JS 一致：圆角区沿法线推出 (r-d)；圆心在内按最近面吸附到「面 ± r」（等价 x += nx·(dl+r) 等）
        if let Some((nx, ny, depth)) = collider_overlap(&c, *x, *y, r) {
            *x += nx * depth;
            *y += ny * depth;
            hits += 1;
        }
    }
    hits
}

/// 纯函数移动求解（不计数）：见 move_circle
pub fn resolve_move(q: &mut QueryWorld, x: f64, y: f64, r: f64, dx: f64, dy: f64, max_step: f64, w: f64, h: f64, margin: f64) -> MoveResult {
    let mut res = MoveResult { x, y, ..Default::default() };
    let step = if !finite(max_step) || max_step <= 0.0 { MAX_SUBSTEP_PX } else { max_step.min(1024.0) };
    let margin = if finite(margin) && margin > 0.0 { margin } else { 0.0 };
    if !q.ready || !finite(x) || !finite(y) || !finite(r) || r <= 0.0 || !finite(dx) || !finite(dy) {
        return res;
    }
    if !finite(w) || !finite(h) || !finite(margin) {
        return res;
    }
    res.ok = true;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-12 {
        res.dist = 0.0;
        return res;
    }
    let mut n = (len / step).ceil() as i32;
    if n < 1 {
        n = 1;
    }
    if n > MAX_SUBSTEPS {
        n = MAX_SUBSTEPS;
    }
    let sx = dx / n as f64;
    let sy = dy / n as f64;
    let mut cx = x;
    let mut cy = y;
    let mut cand: Vec<u32> = Vec::with_capacity(32);
    let (x0, y0) = (x, y);
    let mut hit = false;
    let mut pushes = 0;
    for _s in 0..n {
        cx += sx;
        cy += sy;
        for _p in 0..RESOLVE_PASSES {
            let k = resolve_pass(q, &mut cx, &mut cy, r, &mut cand);
            if k > 0 {
                hit = true;
                pushes += k;
            }
        }
        if w > 0.0 && h > 0.0 {
            let wr = r + margin;
            let lo = wr;
            let hi_x = w - wr;
            let hi_y = h - wr;
            if hi_x < lo {
                if (cx - w * 0.5).abs() > 1e-12 {
                    cx = w * 0.5;
                    hit = true;
                }
            } else if cx < lo {
                cx = lo;
                hit = true;
            } else if cx > hi_x {
                cx = hi_x;
                hit = true;
            }
            if hi_y < lo {
                if (cy - h * 0.5).abs() > 1e-12 {
                    cy = h * 0.5;
                    hit = true;
                }
            } else if cy < lo {
                cy = lo;
                hit = true;
            } else if cy > hi_y {
                cy = hi_y;
                hit = true;
            }
        }
        if !finite(cx) || !finite(cy) {
            // 数值异常：回退到起点，绝不把实体扔出世界
            res.ok = false;
            res.x = x0;
            res.y = y0;
            res.hit = true;
            res.pushes = pushes;
            res.steps = _s + 1;
            res.dist = 0.0;
            return res;
        }
    }
    res.x = cx;
    res.y = cy;
    res.hit = hit;
    res.pushes = pushes;
    res.steps = n;
    res.dist = ((cx - x0) * (cx - x0) + (cy - y0) * (cy - y0)).sqrt();
    res
}

#[derive(Clone, Debug, Default)]
pub struct Physics {
    pub stats: PhysStats,
}

impl Physics {
    pub fn new() -> Self {
        Physics { stats: PhysStats::default() }
    }

    /// 移动圆体：分步推进 + 每子步 2 遍顺序推出 + 边界钳制。非法参数原样返回且 ok=false
    #[allow(clippy::too_many_arguments)]
    pub fn move_circle(&mut self, q: &mut QueryWorld, x: f64, y: f64, r: f64, dx: f64, dy: f64, max_step: f64, w: f64, h: f64, margin: f64) -> MoveResult {
        let res = resolve_move(q, x, y, r, dx, dy, max_step, w, h, margin);
        if res.ok {
            self.stats.calls += 1;
            self.stats.steps += res.steps as u64;
            self.stats.pushes += res.pushes as u64;
            if res.hit {
                self.stats.hit_moves += 1;
            }
            // 钳制计数：位移终点与「无碰撞自由位移终点」比较不可靠，单独按是否贴边统计
            if w > 0.0 && h > 0.0 && r > 0.0 {
                let m = if finite(margin) && margin > 0.0 { margin } else { 0.0 };
                let wr = r + m;
                if res.x <= wr + 1e-9 || res.x >= w - wr - 1e-9 || res.y <= wr + 1e-9 || res.y >= h - wr - 1e-9 {
                    self.stats.clamps += 1;
                }
            }
        }
        res
    }

    /// 最深穿透查询
    pub fn overlap(&mut self, q: &mut QueryWorld, x: f64, y: f64, r: f64) -> Overlap {
        let o = overlap_deepest(q, x, y, r);
        self.stats.overlaps += 1;
        o
    }

    pub fn move_json(&self, res: &MoveResult) -> String {
        format!(
            "{{\"ok\":{},\"x\":{},\"y\":{},\"hit\":{},\"pushes\":{},\"steps\":{},\"dist\":{}}}",
            if res.ok { 1 } else { 0 },
            fmt_num(res.x),
            fmt_num(res.y),
            if res.hit { "true" } else { "false" },
            res.pushes,
            res.steps,
            fmt_num(res.dist)
        )
    }

    pub fn overlap_json(&self, o: &Overlap) -> String {
        format!(
            "{{\"hit\":{},\"nx\":{},\"ny\":{},\"depth\":{},\"id\":{},\"kind\":{}}}",
            if o.hit { "true" } else { "false" },
            fmt_num(o.nx),
            fmt_num(o.ny),
            fmt_num(o.depth),
            o.id,
            o.kind
        )
    }

    pub fn stats_json(&self) -> String {
        let s = &self.stats;
        format!(
            "{{\"calls\":{},\"steps\":{},\"pushes\":{},\"clamps\":{},\"overlaps\":{},\"hitMoves\":{},\"substep\":{},\"substepsMax\":{},\"passes\":{}}}",
            s.calls, s.steps, s.pushes, s.clamps, s.overlaps, s.hit_moves, MAX_SUBSTEP_PX, MAX_SUBSTEPS, RESOLVE_PASSES
        )
    }
}

/// 测试 / 自检用：构造一个小型静态世界（与 JS 上传顺序一致：矩形 → 圆）
pub fn test_world(rects: &[(f64, f64, f64, f64)], circles: &[(f64, f64, f64)], w: f64, h: f64) -> QueryWorld {
    let mut q = QueryWorld::new();
    q.begin(64.0, 48.0, w, h);
    for (i, r) in rects.iter().enumerate() {
        q.add_rect(crate::query::KIND_RECT, i as i32, r.0, r.1, r.2, r.3);
    }
    for (i, c) in circles.iter().enumerate() {
        q.add_circle(KIND_CIRCLE, 1000 + i as i32, c.0, c.1, c.2);
    }
    q.end();
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::KIND_WALL;

    fn approx(a: f64, b: f64, eps: f64) {
        assert!((a - b).abs() <= eps, "{} vs {} (eps {})", a, b, eps);
    }

    fn wall_world() -> QueryWorld {
        test_world(&[(300.0, 200.0, 340.0, 420.0)], &[], 1000.0, 600.0)
    }

    #[test]
    fn rect_overlap_shapes() {
        // 无接触 / 恰好相切
        assert!(rect_overlap(289.9, 300.0, 10.0, 300.0, 200.0, 340.0, 420.0).is_none());
        assert!(rect_overlap(290.0, 300.0, 10.0, 300.0, 200.0, 340.0, 420.0).is_none());
        // 侧面压入 3px → 法线向左，深度 3
        let (nx, ny, d) = rect_overlap(293.0, 300.0, 10.0, 300.0, 200.0, 340.0, 420.0).unwrap();
        approx(nx, -1.0, 1e-12);
        approx(ny, 0.0, 1e-12);
        approx(d, 3.0, 1e-12);
        // 圆角区：最近角 (300,200)，圆心 (294,194) → dx=-6,dy=-6,d=8.485 → 深度 10-8.485=1.515，法线 (-0.707,-0.707)
        let (nx, ny, d) = rect_overlap(294.0, 194.0, 10.0, 300.0, 200.0, 340.0, 420.0).unwrap();
        approx(nx, -0.70710678, 1e-6);
        approx(ny, -0.70710678, 1e-6);
        approx(d, 10.0 - 8.48528137, 1e-6);
        // 圆心在矩形内：按最近面推出（左面最近）
        let (nx, ny, d) = rect_overlap(304.0, 300.0, 10.0, 300.0, 200.0, 340.0, 420.0).unwrap();
        approx(nx, -1.0, 1e-12);
        approx(ny, 0.0, 1e-12);
        approx(d, 14.0, 1e-12); // dl=4 + r=10 → 推出到 x=290
        // 靠右面：x=336 → dr=4 → 法线 +x，深度 14
        let (nx, ny, d) = rect_overlap(336.0, 300.0, 10.0, 300.0, 200.0, 340.0, 420.0).unwrap();
        approx(nx, 1.0, 1e-12);
        approx(ny, 0.0, 1e-12);
        approx(d, 14.0, 1e-12);
        // 靠上面：y=204 → dt=4 → 法线 -y，深度 14
        let (nx, ny, d) = rect_overlap(320.0, 204.0, 10.0, 300.0, 200.0, 340.0, 420.0).unwrap();
        approx(nx, 0.0, 1e-12);
        approx(ny, -1.0, 1e-12);
        approx(d, 14.0, 1e-12);
        // 靠下面：y=416 → db=4 → 法线 +y，深度 14
        let (nx, ny, d) = rect_overlap(320.0, 416.0, 10.0, 300.0, 200.0, 340.0, 420.0).unwrap();
        approx(nx, 0.0, 1e-12);
        approx(ny, 1.0, 1e-12);
        approx(d, 14.0, 1e-12);
        // 相等时 dl 优先于 dt：x=310? dl=10; y=210? dt=10 → 恰好角平分线，但最近点是角 → d²>1e-4 走圆角分支；构造 x=310,y=220: dl=10,dt=20…用贴边点 x=300,y=210: dl=0 最近面=左
        let (nx, _, d) = rect_overlap(300.0, 250.0, 10.0, 300.0, 200.0, 340.0, 420.0).unwrap();
        approx(nx, -1.0, 1e-12);
        approx(d, 10.0, 1e-12);
    }

    #[test]
    fn circle_overlap_shapes() {
        // 分离 / 相切
        assert!(circle_overlap(0.0, 0.0, 5.0, 15.0, 0.0, 10.0).is_none());
        assert!(circle_overlap(0.0, 0.0, 5.0, 15.0, 0.0, 10.0).is_none());
        assert!(circle_overlap(0.0, 0.0, 5.0, 16.0, 0.0, 10.0).is_none());
        // 压入
        let (nx, ny, d) = circle_overlap(0.0, 0.0, 5.0, 13.0, 0.0, 10.0).unwrap();
        approx(nx, -1.0, 1e-12);
        approx(ny, 0.0, 1e-12);
        approx(d, 2.0, 1e-12);
        // 斜向：圆心距 10，半径和 15 → 深度 5，法线沿连线
        let (nx, ny, d) = circle_overlap(6.0, 8.0, 5.0, 0.0, 0.0, 10.0).unwrap();
        approx(nx, 0.6, 1e-9);
        approx(ny, 0.8, 1e-9);
        approx(d, 5.0, 1e-9);
        // 完全重合 → 强制 (1,0)，深度 rr - 0.001
        let (nx, ny, d) = circle_overlap(5.0, 5.0, 5.0, 5.0, 5.0, 10.0).unwrap();
        approx(nx, 1.0, 1e-12);
        approx(ny, 0.0, 1e-12);
        approx(d, 15.0 - 0.001, 1e-12);
    }

    #[test]
    fn overlap_deepest_picks_max() {
        let mut q = test_world(&[(300.0, 200.0, 340.0, 420.0), (330.0, 300.0, 380.0, 360.0)], &[(250.0, 300.0, 10.0)], 1000.0, 600.0);
        let mut ph = Physics::new();
        // 在 (320,260)：只压入第一面 300..340 → 圆心在矩形内，dl=20,dr=20,dt=60,db=160 → dl 优先，深度 30
        let o = ph.overlap(&mut q, 320.0, 260.0, 10.0);
        assert!(o.hit);
        approx(o.depth, 30.0, 1e-12);
        approx(o.nx, -1.0, 1e-12);
        assert_eq!(o.id, 0);
        // 在 (261,300)：压入圆 (250,300,r10) → rr=20, d=11 → 深度 9，同时在矩形外 → 最深是圆
        let o = ph.overlap(&mut q, 261.0, 300.0, 10.0);
        assert!(o.hit);
        approx(o.depth, 9.0, 1e-9);
        approx(o.nx, 1.0, 1e-9);
        assert_eq!(o.kind, KIND_CIRCLE);
        assert_eq!(o.id, 1000);
        // 远离一切：无穿透
        let o = ph.overlap(&mut q, 50.0, 50.0, 10.0);
        assert!(!o.hit);
        // 非法输入
        let o = ph.overlap(&mut q, f64::NAN, 50.0, 10.0);
        assert!(!o.hit);
        assert_eq!(ph.stats.overlaps, 4);
    }

    #[test]
    fn move_free_straight() {
        let mut q = wall_world();
        let mut ph = Physics::new();
        let r = ph.move_circle(&mut q, 100.0, 100.0, 10.0, 100.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(r.ok && !r.hit);
        approx(r.x, 200.0, 1e-9);
        approx(r.y, 100.0, 1e-9);
        assert_eq!(r.steps, 15); // ceil(100/7)
        approx(r.dist, 100.0, 1e-9);
        assert_eq!(ph.stats.calls, 1);
        assert_eq!(ph.stats.steps, 15);
        // 零位移
        let r0 = ph.move_circle(&mut q, 120.0, 120.0, 10.0, 0.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(r0.ok && r0.steps == 0);
        approx(r0.x, 120.0, 1e-12);
        // 自定义步长 5 → 100/5 = 20 步，结果一致
        let r5 = ph.move_circle(&mut q, 100.0, 100.0, 10.0, 100.0, 0.0, 5.0, 1000.0, 600.0, 2.0);
        assert_eq!(r5.steps, 20);
        approx(r5.x, 200.0, 1e-9);
    }

    #[test]
    fn move_stops_at_wall_and_no_tunnel() {
        let mut q = wall_world();
        let mut ph = Physics::new();
        // 从 (250,300) 向右冲 200px，墙在 x=300 → 停在 290
        let r = ph.move_circle(&mut q, 250.0, 300.0, 10.0, 200.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(r.ok && r.hit);
        assert!(r.x <= 290.0 + 1e-9 && r.x >= 290.0 - 0.05, "x={}", r.x);
        approx(r.y, 300.0, 1e-9);
        assert!(r.pushes > 0);
        // 巨幅位移也不会隧穿薄墙：高速 (dx=5000) 仍停在墙前
        let r2 = ph.move_circle(&mut q, 250.0, 300.0, 10.0, 5000.0, 0.0, 0.0, 100000.0, 600.0, 2.0);
        assert!(r2.hit);
        assert!(r2.x <= 290.0 + 1e-9, "x={}", r2.x);
        // 真实薄墙 6px（x 300..306）高速右冲
        let mut q2 = test_world(&[(300.0, 200.0, 306.0, 420.0)], &[], 1000.0, 600.0);
        let r3 = ph.move_circle(&mut q2, 250.0, 300.0, 10.0, 400.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(r3.x <= 290.0 + 1e-9, "x={}", r3.x);
        // 斜向撞墙：x 停在 290，y 继续滑动
        let r4 = ph.move_circle(&mut q, 250.0, 300.0, 10.0, 100.0, 100.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(r4.x <= 290.0 + 1e-9);
        assert!(r4.y > 395.0 && r4.y < 401.0, "y={}", r4.y);
    }

    #[test]
    fn move_bounds_clamp() {
        let mut q = wall_world();
        let mut ph = Physics::new();
        // 左下越界 → 钳到 (r+margin, r+margin) = (12,12)（注意墙在 300 起，不干扰）
        let r = ph.move_circle(&mut q, 100.0, 100.0, 10.0, -300.0, -300.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(r.ok && r.hit);
        approx(r.x, 12.0, 1e-9);
        approx(r.y, 12.0, 1e-9);
        // 右下越界 → (988, 588)
        let r2 = ph.move_circle(&mut q, 500.0, 500.0, 10.0, 900.0, 500.0, 0.0, 1000.0, 600.0, 2.0);
        approx(r2.x, 988.0, 1e-9);
        approx(r2.y, 588.0, 1e-9);
        // w<=0 不钳制
        let r3 = ph.move_circle(&mut q, 100.0, 100.0, 10.0, -500.0, 0.0, 0.0, 0.0, 0.0, 2.0);
        approx(r3.x, -400.0, 1e-9);
        assert!(!r3.hit);
        // 无 margin 时 wr = r
        let r4 = ph.move_circle(&mut q, 100.0, 100.0, 10.0, -500.0, 0.0, 0.0, 1000.0, 600.0, 0.0);
        approx(r4.x, 10.0, 1e-9);
        assert_eq!(ph.stats.clamps, 3);
    }

    #[test]
    fn move_invalid_args_unchanged() {
        let mut q = wall_world();
        let mut ph = Physics::new();
        let bad = [
            (f64::NAN, 100.0, 10.0, 50.0, 0.0),
            (100.0, f64::NAN, 10.0, 50.0, 0.0),
            (100.0, 100.0, 0.0, 50.0, 0.0),
            (100.0, 100.0, -5.0, 50.0, 0.0),
            (100.0, 100.0, 10.0, f64::NAN, 0.0),
            (100.0, 100.0, 10.0, 0.0, f64::INFINITY),
        ];
        for (x, y, r, dx, dy) in bad {
            let res = ph.move_circle(&mut q, x, y, r, dx, dy, 0.0, 1000.0, 600.0, 2.0);
            assert!(!res.ok);
            assert!(if x.is_nan() { res.x.is_nan() } else { res.x == x });
            assert!(if y.is_nan() { res.y.is_nan() } else { res.y == y });
        }
        // 查询世界未就绪
        let mut q0 = QueryWorld::new();
        let res = ph.move_circle(&mut q0, 100.0, 100.0, 10.0, 50.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(!res.ok);
        approx(res.x, 100.0, 0.0);
        assert_eq!(ph.stats.calls, 0);
        // NaN 边界参数
        let res = ph.move_circle(&mut q, 100.0, 100.0, 10.0, 50.0, 0.0, 0.0, f64::NAN, 600.0, 2.0);
        assert!(!res.ok);
        // 负 max_step → 默认 7
        let res = ph.move_circle(&mut q, 100.0, 100.0, 10.0, 70.0, 0.0, -3.0, 1000.0, 600.0, 2.0);
        assert!(res.ok);
        assert_eq!(res.steps, 10);
    }

    #[test]
    fn circle_collider_push_and_corner() {
        // 圆形道具：圆心 (300,300) r=20；玩家 r=10 从左侧 (260,300) 向右冲
        let mut q = test_world(&[], &[(300.0, 300.0, 20.0)], 1000.0, 600.0);
        let mut ph = Physics::new();
        let r = ph.move_circle(&mut q, 260.0, 300.0, 10.0, 100.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        // 会被沿圆心连线推出并滑走，最终不会停在圆内：距圆心 ≥ 30 - 0.05
        let dd = ((r.x - 300.0).powi(2) + (r.y - 300.0).powi(2)).sqrt();
        assert!(dd >= 30.0 - 0.05, "dist={} ({},{})", dd, r.x, r.y);
        assert!(r.hit);
        // 正面撞：从 240 冲 40 → 应停在 270（圆心 300 - 半径和 30）
        let r2 = ph.move_circle(&mut q, 240.0, 300.0, 10.0, 40.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        assert!((r2.x - 270.0).abs() < 0.05, "x={}", r2.x);
        assert!(r2.hit);
        // 两墙夹角：从 (290,300) 推入角落：左墙 x0=300 与 下墙 y0=420 → 进入角落 (300,420) 区域上方
        let mut qc = test_world(&[(300.0, 200.0, 340.0, 420.0), (340.0, 420.0, 500.0, 460.0)], &[], 1000.0, 600.0);
        let rc = ph.move_circle(&mut qc, 285.0, 400.0, 10.0, 30.0, 40.0, 0.0, 1000.0, 600.0, 2.0);
        // 不得嵌入任一碰撞体
        assert!(rect_overlap(rc.x, rc.y, 10.0, 300.0, 200.0, 340.0, 420.0).map(|(_, _, d)| d < 0.05).unwrap_or(true), "in wall: {},{}", rc.x, rc.y);
        assert!(rect_overlap(rc.x, rc.y, 10.0, 340.0, 420.0, 500.0, 460.0).map(|(_, _, d)| d < 0.05).unwrap_or(true), "in floor: {},{}", rc.x, rc.y);
    }

    #[test]
    fn wall_kind_registration_and_stats_json() {
        // 墙 kind=0 同样参与求解（与 RECT_PROPS 规则一致）
        let mut q = QueryWorld::new();
        q.begin(64.0, 48.0, 1000.0, 600.0);
        q.add_rect(KIND_WALL, 7, 300.0, 200.0, 340.0, 420.0);
        q.end();
        let mut ph = Physics::new();
        let r = ph.move_circle(&mut q, 250.0, 300.0, 10.0, 100.0, 0.0, 0.0, 1000.0, 600.0, 2.0);
        assert!(r.x <= 290.0 + 1e-9 && r.hit);
        let o = ph.overlap(&mut q, 293.0, 300.0, 10.0);
        assert!(o.hit && o.kind == KIND_WALL && o.id == 7);
        let mj = ph.move_json(&r);
        assert!(mj.contains("\"ok\":1") && mj.contains("\"hit\":true") && mj.contains("\"steps\":") , "{}", mj);
        let oj = ph.overlap_json(&o);
        assert!(oj.contains("\"hit\":true") && oj.contains("\"id\":7") && oj.contains("\"kind\":0"), "{}", oj);
        let sj = ph.stats_json();
        assert!(sj.contains("\"calls\":1") && sj.contains("\"substep\":7") && sj.contains("\"overlaps\":1") && sj.contains("\"passes\":2"), "{}", sj);
        assert_eq!(sj.matches('{').count(), sj.matches('}').count());
        for s in [&mj, &oj] {
            assert_eq!(s.matches('{').count(), s.matches('}').count());
        }
        // 非 ok 结果 JSON
        let bad = MoveResult { ok: false, x: f64::NAN, y: 1.0, ..Default::default() };
        let bj = ph.move_json(&bad);
        assert!(bj.contains("\"ok\":0") && !bj.contains("NaN"), "{}", bj);
    }

    #[test]
    fn long_sequence_no_penetration_in_cluttered_world() {
        let mut q = test_world(
            &[(300.0, 200.0, 340.0, 420.0), (500.0, 100.0, 560.0, 500.0), (100.0, 100.0, 180.0, 140.0), (700.0, 300.0, 704.0, 520.0)],
            &[(420.0, 300.0, 26.0), (620.0, 380.0, 18.0)],
            900.0, 600.0,
        );
        let mut ph = Physics::new();
        let mut x = 200.0;
        let mut y = 300.0;
        let dirs = [(60.0, 0.0), (0.0, 70.0), (0.0, -70.0), (-60.0, 0.0), (45.0, 30.0), (0.0, 90.0), (80.0, 20.0)];
        for k in 0..70 {
            let (dx, dy) = dirs[k % dirs.len()];
            let r = ph.move_circle(&mut q, x, y, 12.0, dx * 2.0, dy * 2.0, 0.0, 900.0, 600.0, 2.0);
            assert!(r.ok);
            x = r.x;
            y = r.y;
            assert!(x >= 14.0 - 1e-9 && x <= 886.0 + 1e-9 && y >= 14.0 - 1e-9 && y <= 586.0 + 1e-9, "out of bounds {},{}", x, y);
            let o = ph.overlap(&mut q, x, y, 12.0 - 0.02);
            assert!(!o.hit, "step {} embedded at ({},{}) depth {}", k, x, y, o.depth);
        }
        assert!(ph.stats.calls == 70 && ph.stats.steps > 70);
    }
}