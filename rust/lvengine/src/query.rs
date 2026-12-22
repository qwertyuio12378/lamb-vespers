//! 碰撞查询（Rust 空间索引 · v1.3.8）
//!
//! 静态碰撞体注册表 + 均匀网格宽相位 + 精确几何测试：
//!   · 碰撞体：kind 0 = 墙（矩形，skipWalls 时跳过）/ 1 = 矩形道具 / 2 = 圆形道具；id 由调用方分配（与 JS 网格编号一致）
//!   · 宽相位：按 cell×cell 均匀网格登记（AABB 外扩 max_pad，与 JS 侧 sgrid 同构）；查询只测线段包围盒覆盖格内的候选
//!   · 查询：
//!       clear(x0,y0,x1,y1,pad,skipWalls)  线段通道是否被阻挡（精确距离判定，替代 13px 步进采样）
//!       ray(x0,y0,dx,dy,range,skipWalls)  射线最近命中（t 像素距离 / 法线 / id / kind），替代 8px 步进采样
//!
//! 与 JS 参照语义（core.js 的 hitRectPad + 圆距离 + 分段采样）对齐：
//!   · pad <= 0：矩形按闭集（含边界）相交；圆按 dist < r（严格）
//!   · pad >  0：矩形按欧氏距离 < pad —— 圆角膨胀 rect⊕disk(pad) = 横向带 ∪ 纵向带 ∪ 四角圆盘；圆按 dist < r + pad
//!   · 「起点已落在膨胀区内」按采样语义处理：沿线段离开该体的距离 ≤ GRAZE_PX(12px) 视为擦边放行，深穿才判阻挡
//!   · 射线：方向向量内部归一化，t 为像素距离（0..=range）；起点在体内命中 t=0

/// 碰撞体种类：0 = 墙（skipWalls 跳过），1 = 矩形道具，2 = 圆形道具
pub const KIND_WALL: u8 = 0;
pub const KIND_RECT: u8 = 1;
pub const KIND_CIRCLE: u8 = 2;

/// 注册表容量上限（正常合图 529 个：53 墙 + 223 矩形 + 253 圆）
pub const MAX_COLLIDERS: usize = 4096;
/// 网格格子上限（88×64 = 5632，远小于此）
pub const MAX_CELLS: usize = 262144;

#[derive(Clone, Copy, Debug)]
pub struct Collider {
    pub kind: u8,
    pub id: i32,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub r: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hit {
    pub t: f64,   // 沿射线方向的距离（px；方向向量内部归一化）
    pub nx: f64,  // 命中面法线（指向射线来向）
    pub ny: f64,
    pub id: i32,
    pub kind: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub colliders: usize,
    pub walls: usize,
    pub rects: usize,
    pub circles: usize,
    pub cell: f64,
    pub max_pad: f64,
    pub cols: usize,
    pub rows: usize,
    pub cells: usize,
    pub non_empty: usize,
    pub entries: usize,
    pub segs: u64,
    pub rays: u64,
    pub blocked: u64,
    pub hits: u64,
    pub visited: u64,
}

pub struct QueryWorld {
    pub colliders: Vec<Collider>,
    pub cell: f64,
    pub max_pad: f64,
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Vec<u32>>,
    /// 候选去重：每个碰撞体最近一次被访问的查询序号
    stamps: Vec<u32>,
    cur_stamp: u32,
    pub ready: bool,
    pub segs: u64,
    pub rays: u64,
    pub blocked: u64,
    pub hits: u64,
    pub visited: u64,
    pub last_hit: Option<Hit>,
}

impl Default for QueryWorld {
    fn default() -> Self {
        Self::new()
    }
}

// ————————————————————————— 几何工具（f64，纯函数，单测可直接覆盖） —————————————————————————

/// 点到矩形的距离平方（点在矩形内为 0）
pub fn point_rect_dist2(px: f64, py: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let dx = if px < x0 {
        x0 - px
    } else if px > x1 {
        px - x1
    } else {
        0.0
    };
    let dy = if py < y0 {
        y0 - py
    } else if py > y1 {
        py - y1
    } else {
        0.0
    };
    dx * dx + dy * dy
}

/// 点到线段的距离平方
pub fn point_seg_dist2(cx: f64, cy: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = cx - ax;
    let wy = cy - ay;
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 {
        ((wx * vx + wy * vy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    dx * dx + dy * dy
}

/// 线段与闭矩形是否相交（Liang–Barsky，含边界）
pub fn seg_intersects_rect(ax: f64, ay: f64, bx: f64, by: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let p = [-dx, dx, -dy, dy];
    let q = [ax - x0, x1 - ax, ay - y0, y1 - ay];
    for i in 0..4 {
        if p[i] == 0.0 {
            if q[i] < 0.0 {
                return false;
            }
        } else {
            let r = q[i] / p[i];
            if p[i] < 0.0 {
                if r > t1 {
                    return false;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return false;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    t0 <= t1
}

fn in_closed_rect(px: f64, py: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    px >= x0 && px <= x1 && py >= y0 && py <= y1
}

/// 「起点已在膨胀区内」的擦边阈值（px）：起点所在碰撞体在起点处沿线段方向的剩余长度
/// ≤ 该值视为擦边（与旧 JS 13px 步进采样「第一个采样点已在区外」等价），否则判阻挡。
pub const GRAZE_PX: f64 = 12.0;

/// A 在闭矩形内，沿单位方向 u 前进离开矩形的距离
fn exit_dist_rect(ax: f64, ay: f64, ux: f64, uy: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let mut t = f64::INFINITY;
    if ux > 1e-12 {
        t = t.min((x1 - ax) / ux);
    } else if ux < -1e-12 {
        t = t.min((x0 - ax) / ux);
    }
    if uy > 1e-12 {
        t = t.min((y1 - ay) / uy);
    } else if uy < -1e-12 {
        t = t.min((y0 - ay) / uy);
    }
    if t.is_finite() {
        t.max(0.0)
    } else {
        0.0
    }
}

/// A 在圆内（|A-C| < R），沿单位方向 u 前进离开圆的距离
fn exit_dist_circle(ax: f64, ay: f64, ux: f64, uy: f64, cx: f64, cy: f64, r: f64) -> f64 {
    let fx = ax - cx;
    let fy = ay - cy;
    let b = fx * ux + fy * uy;
    let cc = fx * fx + fy * fy - r * r; // < 0
    let disc = b * b - cc;
    if disc <= 0.0 {
        return 0.0;
    }
    (-b + disc.sqrt()).max(0.0)
}

/// 单碰撞体：线段 A→B 是否「阻挡」（pad 语义见模块注释）
pub fn collider_blocks(c: &Collider, ax: f64, ay: f64, bx: f64, by: f64, pad: f64) -> bool {
    let vx = bx - ax;
    let vy = by - ay;
    let len = (vx * vx + vy * vy).sqrt();
    let (ux, uy) = if len > 1e-12 { (vx / len, vy / len) } else { (0.0, 0.0) };
    if c.kind == KIND_CIRCLE {
        let rr = c.r + pad.max(0.0);
        let rr2 = rr * rr;
        let dax = ax - c.x0;
        let day = ay - c.y0;
        if dax * dax + day * day < rr2 {
            // 起点在圆内（含 pad 膨胀）：只看沿线段方向离开圆的距离 —— 擦边放行，深穿阻挡
            return exit_dist_circle(ax, ay, ux, uy, c.x0, c.y0, rr) > GRAZE_PX;
        }
        return point_seg_dist2(c.x0, c.y0, ax, ay, bx, by) < rr2;
    }
    let (x0, y0, x1, y1) = (c.x0, c.y0, c.x1, c.y1);
    if pad <= 0.0 {
        if in_closed_rect(ax, ay, x0, y0, x1, y1) {
            return exit_dist_rect(ax, ay, ux, uy, x0, y0, x1, y1) > GRAZE_PX;
        }
        return seg_intersects_rect(ax, ay, bx, by, x0, y0, x1, y1);
    }
    // 圆角膨胀：S = rect ⊕ disk(pad) = 横向带 ∪ 纵向带 ∪ 四角圆盘（凸集）
    let p2 = pad * pad;
    if point_rect_dist2(ax, ay, x0, y0, x1, y1) < p2 {
        // 起点在膨胀区内：离开 S 的距离 = 所含各凸块离开距离的最大值
        let mut exit = 0.0f64;
        if in_closed_rect(ax, ay, x0 - pad, y0, x1 + pad, y1) {
            exit = exit.max(exit_dist_rect(ax, ay, ux, uy, x0 - pad, y0, x1 + pad, y1));
        }
        if in_closed_rect(ax, ay, x0, y0 - pad, x1, y1 + pad) {
            exit = exit.max(exit_dist_rect(ax, ay, ux, uy, x0, y0 - pad, x1, y1 + pad));
        }
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        for &(cx, cy) in corners.iter() {
            let dx = ax - cx;
            let dy = ay - cy;
            if dx * dx + dy * dy < p2 {
                exit = exit.max(exit_dist_circle(ax, ay, ux, uy, cx, cy, pad));
            }
        }
        return exit > GRAZE_PX;
    }
    // 横向带 [x0-p, x1+p] × [y0, y1]
    if seg_intersects_rect(ax, ay, bx, by, x0 - pad, y0, x1 + pad, y1) {
        return true;
    }
    // 纵向带 [x0, x1] × [y0-p, y1+p]
    if seg_intersects_rect(ax, ay, bx, by, x0, y0 - pad, x1, y1 + pad) {
        return true;
    }
    // 四角圆盘
    point_seg_dist2(x0, y0, ax, ay, bx, by) < p2
        || point_seg_dist2(x1, y0, ax, ay, bx, by) < p2
        || point_seg_dist2(x0, y1, ax, ay, bx, by) < p2
        || point_seg_dist2(x1, y1, ax, ay, bx, by) < p2
}

/// 单碰撞体：射线 A + D·t（D 为单位方向）在 [0, range] 内的最近命中（矩形闭集 / 圆盘）
pub fn collider_ray(c: &Collider, ox: f64, oy: f64, dx: f64, dy: f64, range: f64) -> Option<Hit> {
    if c.kind == KIND_CIRCLE {
        let fx = ox - c.x0;
        let fy = oy - c.y0;
        let b = fx * dx + fy * dy;
        let cc = fx * fx + fy * fy - c.r * c.r;
        if cc < 0.0 {
            // 起点在圆内 → t = 0
            let l = (fx * fx + fy * fy).sqrt();
            let (nx, ny) = if l > 1e-9 { (-fx / l, -fy / l) } else { (-dx, -dy) };
            return Some(Hit { t: 0.0, nx, ny, id: c.id, kind: c.kind });
        }
        if b > 0.0 {
            return None; // 圆在射线背后
        }
        let disc = b * b - cc;
        if disc < 0.0 {
            return None;
        }
        let t = -b - disc.sqrt();
        if t < 0.0 || t > range {
            return None;
        }
        let px = fx + dx * t;
        let py = fy + dy * t;
        let l = (px * px + py * py).sqrt();
        let (nx, ny) = if l > 1e-9 { (px / l, py / l) } else { (-dx, -dy) };
        return Some(Hit { t, nx, ny, id: c.id, kind: c.kind });
    }
    // 矩形：slab
    let (x0, y0, x1, y1) = (c.x0, c.y0, c.x1, c.y1);
    let mut tmin = 0.0f64;
    let mut tmax = f64::INFINITY;
    let mut axis = 0u8; // 0 = x, 1 = y
    let mut sign = 0.0f64;
    if dx.abs() < 1e-12 {
        if ox < x0 || ox > x1 {
            return None;
        }
    } else {
        let inv = 1.0 / dx;
        let mut ta = (x0 - ox) * inv;
        let mut tb = (x1 - ox) * inv;
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        if ta > tmin {
            tmin = ta;
            axis = 0;
            sign = -dx.signum();
        }
        if tb < tmax {
            tmax = tb;
        }
        if tmin > tmax {
            return None;
        }
    }
    if dy.abs() < 1e-12 {
        if oy < y0 || oy > y1 {
            return None;
        }
    } else {
        let inv = 1.0 / dy;
        let mut ta = (y0 - oy) * inv;
        let mut tb = (y1 - oy) * inv;
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        if ta > tmin {
            tmin = ta;
            axis = 1;
            sign = -dy.signum();
        }
        if tb < tmax {
            tmax = tb;
        }
        if tmin > tmax {
            return None;
        }
    }
    if tmin > range {
        return None;
    }
    // 起点在矩形内：t = 0（正常游戏不会出现：玩家/子弹不在墙里）
    if tmin <= 0.0 {
        let inside = in_closed_rect(ox, oy, x0, y0, x1, y1);
        if !inside {
            return None;
        }
        return Some(Hit { t: 0.0, nx: -dx, ny: -dy, id: c.id, kind: c.kind });
    }
    let (nx, ny) = if axis == 0 { (sign, 0.0) } else { (0.0, sign) };
    Some(Hit { t: tmin, nx, ny, id: c.id, kind: c.kind })
}

// ————————————————————————— 查询世界 —————————————————————————

impl QueryWorld {
    pub fn new() -> Self {
        QueryWorld {
            colliders: Vec::new(),
            cell: 160.0,
            max_pad: 40.0,
            cols: 0,
            rows: 0,
            cells: Vec::new(),
            stamps: Vec::new(),
            cur_stamp: 0,
            ready: false,
            segs: 0,
            rays: 0,
            blocked: 0,
            hits: 0,
            visited: 0,
            last_hit: None,
        }
    }

    fn bbox(c: &Collider) -> (f64, f64, f64, f64) {
        if c.kind == KIND_CIRCLE {
            (c.x0 - c.r, c.y0 - c.r, c.x0 + c.r, c.y0 + c.r)
        } else {
            (c.x0, c.y0, c.x1, c.y1)
        }
    }

    /// 开始登记一批碰撞体：重置注册表与网格，cell / max_pad / w / h 决定宽相位划分
    pub fn begin(&mut self, cell: f64, max_pad: f64, w: f64, h: f64) {
        self.colliders.clear();
        self.cells.clear();
        self.stamps.clear();
        self.cur_stamp = 0;
        self.ready = false;
        self.last_hit = None;
        let cell = if cell.is_finite() && cell >= 4.0 { cell } else { 160.0 };
        let max_pad = if max_pad.is_finite() && max_pad >= 0.0 { max_pad } else { 0.0 };
        let w = if w.is_finite() && w > 0.0 { w } else { cell };
        let h = if h.is_finite() && h > 0.0 { h } else { cell };
        let mut cols = ((w / cell).ceil() as usize).max(1);
        let mut rows = ((h / cell).ceil() as usize).max(1);
        if cols.saturating_mul(rows) > MAX_CELLS {
            // 世界过大：退化到 1×1（查询走全量，不会越界）
            cols = 1;
            rows = 1;
        }
        self.cell = cell;
        self.max_pad = max_pad;
        self.cols = cols;
        self.rows = rows;
        self.cells = vec![Vec::new(); cols * rows];
    }

    fn register(&mut self, ci: usize) {
        if self.cols == 0 || self.rows == 0 || self.cells.is_empty() {
            return;
        }
        let pad = self.max_pad;
        let cell = self.cell;
        let (bx0, by0, bx1, by1) = Self::bbox(&self.colliders[ci]);
        let cx0f = ((bx0 - pad) / cell).floor();
        let cy0f = ((by0 - pad) / cell).floor();
        let cx1f = ((bx1 + pad) / cell).floor();
        let cy1f = ((by1 + pad) / cell).floor();
        if !(cx0f.is_finite() && cy0f.is_finite() && cx1f.is_finite() && cy1f.is_finite()) {
            return;
        }
        let cols = self.cols as i64;
        let rows = self.rows as i64;
        let cx0 = (cx0f as i64).max(0);
        let cy0 = (cy0f as i64).max(0);
        let cx1 = (cx1f as i64).min(cols - 1);
        let cy1 = (cy1f as i64).min(rows - 1);
        if cx1 < cx0 || cy1 < cy0 {
            return;
        }
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                self.cells[(cy * cols + cx) as usize].push(ci as u32);
            }
        }
    }

    /// 登记一个矩形（墙 / 矩形道具）；超过容量返回 false
    pub fn add_rect(&mut self, kind: u8, id: i32, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        if self.colliders.len() >= MAX_COLLIDERS {
            return false;
        }
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return false;
        }
        let (ax, bx) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        let (ay, by) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        self.colliders.push(Collider { kind, id, x0: ax, y0: ay, x1: bx, y1: by, r: 0.0 });
        let ci = self.colliders.len() - 1;
        self.register(ci);
        true
    }

    /// 登记一个圆（圆形道具）；半径非正 / 非有限返回 false
    pub fn add_circle(&mut self, kind: u8, id: i32, cx: f64, cy: f64, r: f64) -> bool {
        if self.colliders.len() >= MAX_COLLIDERS {
            return false;
        }
        if !(cx.is_finite() && cy.is_finite() && r.is_finite()) || r <= 0.0 {
            return false;
        }
        self.colliders.push(Collider { kind, id, x0: cx, y0: cy, x1: cx, y1: cy, r });
        let ci = self.colliders.len() - 1;
        self.register(ci);
        true
    }

    /// 结束登记：构建去重戳表，标记就绪；返回碰撞体数量
    pub fn end(&mut self) -> i32 {
        self.stamps = vec![0u32; self.colliders.len()];
        self.cur_stamp = 0;
        self.ready = !self.colliders.is_empty();
        self.colliders.len() as i32
    }

    /// 收集线段包围盒（外扩 grow）覆盖格内的候选（去重）；返回是否用了全量回退
    pub(crate) fn candidates(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, grow: f64, out: &mut Vec<u32>) -> bool {
        out.clear();
        let n = self.colliders.len();
        if n == 0 {
            return false;
        }
        let minx = x0.min(x1) - grow;
        let miny = y0.min(y1) - grow;
        let maxx = x0.max(x1) + grow;
        let maxy = y0.max(y1) + grow;
        if grow > self.max_pad || self.cells.is_empty() {
            for i in 0..n {
                out.push(i as u32);
            }
            return true;
        }
        let cell = self.cell;
        let cols = self.cols as i64;
        let rows = self.rows as i64;
        let cx0 = ((minx / cell).floor() as i64).max(0);
        let cy0 = ((miny / cell).floor() as i64).max(0);
        let cx1 = ((maxx / cell).floor() as i64).min(cols - 1);
        let cy1 = ((maxy / cell).floor() as i64).min(rows - 1);
        if cx1 < cx0 || cy1 < cy0 {
            return false;
        }
        self.cur_stamp = self.cur_stamp.wrapping_add(1);
        if self.cur_stamp == 0 {
            for s in self.stamps.iter_mut() {
                *s = 0;
            }
            self.cur_stamp = 1;
        }
        let stamp = self.cur_stamp;
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let cellv = &self.cells[(cy * cols + cx) as usize];
                for &ci in cellv {
                    let idx = ci as usize;
                    if idx < self.stamps.len() && self.stamps[idx] != stamp {
                        self.stamps[idx] = stamp;
                        out.push(ci);
                    }
                }
            }
        }
        false
    }

    /// 线段通道：是否被阻挡（true = 有阻挡）。flags bit0 = 1 → 跳过墙（墙顶行走）
    pub fn segment_blocked(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, pad: f64, flags: i32) -> bool {
        if !self.ready {
            return false;
        }
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return false;
        }
        let pad = if pad.is_finite() && pad > 0.0 { pad } else { 0.0 };
        let skip_walls = (flags & 1) != 0;
        let mut cand: Vec<u32> = Vec::new();
        let brute = self.candidates(x0, y0, x1, y1, pad, &mut cand);
        let _ = brute;
        self.segs += 1;
        let mut blocked = false;
        for &ci in cand.iter() {
            let c = self.colliders[ci as usize];
            if skip_walls && c.kind == KIND_WALL {
                continue;
            }
            self.visited += 1;
            if collider_blocks(&c, x0, y0, x1, y1, pad) {
                blocked = true;
                break;
            }
        }
        // 计数不依赖早退：逐步累计更直观（visited 已计入，命中即停）
        if blocked {
            self.blocked += 1;
        }
        blocked
    }

    /// 射线：起点 (ox,oy)，单位方向 (dx,dy)，最大距离 range；flags bit0 = 跳过墙。命中写入 last_hit 并返回 true
    pub fn raycast(&mut self, ox: f64, oy: f64, dx: f64, dy: f64, range: f64, flags: i32) -> bool {
        self.last_hit = None;
        if !self.ready {
            return false;
        }
        if !(ox.is_finite() && oy.is_finite() && dx.is_finite() && dy.is_finite() && range.is_finite()) {
            return false;
        }
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-12 || range <= 0.0 {
            return false;
        }
        let (ux, uy) = (dx / len, dy / len);
        let ex = ox + ux * range;
        let ey = oy + uy * range;
        let skip_walls = (flags & 1) != 0;
        let mut cand: Vec<u32> = Vec::new();
        self.candidates(ox, oy, ex, ey, 0.0, &mut cand);
        self.rays += 1;
        let mut best: Option<Hit> = None;
        for &ci in cand.iter() {
            let c = self.colliders[ci as usize];
            if skip_walls && c.kind == KIND_WALL {
                continue;
            }
            self.visited += 1;
            if let Some(h) = collider_ray(&c, ox, oy, ux, uy, range) {
                if best.map_or(true, |b| h.t < b.t) {
                    best = Some(h);
                }
            }
        }
        match best {
            Some(h) => {
                self.last_hit = Some(h);
                self.hits += 1;
                true
            }
            None => false,
        }
    }

    pub fn last_hit(&self) -> Hit {
        self.last_hit.unwrap_or_default()
    }

    pub fn stats(&self) -> Stats {
        let mut walls = 0usize;
        let mut rects = 0usize;
        let mut circles = 0usize;
        for c in &self.colliders {
            match c.kind {
                KIND_WALL => walls += 1,
                KIND_RECT => rects += 1,
                _ => circles += 1,
            }
        }
        let mut non_empty = 0usize;
        let mut entries = 0usize;
        for c in &self.cells {
            if !c.is_empty() {
                non_empty += 1;
                entries += c.len();
            }
        }
        Stats {
            colliders: self.colliders.len(),
            walls,
            rects,
            circles,
            cell: self.cell,
            max_pad: self.max_pad,
            cols: self.cols,
            rows: self.rows,
            cells: self.cells.len(),
            non_empty,
            entries,
            segs: self.segs,
            rays: self.rays,
            blocked: self.blocked,
            hits: self.hits,
            visited: self.visited,
        }
    }

    pub fn stats_json(&self) -> String {
        let s = self.stats();
        format!(
            "{{\"ready\":{},\"colliders\":{},\"walls\":{},\"rects\":{},\"circles\":{},\"cell\":{},\"maxPad\":{},\"cols\":{},\"rows\":{},\"cells\":{},\"nonEmpty\":{},\"entries\":{},\"segs\":{},\"rays\":{},\"blocked\":{},\"hits\":{},\"visited\":{}}}",
            if self.ready { "true" } else { "false" },
            s.colliders,
            s.walls,
            s.rects,
            s.circles,
            s.cell,
            s.max_pad,
            s.cols,
            s.rows,
            s.cells,
            s.non_empty,
            s.entries,
            s.segs,
            s.rays,
            s.blocked,
            s.hits,
            s.visited
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> QueryWorld {
        // 500×300 世界：一面墙 [200,100]→[240,180]（id 0，墙），矩形 [300,200]→[340,240]（id 1），圆 (100,100) r=20（id 2）
        let mut q = QueryWorld::new();
        q.begin(100.0, 20.0, 500.0, 300.0);
        assert!(q.add_rect(KIND_WALL, 0, 200.0, 100.0, 240.0, 180.0));
        assert!(q.add_rect(KIND_RECT, 1, 300.0, 200.0, 340.0, 240.0));
        assert!(q.add_circle(KIND_CIRCLE, 2, 100.0, 100.0, 20.0));
        assert_eq!(q.end(), 3);
        q
    }

    #[test]
    fn grid_layout_matches_expected_cells() {
        let q = demo();
        assert_eq!((q.cols, q.rows), (5, 3));
        assert_eq!(q.cells.len(), 15);
        let s = q.stats();
        assert_eq!((s.walls, s.rects, s.circles), (1, 1, 1));
        assert!(s.entries >= 3 && s.non_empty >= 1);
        assert!(q.ready);
    }

    #[test]
    fn segment_clear_basic_wall() {
        let mut q = demo();
        // 穿过墙
        assert!(q.segment_blocked(100.0, 140.0, 300.0, 140.0, 0.0, 0));
        // 从墙上方绕过
        assert!(!q.segment_blocked(100.0, 50.0, 300.0, 50.0, 0.0, 0));
        // skipWalls → 墙不算，畅通
        assert!(!q.segment_blocked(150.0, 140.0, 280.0, 140.0, 0.0, 1));
        // 矩形道具不被 skipWalls 跳过
        assert!(q.segment_blocked(280.0, 220.0, 420.0, 220.0, 0.0, 1));
        // 圆：穿过中心
        assert!(q.segment_blocked(50.0, 100.0, 150.0, 100.0, 0.0, 0));
        // 擦着圆外侧（y=121，距离 21 > 20）→ 畅通
        assert!(!q.segment_blocked(50.0, 121.0, 150.0, 121.0, 0.0, 0));
        assert_eq!(q.stats().blocked, 3);
        assert_eq!(q.stats().segs, 6);
    }

    #[test]
    fn pad_blocks_only_when_distance_below_pad() {
        // 墙左边缘 x=200（y∈[100,180]）
        let mut q = demo();
        // 距墙 4px 的竖线 x=196：pad 3 畅通 / pad 5 阻挡
        assert!(!q.segment_blocked(196.0, 90.0, 196.0, 190.0, 3.0, 0), "4 > 3 应畅通");
        assert!(q.segment_blocked(196.0, 90.0, 196.0, 190.0, 5.0, 0), "4 < 5 应阻挡");
        // 只接近到 4px 的水平线段（终点在 x=196, y=140）→ pad 5 阻挡（终点落入膨胀区且起点在外）
        assert!(q.segment_blocked(100.0, 140.0, 196.0, 140.0, 5.0, 0));
        // 只接近到 10px（终点 x=190）→ pad 5 畅通
        assert!(!q.segment_blocked(100.0, 140.0, 190.0, 140.0, 5.0, 0));
    }

    #[test]
    fn rounded_corner_blocks_only_inside_disk() {
        let mut q = QueryWorld::new();
        q.begin(100.0, 20.0, 400.0, 300.0);
        q.add_rect(KIND_RECT, 0, 200.0, 100.0, 240.0, 180.0);
        q.end();
        let pad = 10.0;
        // 角点 (200,100)。斜线 (170,70)→(196,96) 经过 (193,93)：到角点距离 9.90 < 10 → 阻挡（角部圆盘）
        assert!(q.segment_blocked(170.0, 70.0, 196.0, 96.0, pad, 0), "角部圆盘内应阻挡");
        // 斜线 (170,70)→(192,92)：到角点最近距离 11.31 > 10 → 畅通（方形膨胀会误判为阻挡）
        assert!(!q.segment_blocked(170.0, 70.0, 192.0, 92.0, pad, 0), "圆角外侧应畅通（方形角会误判）");
        // 离左边缘 9px 的竖线 x=191 → 阻挡（在横向带内）
        assert!(q.segment_blocked(191.0, 40.0, 191.0, 300.0, pad, 0), "横带内应阻挡");
        // 离左边缘 11px 的竖线 x=189 → 畅通
        assert!(!q.segment_blocked(189.0, 40.0, 189.0, 300.0, pad, 0), "横带外应畅通");
    }

    #[test]
    fn circle_pad_distance() {
        let mut q = demo(); // 圆 (100,100) r=20
        // 竖线 x = 100 + 20 + 5 = 125 → 距离 25
        assert!(!q.segment_blocked(125.0, 0.0, 125.0, 200.0, 4.0, 0), "25 > 24 畅通");
        assert!(q.segment_blocked(125.0, 0.0, 125.0, 200.0, 6.0, 0), "25 < 26 阻挡");
        assert!(!q.segment_blocked(121.0, 0.0, 121.0, 200.0, 0.0, 0), "擦圆外 1px");
        assert!(q.segment_blocked(119.0, 0.0, 119.0, 200.0, 0.0, 0), "穿圆内 1px");
    }

    #[test]
    fn start_inside_grazing_clear_deep_inside_blocks() {
        let mut q = demo();
        // 从墙里距左边缘 5px 处 (205,140) 向左出去：离开距离 5 ≤ 12 → 擦边放行
        assert!(!q.segment_blocked(205.0, 140.0, 100.0, 140.0, 0.0, 0));
        // 从墙里 20px 深处 (220,140) 向左：离开距离 20 > 12 → 与采样一致判阻挡
        assert!(q.segment_blocked(220.0, 140.0, 100.0, 140.0, 0.0, 0));
        // 两端都在墙里：阻挡
        assert!(q.segment_blocked(210.0, 140.0, 230.0, 140.0, 0.0, 0));
        // 起点在膨胀区（距墙 3px，pad 10）向左离开：离开距离 3 ≤ 12 → 放行
        assert!(!q.segment_blocked(197.0, 140.0, 100.0, 140.0, 10.0, 0));
        // 起点在膨胀区，向右横穿整面墙：离开膨胀区距离 = 240+10-197 = 53 > 12 → 阻挡
        assert!(q.segment_blocked(197.0, 140.0, 300.0, 140.0, 10.0, 0));
        // 圆：起点在圆内 2px（x=82, y=100，r=20 → 距圆心 18）向左离开：离开距离 2 ≤ 12 → 放行
        assert!(!q.segment_blocked(82.0, 100.0, 0.0, 100.0, 0.0, 0));
        // 圆：起点在圆心，向右（离开距离 20 > 12）→ 阻挡
        assert!(q.segment_blocked(100.0, 100.0, 200.0, 100.0, 0.0, 0));
    }

    #[test]
    fn raycast_hits_nearest_with_normal_and_id() {
        let mut q = demo();
        // 从左侧水平射向墙
        assert!(q.raycast(0.0, 140.0, 1.0, 0.0, 400.0, 0));
        let h = q.last_hit();
        assert!((h.t - 200.0).abs() < 1e-9, "t={}", h.t);
        assert!((h.nx + 1.0).abs() < 1e-9 && h.ny.abs() < 1e-9, "n=({},{})", h.nx, h.ny);
        assert_eq!((h.id, h.kind), (0, KIND_WALL));
        // 从上往下打墙的顶面
        assert!(q.raycast(220.0, 0.0, 0.0, 1.0, 400.0, 0));
        let h = q.last_hit();
        assert!((h.t - 100.0).abs() < 1e-9 && (h.ny + 1.0).abs() < 1e-9 && h.nx.abs() < 1e-9, "t={} n=({},{})", h.t, h.nx, h.ny);
        // 圆：从 (0,100) 向右 → 命中 x=80，法线 (-1,0)，id 2
        assert!(q.raycast(0.0, 100.0, 1.0, 0.0, 400.0, 0));
        let h = q.last_hit();
        assert!((h.t - 80.0).abs() < 1e-9, "t={}", h.t);
        assert!((h.nx + 1.0).abs() < 1e-9 && h.ny.abs() < 1e-9, "n=({},{})", h.nx, h.ny);
        assert_eq!((h.id, h.kind), (2, KIND_CIRCLE));
        // skipWalls：墙被跳过 → 从 (0,140) 向右无其它碰撞体 → 未命中
        assert!(!q.raycast(0.0, 140.0, 1.0, 0.0, 400.0, 1));
        assert!(!q.raycast(0.0, 140.0, 1.0, 0.0, 150.0, 0), "射程 150 < 200 应未命中");
        // 命中计数：前 3 次命中 + 后面 2 次未中（1 次是越过射程 / skipWalls 不算 hit）
        assert_eq!(q.stats().rays, 5);
        assert_eq!(q.stats().hits, 3);
    }

    #[test]
    fn raycast_nearest_of_two_colliders() {
        let mut q = demo();
        // 从 (50,100) 向右：先圆 (t=30) 后墙 (t=150)
        assert!(q.raycast(50.0, 100.0, 1.0, 0.0, 400.0, 0));
        assert_eq!(q.last_hit().id, 2);
        assert!((q.last_hit().t - 30.0).abs() < 1e-9);
        // 非单位方向 (2,0)：内部归一化为单位方向，t 始终是像素距离 → 30
        assert!(q.raycast(50.0, 100.0, 2.0, 0.0, 200.0, 0));
        assert!((q.last_hit().t - 30.0).abs() < 1e-9, "t={}", q.last_hit().t);
    }

    #[test]
    fn brute_fallback_when_pad_exceeds_max_pad() {
        let mut q = demo();
        // pad 50 > max_pad 20 → 全量候选；距墙 45px 的竖线 x=155 → 畅通（45<50? 155 到 200 距离 45 < 50 → 阻挡）
        assert!(q.segment_blocked(155.0, 140.0, 155.0, 150.0, 45.0, 0));
        assert!(!q.segment_blocked(145.0, 140.0, 145.0, 150.0, 45.0, 0));
    }

    #[test]
    fn stats_json_is_structurally_sound() {
        let mut q = demo();
        q.segment_blocked(100.0, 140.0, 300.0, 140.0, 0.0, 0);
        q.raycast(0.0, 140.0, 1.0, 0.0, 400.0, 0);
        let s = q.stats_json();
        assert!(s.starts_with('{') && s.ends_with('}'));
        assert_eq!(s.matches('{').count(), s.matches('}').count());
        for k in ["\"ready\":true", "\"colliders\":3", "\"walls\":1", "\"rects\":1", "\"circles\":1", "\"segs\":1", "\"rays\":1", "\"blocked\":1", "\"hits\":1"] {
            assert!(s.contains(k), "{} missing in {}", k, s);
        }
    }

    #[test]
    fn empty_and_invalid_worlds_are_safe() {
        let mut q = QueryWorld::new();
        assert!(!q.segment_blocked(0.0, 0.0, 10.0, 10.0, 0.0, 0));
        assert!(!q.raycast(0.0, 0.0, 1.0, 0.0, 10.0, 0));
        q.begin(f64::NAN, -5.0, f64::NAN, -1.0);
        assert_eq!(q.end(), 0);
        assert!(!q.ready);
        assert!(!q.segment_blocked(0.0, 0.0, f64::NAN, 1.0, 0.0, 0));
        // 退化：圆半径 <= 0 / 非有限 拒绝登记
        q.begin(100.0, 10.0, 300.0, 300.0);
        assert!(!q.add_circle(KIND_CIRCLE, 0, 10.0, 10.0, 0.0));
        assert!(!q.add_circle(KIND_CIRCLE, 0, 10.0, 10.0, -3.0));
        assert!(!q.add_rect(KIND_RECT, 0, f64::NAN, 0.0, 10.0, 10.0));
        // 反向坐标自动归一
        assert!(q.add_rect(KIND_RECT, 1, 50.0, 60.0, 30.0, 40.0));
        assert!(q.add_circle(KIND_CIRCLE, 2, -500.0, -500.0, 6.0));
        assert_eq!(q.end(), 2);
        // 世界外的碰撞体：登记跳过但计数保留；查询不崩溃
        assert!(!q.segment_blocked(0.0, 0.0, 20.0, 20.0, 0.0, 0));
        assert!(q.segment_blocked(25.0, 50.0, 60.0, 50.0, 0.0, 0));
    }

    #[test]
    fn capacity_is_bounded() {
        let mut q = QueryWorld::new();
        q.begin(100.0, 10.0, 1000.0, 1000.0);
        for i in 0..(MAX_COLLIDERS + 10) {
            let x = (i % 100) as f64 * 8.0;
            let ok = q.add_rect(KIND_RECT, i as i32, x, 10.0, x + 4.0, 14.0);
            if i < MAX_COLLIDERS {
                assert!(ok);
            } else {
                assert!(!ok, "超过上限应拒绝登记");
            }
        }
        assert_eq!(q.end(), MAX_COLLIDERS as i32);
    }
}