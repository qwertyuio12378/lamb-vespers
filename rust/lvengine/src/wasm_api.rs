//! WASM / C ABI 导出（wasm32-unknown-unknown 构建用）：
//! 让宿主与桌面浏览器（Playwright）能用同一份 Rust 内核代码做联调与回归：
//!   lv_call(op, a, b, c, d, e) -> i32   执行操作；字符串结果写入 OUT 缓冲并返回其长度
//!   lv_out_ptr() / lv_out_len()          读取上一次字符串结果（UTF-8）
//! op: 0 init / 1 resync(now) / 2 setRunning(r) / 3 setScene(id, playing) / 4 setDrs(en) / 5 drsReset
//!     6 tick(now, fpsCap, u, r, p) / 7 drsStats / 8 pacing / 9 profiler / 10 overlay / 11 selftest / 12 info / 13 version
//!     14 rngSeed(seed) / 15 rngNext -> i32 = floor(u*2^31) / 16 rngStats / 17 queryStats
//!   碰撞查询（v1.3.8）走独立导出：lv_col_begin/lv_col_box/lv_col_circle/lv_col_end、lv_query_clear、lv_query_ray、lv_hit_t/nx/ny/id
//!   导航流场 / 摄像机 / 输入映射（v1.4.0）走独立导出：
//!     lv_nav_build/lv_nav_flow/lv_nav_dir(打包)/lv_nav_dir_x/lv_nav_dir_y/lv_nav_blocked_at/lv_nav_dist_at/lv_nav_stats/lv_nav_focus_x/lv_nav_focus_y/lv_nav_dump_grid/lv_nav_dump_flow
//!     lv_cam_configure/lv_cam_snap/lv_cam_reset/lv_cam_shake/lv_cam_punch/lv_cam_step/lv_cam_stats
//!     lv_input_bind/lv_input_unbind/lv_input_key_down/lv_input_key_up/lv_input_clear/lv_input_end_frame/lv_input_down/lv_input_pressed/lv_input_released/lv_input_clear_bindings/lv_input_stick/lv_stick_x/lv_stick_y/lv_stick_len/lv_input_stats
//!   补间动画 / 碰撞求解 / A* 寻路（v1.5.0）走独立导出：
//!     lv_anim_ease/lv_anim_start/lv_anim_tick/lv_anim_value/lv_anim_progress/lv_anim_done/lv_anim_cancel/lv_anim_cancel_group/lv_anim_cancel_all/lv_anim_active/lv_anim_dump/lv_anim_stats
//!     lv_phys_move/lv_phys_overlap/lv_phys_stats
//!     lv_nav_find_path/lv_nav_path_stats
//!     lv_noise_value/lv_noise_perlin/lv_noise_fbm/lv_noise_ridged/lv_noise_billow/lv_noise_worley/lv_noise_stats
//!     lv_steer_add/lv_steer_remove/lv_steer_clear/lv_steer_count/lv_steer_set_target/lv_steer_set_flags/lv_steer_set_params/lv_steer_seed/lv_steer_step/lv_steer_x/lv_steer_y/lv_steer_vx/lv_steer_vy/lv_steer_agent/lv_steer_dump/lv_steer_stats
//!     lv_fsm_create/lv_fsm_destroy/lv_fsm_clear/lv_fsm_add_state/lv_fsm_add_transition/lv_fsm_add_var/lv_fsm_set_var/lv_fsm_get_var/lv_fsm_set_state/lv_fsm_fire/lv_fsm_tick/lv_fsm_current/lv_fsm_state_time/lv_fsm_state_count/lv_fsm_machine/lv_fsm_dump/lv_fsm_stats
//!   lv_call 追加 op：21 animStats / 22 physStats / 23 pathStats
//!   字符串输入经 INBUF（lv_in_ptr 写入 UTF-8）：前 len 字节读取；lv_input_bind 为 action[0..alen] + code[alen..alen+clen]

use crate::engine::Engine;
use crate::VERSION;
use std::sync::Mutex;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
static OUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// v1.6.1 零 JSON 快路径的数值出参缓冲：[dt, rawDt, rawMs, fps, drs]
static TICKF: Mutex<[f64; 5]> = Mutex::new([0.0; 5]);
/// [x, y, ox, oy, trauma, punch, zoom, steps]
static CAMF: Mutex<[f64; 8]> = Mutex::new([0.0; 8]);

fn with_engine<R>(default: R, f: impl FnOnce(&mut Engine) -> R) -> R {
    match ENGINE.lock() {
        Ok(mut g) => {
            let e = g.get_or_insert_with(Engine::new);
            f(e)
        }
        Err(_) => default,
    }
}

fn set_out(s: String) -> i32 {
    // v1.6.1：复用 OUT 缓冲容量（clear + extend_from_slice），避免每帧换新 Vec
    let mut b = s.into_bytes();
    let len = b.len() as i32;
    if let Ok(mut o) = OUT.lock() {
        o.clear();
        o.extend_from_slice(&b);
    }
    b = Vec::new();
    let _ = b;
    len
}

#[no_mangle]
pub extern "C" fn lv_out_ptr() -> *const u8 {
    match OUT.lock() {
        Ok(o) => o.as_ptr(),
        Err(_) => std::ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn lv_out_len() -> i32 {
    match OUT.lock() {
        Ok(o) => o.len() as i32,
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "C" fn lv_version() -> i32 {
    crate::version_code()
}

#[no_mangle]
pub extern "C" fn lv_call(op: i32, a: f64, b: f64, c: f64, d: f64, e: f64) -> i32 {
    match op {
        0 => {
            with_engine((), |en| en.init());
            0
        }
        1 => {
            with_engine((), |en| en.resync(a));
            0
        }
        2 => {
            with_engine((), |en| en.set_running(a != 0.0));
            0
        }
        3 => {
            if with_engine(false, |en| en.set_scene(a as i32, b != 0.0)) {
                1
            } else {
                0
            }
        }
        4 => {
            if with_engine(false, |en| en.set_drs_enabled(a != 0.0)) {
                1
            } else {
                0
            }
        }
        5 => {
            if with_engine(false, |en| en.drs_reset()) {
                1
            } else {
                0
            }
        }
        6 => {
            let s = with_engine(String::new(), |en| en.tick_json(a, b as i32, c, d, e));
            set_out(s)
        }
        7 => {
            let s = with_engine(String::from("{}"), |en| en.drs_stats_json());
            set_out(s)
        }
        8 => {
            let s = with_engine(String::from("{}"), |en| en.pacing_json());
            set_out(s)
        }
        9 => {
            let s = with_engine(String::from("{}"), |en| en.profiler_json());
            set_out(s)
        }
        10 => {
            let s = with_engine(String::from("{}"), |en| en.overlay_json());
            set_out(s)
        }
        11 => {
            let s = with_engine(String::from("[]"), |en| en.selftest_json());
            set_out(s)
        }
        12 => {
            let s = with_engine(String::from("{}"), |en| en.info_json());
            set_out(s)
        }
        13 => set_out(VERSION.to_string()),
        14 => {
            with_engine((), |en| en.rng_seed(a));
            0
        }
        15 => with_engine(0, |en| (en.rng_next() * 2147483648.0) as i32),
        16 => {
            let s = with_engine(String::from("{}"), |en| en.rng_stats_json());
            set_out(s)
        }
        17 => {
            let s = with_engine(String::from("{}"), |en| en.query_stats_json());
            set_out(s)
        }
        18 => {
            let s = with_engine(String::from("{}"), |en| en.nav_stats_json());
            set_out(s)
        }
        19 => {
            let s = with_engine(String::from("{}"), |en| en.cam_stats_json());
            set_out(s)
        }
        20 => {
            let s = with_engine(String::from("{}"), |en| en.input_stats_json());
            set_out(s)
        }
        21 => {
            let s = with_engine(String::from("{}"), |en| en.anim_stats_json());
            set_out(s)
        }
        22 => {
            let s = with_engine(String::from("{}"), |en| en.phys_stats_json());
            set_out(s)
        }
        23 => {
            let s = with_engine(String::from("{}"), |en| en.nav_path_stats_json());
            set_out(s)
        }
        _ => 0,
    }
}
// ---------------------------------------------------------------------------------------------
// JS → Rust 字节输入 + 分段 CRC32（v1.3.7 存档校验）：
//   lv_in_ptr() / lv_in_cap()   引擎内 64 KiB 输入缓冲区地址与容量（JS 用 Uint8Array 写入 UTF-8 字节）
//   lv_crc_begin()              重置累计器
//   lv_crc_update(len)          把缓冲区前 len 字节喂入累计器，返回实际消费字节数
//   lv_crc_end()                返回 CRC32（按 i32 位模式，JS 侧 >>> 0 还原为 u32）
// ---------------------------------------------------------------------------------------------

const INBUF_CAP: usize = 65536;
static mut INBUF: [u8; INBUF_CAP] = [0u8; INBUF_CAP];
static mut CRC_ACC: Option<crate::hash::Crc32Acc> = None;

#[no_mangle]
pub extern "C" fn lv_in_ptr() -> *mut u8 {
    std::ptr::addr_of_mut!(INBUF) as *mut u8
}

#[no_mangle]
pub extern "C" fn lv_in_cap() -> i32 {
    INBUF_CAP as i32
}

#[no_mangle]
pub extern "C" fn lv_crc_begin() {
    unsafe {
        CRC_ACC = Some(crate::hash::Crc32Acc::new());
    }
}

#[no_mangle]
pub extern "C" fn lv_crc_update(len: i32) -> i32 {
    let n = if len <= 0 {
        0
    } else if len as usize > INBUF_CAP {
        INBUF_CAP
    } else {
        len as usize
    };
    unsafe {
        let p = std::ptr::addr_of!(INBUF) as *const u8;
        let bytes = std::slice::from_raw_parts(p, n);
        let mut acc = match CRC_ACC {
            Some(a) => a,
            None => crate::hash::Crc32Acc::new(),
        };
        acc.update(bytes);
        CRC_ACC = Some(acc);
    }
    n as i32
}

#[no_mangle]
pub extern "C" fn lv_crc_end() -> i32 {
    unsafe {
        match CRC_ACC {
            Some(a) => a.finish() as i32,
            None => 0,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 碰撞查询（v1.3.8）：静态碰撞体世界登记 + 精确线段 / 射线查询
//   lv_col_begin(cell, maxPad, w, h)                     开始登记（重置注册表与均匀网格）
//   lv_col_box(kind, id, x0, y0, x1, y1) -> i32          登记矩形（kind 0=墙 / 1=矩形道具）
//   lv_col_circle(id, cx, cy, r) -> i32                  登记圆（kind 2）
//   lv_col_end() -> i32                                  结束登记，返回碰撞体数量
//   lv_query_clear(x0, y0, x1, y1, pad, flags) -> i32    线段通道：1 畅通 / 0 被阻挡（flags bit0=跳墙）
//   lv_query_ray(x0, y0, dx, dy, range, flags) -> i32    射线：1 命中 / 0 未命中（结果存 last_hit）
//   lv_hit_t()/lv_hit_nx()/lv_hit_ny()/lv_hit_id()       最近一次射线命中的距离 / 法线 / id
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn lv_col_begin(cell: f64, max_pad: f64, w: f64, h: f64) -> i32 {
    with_engine(0, |en| {
        en.col_begin(cell, max_pad, w, h);
        1
    })
}

#[no_mangle]
pub extern "C" fn lv_col_box(kind: i32, id: i32, x0: f64, y0: f64, x1: f64, y1: f64) -> i32 {
    with_engine(0, |en| en.col_add_box(kind as u8, id, x0, y0, x1, y1))
}

#[no_mangle]
pub extern "C" fn lv_col_circle(id: i32, cx: f64, cy: f64, r: f64) -> i32 {
    with_engine(0, |en| en.col_add_circle(id, cx, cy, r))
}

#[no_mangle]
pub extern "C" fn lv_col_end() -> i32 {
    with_engine(0, |en| en.col_end())
}

#[no_mangle]
pub extern "C" fn lv_query_clear(x0: f64, y0: f64, x1: f64, y1: f64, pad: f64, flags: i32) -> i32 {
    with_engine(0, |en| if en.query_clear(x0, y0, x1, y1, pad, flags) { 1 } else { 0 })
}

#[no_mangle]
pub extern "C" fn lv_query_ray(x0: f64, y0: f64, dx: f64, dy: f64, range: f64, flags: i32) -> i32 {
    with_engine(0, |en| if en.query_ray(x0, y0, dx, dy, range, flags) { 1 } else { 0 })
}

#[no_mangle]
pub extern "C" fn lv_hit_t() -> f64 {
    with_engine(0.0, |en| en.hit_t())
}

#[no_mangle]
pub extern "C" fn lv_hit_nx() -> f64 {
    with_engine(0.0, |en| en.hit_nx())
}

#[no_mangle]
pub extern "C" fn lv_hit_ny() -> f64 {
    with_engine(0.0, |en| en.hit_ny())
}

#[no_mangle]
pub extern "C" fn lv_hit_id() -> i32 {
    with_engine(-1, |en| en.hit_id())
}

// ---------------------------------------------------------------------------------------------
// 导航流场（v1.4.0）：lv_nav_build / lv_nav_flow / lv_nav_dir（返回打包方向 i32：高 16 位 x、低 16 位 y，
//   各为 round(v*32767) 的二进制补码；JS 侧 (v>>16)/32767 与 ((v<<16)>>16)/32767 还原）/
//   lv_nav_dir_x / lv_nav_dir_y（精确值）/ lv_nav_blocked_at / lv_nav_dist_at / lv_nav_stats / lv_nav_dump_grid / lv_nav_dump_flow
// ---------------------------------------------------------------------------------------------

static mut LAST_DIR: (f64, f64) = (0.0, 0.0);

fn pack_dir(x: f64, y: f64) -> i32 {
    let q = |v: f64| -> i32 {
        let v = if v.is_finite() { v } else { 0.0 };
        (v * 32767.0).round().clamp(-32767.0, 32767.0) as i32
    };
    let rx = q(x);
    let ry = q(y);
    ((rx & 0xFFFF) << 16) | (ry & 0xFFFF)
}

/// 读取 INBUF[0..len] 的 UTF-8 字符串（越界自动截断）
fn in_str(len: i32) -> String {
    let cap = INBUF_CAP as usize;
    let n = if len <= 0 { 0 } else { (len as usize).min(cap) };
    if n == 0 {
        return String::new();
    }
    unsafe {
        let p = std::ptr::addr_of!(INBUF) as *const u8;
        let bytes = std::slice::from_raw_parts(p, n);
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// 读取 INBUF[off..off+len]（字节偏移，越界自动截断）
fn in_str_at(off: i32, len: i32) -> String {
    let cap = INBUF_CAP as usize;
    let o = if off <= 0 { 0 } else { off as usize };
    if o >= cap || len <= 0 {
        return String::new();
    }
    let end = (o + len as usize).min(cap);
    unsafe {
        let p = (std::ptr::addr_of!(INBUF) as *const u8).add(o);
        let bytes = std::slice::from_raw_parts(p, end - o);
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[no_mangle]
pub extern "C" fn lv_nav_build(cell: f64, pad: f64, w: f64, h: f64) -> i32 {
    with_engine(-1, |en| en.nav_build(cell, pad, w, h))
}

#[no_mangle]
pub extern "C" fn lv_nav_flow(tx: f64, ty: f64, max_d: i32) -> i32 {
    with_engine(0, |en| en.nav_flow(tx, ty, max_d))
}

#[no_mangle]
pub extern "C" fn lv_nav_dir(x: f64, y: f64) -> i32 {
    with_engine(0, |en| {
        let (dx, dy) = en.nav_dir(x, y);
        unsafe {
            LAST_DIR = (dx, dy);
        }
        pack_dir(dx, dy)
    })
}

#[no_mangle]
pub extern "C" fn lv_nav_dir_x() -> f64 {
    unsafe { LAST_DIR.0 }
}

#[no_mangle]
pub extern "C" fn lv_nav_dir_y() -> f64 {
    unsafe { LAST_DIR.1 }
}

#[no_mangle]
pub extern "C" fn lv_nav_blocked_at(cx: i32, cy: i32) -> i32 {
    with_engine(1, |en| en.nav.blocked_at(cx, cy))
}

#[no_mangle]
pub extern "C" fn lv_nav_dist_at(cx: i32, cy: i32) -> i32 {
    with_engine(-1, |en| en.nav.dist_at(cx, cy))
}

#[no_mangle]
pub extern "C" fn lv_nav_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.nav_stats_json());
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_nav_focus_x() -> f64 {
    with_engine(crate::nav::FOCUS_NONE, |en| en.nav_focus_x())
}

#[no_mangle]
pub extern "C" fn lv_nav_focus_y() -> f64 {
    with_engine(crate::nav::FOCUS_NONE, |en| en.nav_focus_y())
}

#[no_mangle]
pub extern "C" fn lv_nav_dump_grid() -> i32 {
    let s = with_engine(String::new(), |en| en.nav_dump_grid());
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_nav_dump_flow() -> i32 {
    let s = with_engine(String::new(), |en| en.nav_dump_flow());
    set_out(s)
}

// ---------------------------------------------------------------------------------------------
// 摄像机（v1.4.0）：lv_cam_configure / lv_cam_snap / lv_cam_reset / lv_cam_shake / lv_cam_punch / lv_cam_step / lv_cam_stats
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn lv_cam_configure(vw: f64, vh: f64, w: f64, h: f64) -> i32 {
    with_engine(0, |en| en.cam_configure(vw, vh, w, h))
}

#[no_mangle]
pub extern "C" fn lv_cam_snap(x: f64, y: f64) {
    with_engine((), |en| en.cam_snap(x, y));
}

#[no_mangle]
pub extern "C" fn lv_cam_reset() {
    with_engine((), |en| en.cam_reset());
}

#[no_mangle]
pub extern "C" fn lv_cam_shake(v: f64) {
    with_engine((), |en| en.cam_shake(v));
}

#[no_mangle]
pub extern "C" fn lv_cam_punch(v: f64) {
    with_engine((), |en| en.cam_punch(v));
}

#[no_mangle]
pub extern "C" fn lv_cam_step(dt: f64, tx: f64, ty: f64) -> i32 {
    let s = with_engine(String::from("{}"), |en| en.cam_step_json(dt, tx, ty));
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_cam_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.cam_stats_json());
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_cam_zoom() -> f64 {
    with_engine(1.0, |en| en.cam_zoom())
}

// ---------------------------------------------------------------------------------------------
// 输入映射（v1.4.0）：动作 / 键码字符串经 INBUF 传入（UTF-8 字节长度）
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn lv_input_bind(alen: i32, clen: i32, append: i32) -> i32 {
    let action = in_str_at(0, alen);
    let code = in_str_at(alen, clen);
    with_engine(-1, |en| en.input_bind(&action, &code, append != 0))
}

#[no_mangle]
pub extern "C" fn lv_input_unbind(alen: i32) -> i32 {
    let action = in_str(alen);
    with_engine(0, |en| en.input_unbind_action(&action))
}

#[no_mangle]
pub extern "C" fn lv_input_key_down(len: i32) -> i32 {
    let code = in_str(len);
    with_engine(-1, |en| en.input_key_down(&code))
}

#[no_mangle]
pub extern "C" fn lv_input_key_up(len: i32) -> i32 {
    let code = in_str(len);
    with_engine(0, |en| en.input_key_up(&code))
}

#[no_mangle]
pub extern "C" fn lv_input_clear() {
    with_engine((), |en| en.input_clear());
}

#[no_mangle]
pub extern "C" fn lv_input_end_frame() {
    with_engine((), |en| en.input_end_frame());
}

#[no_mangle]
pub extern "C" fn lv_input_down(len: i32) -> i32 {
    let action = in_str(len);
    with_engine(0, |en| if en.input_down(&action) { 1 } else { 0 })
}

#[no_mangle]
pub extern "C" fn lv_input_pressed(len: i32) -> i32 {
    let action = in_str(len);
    with_engine(0, |en| if en.input_pressed(&action) { 1 } else { 0 })
}

#[no_mangle]
pub extern "C" fn lv_input_released(len: i32) -> i32 {
    let action = in_str(len);
    with_engine(0, |en| if en.input_released(&action) { 1 } else { 0 })
}

#[no_mangle]
pub extern "C" fn lv_input_clear_bindings() {
    with_engine((), |en| en.input_clear_bindings());
}

#[no_mangle]
pub extern "C" fn lv_input_stick(x: f64, y: f64, dz: f64, curve: f64) -> i32 {
    with_engine(0, |en| {
        en.input_stick(x, y, dz, curve);
        1
    })
}

#[no_mangle]
pub extern "C" fn lv_stick_x() -> f64 {
    with_engine(0.0, |en| en.input.stick.x)
}

#[no_mangle]
pub extern "C" fn lv_stick_y() -> f64 {
    with_engine(0.0, |en| en.input.stick.y)
}

#[no_mangle]
pub extern "C" fn lv_stick_len() -> f64 {
    with_engine(0.0, |en| en.input.stick.len)
}

#[no_mangle]
pub extern "C" fn lv_input_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.input_stats_json());
    set_out(s)
}

// ————————————————————————— v1.5.0：补间动画（anim.rs） —————————————————————————

#[no_mangle]
pub extern "C" fn lv_anim_ease(ease_id: i32, t: f64) -> f64 {
    with_engine(0.0, |en| en.anim_ease(ease_id, t))
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn lv_anim_start(from: f64, to: f64, dur: f64, ease_id: i32, delay: f64, yoyo: i32, loops: i32, group: i32) -> i32 {
    with_engine(-1, |en| en.anim_start(from, to, dur, ease_id, delay, yoyo != 0, loops, group))
}

#[no_mangle]
pub extern "C" fn lv_anim_tick(dt: f64) -> i32 {
    with_engine(0, |en| en.anim_tick(dt))
}

#[no_mangle]
pub extern "C" fn lv_anim_value(id: i32) -> f64 {
    with_engine(f64::NAN, |en| en.anim_value(id))
}

#[no_mangle]
pub extern "C" fn lv_anim_progress(id: i32) -> f64 {
    with_engine(f64::NAN, |en| en.anim_progress(id))
}

#[no_mangle]
pub extern "C" fn lv_anim_done(id: i32) -> i32 {
    with_engine(-1, |en| en.anim_done(id))
}

#[no_mangle]
pub extern "C" fn lv_anim_cancel(id: i32) -> i32 {
    with_engine(0, |en| en.anim_cancel(id))
}

#[no_mangle]
pub extern "C" fn lv_anim_cancel_group(group: i32) -> i32 {
    with_engine(0, |en| en.anim_cancel_group(group))
}

#[no_mangle]
pub extern "C" fn lv_anim_cancel_all() -> i32 {
    with_engine(0, |en| en.anim_cancel_all())
}

#[no_mangle]
pub extern "C" fn lv_anim_active() -> i32 {
    with_engine(0, |en| en.anim_active())
}

#[no_mangle]
pub extern "C" fn lv_anim_dump() -> i32 {
    let s = with_engine(String::from("{\"tweens\":[]}"), |en| en.anim_dump_json());
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_anim_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.anim_stats_json());
    set_out(s)
}

// ————————————————————————— v1.5.0：运动学碰撞求解（physics.rs） —————————————————————————

/// 返回 1 = 有效解（JSON 在 OUT）/ 0 = 参数非法或碰撞世界未装载
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn lv_phys_move(x: f64, y: f64, r: f64, dx: f64, dy: f64, max_step: f64, w: f64, h: f64, margin: f64) -> i32 {
    let (ok, s) = with_engine((0, String::from("{\"ok\":0,\"x\":0,\"y\":0,\"hit\":false,\"pushes\":0,\"steps\":0,\"dist\":0}")), |en| {
        let js = en.phys_move_json(x, y, r, dx, dy, max_step, w, h, margin);
        let ok = if js.starts_with("{\"ok\":1") { 1 } else { 0 };
        (ok, js)
    });
    set_out(s);
    ok
}

/// 返回 1 = 有穿透（JSON 在 OUT）/ 0 = 无穿透或非法输入
#[no_mangle]
pub extern "C" fn lv_phys_overlap(x: f64, y: f64, r: f64) -> i32 {
    let (hit, s) = with_engine((0, String::from("{\"hit\":false}")), |en| {
        let js = en.phys_overlap_json(x, y, r);
        let hit = if js.starts_with("{\"hit\":true") { 1 } else { 0 };
        (hit, js)
    });
    set_out(s);
    hit
}

#[no_mangle]
pub extern "C" fn lv_phys_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.phys_stats_json());
    set_out(s)
}

// ————————————————————————— v1.5.0：A* 网格寻路（nav.rs） —————————————————————————

/// 返回 1 = 找到路径（JSON 在 OUT）/ 0 = 失败（JSON 里 reason 说明原因）；max_expand<=0 用默认 120000（覆盖 440×320 合图网格的最长可达路径）
#[no_mangle]
pub extern "C" fn lv_nav_find_path(x0: f64, y0: f64, x1: f64, y1: f64, max_expand: i32) -> i32 {
    let (ok, s) = with_engine((0, String::from("{\"ok\":0,\"reason\":\"not_ready\",\"len\":0,\"rawLen\":0,\"steps\":0,\"expanded\":0,\"waypoints\":[]}")), |en| {
        let js = en.nav_find_path_json(x0, y0, x1, y1, max_expand);
        let ok = if js.starts_with("{\"ok\":1") { 1 } else { 0 };
        (ok, js)
    });
    set_out(s);
    ok
}

#[no_mangle]
pub extern "C" fn lv_nav_path_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.nav_path_stats_json());
    set_out(s)
}

// ————————————————————————— v1.6.0：程序化噪声（noise.rs） —————————————————————————

#[no_mangle]
pub extern "C" fn lv_noise_value(x: f64, y: f64, seed: i32) -> f64 {
    with_engine(0.0, |en| en.noise_value(x, y, seed))
}

#[no_mangle]
pub extern "C" fn lv_noise_perlin(x: f64, y: f64, seed: i32) -> f64 {
    with_engine(0.0, |en| en.noise_perlin(x, y, seed))
}

#[no_mangle]
pub extern "C" fn lv_noise_fbm(x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
    with_engine(0.0, |en| en.noise_fbm(x, y, seed, octaves, lacunarity, gain))
}

#[no_mangle]
pub extern "C" fn lv_noise_ridged(x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
    with_engine(0.0, |en| en.noise_ridged(x, y, seed, octaves, lacunarity, gain))
}

#[no_mangle]
pub extern "C" fn lv_noise_billow(x: f64, y: f64, seed: i32, octaves: i32, lacunarity: f64, gain: f64) -> f64 {
    with_engine(0.0, |en| en.noise_billow(x, y, seed, octaves, lacunarity, gain))
}

#[no_mangle]
pub extern "C" fn lv_noise_worley(x: f64, y: f64, seed: i32) -> f64 {
    with_engine(0.0, |en| en.noise_worley(x, y, seed))
}

#[no_mangle]
pub extern "C" fn lv_noise_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.noise_stats_json());
    set_out(s)
}

// ————————————————————————— v1.6.0：转向与群集（steer.rs） —————————————————————————

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn lv_steer_add(x: f64, y: f64, vx: f64, vy: f64, max_speed: f64, max_force: f64, group: i32) -> i32 {
    with_engine(-1, |en| en.steer_add(x, y, vx, vy, max_speed, max_force, group))
}

#[no_mangle]
pub extern "C" fn lv_steer_remove(id: i32) -> i32 {
    with_engine(0, |en| en.steer_remove(id))
}

#[no_mangle]
pub extern "C" fn lv_steer_clear() -> i32 {
    with_engine(0, |en| en.steer_clear())
}

#[no_mangle]
pub extern "C" fn lv_steer_count() -> i32 {
    with_engine(0, |en| en.steer_count())
}

#[no_mangle]
pub extern "C" fn lv_steer_set_target(id: i32, tx: f64, ty: f64) -> i32 {
    with_engine(0, |en| en.steer_set_target(id, tx, ty))
}

#[no_mangle]
pub extern "C" fn lv_steer_set_flags(id: i32, flags: i32) -> i32 {
    with_engine(0, |en| en.steer_set_flags(id, flags as u32))
}

#[no_mangle]
pub extern "C" fn lv_steer_set_params(id: i32, radius: f64, arrive_slow: f64, avoid_look: f64) -> i32 {
    with_engine(0, |en| en.steer_set_params(id, radius, arrive_slow, avoid_look))
}

#[no_mangle]
pub extern "C" fn lv_steer_seed(s: f64) -> i32 {
    with_engine(0, |en| en.steer_seed(s))
}

#[no_mangle]
pub extern "C" fn lv_steer_step(dt: f64) -> i32 {
    with_engine(-1, |en| en.steer_step(dt))
}

#[no_mangle]
pub extern "C" fn lv_steer_x(id: i32) -> f64 {
    with_engine(f64::NAN, |en| en.steer_x(id))
}

#[no_mangle]
pub extern "C" fn lv_steer_y(id: i32) -> f64 {
    with_engine(f64::NAN, |en| en.steer_y(id))
}

#[no_mangle]
pub extern "C" fn lv_steer_vx(id: i32) -> f64 {
    with_engine(f64::NAN, |en| en.steer_vx(id))
}

#[no_mangle]
pub extern "C" fn lv_steer_vy(id: i32) -> f64 {
    with_engine(f64::NAN, |en| en.steer_vy(id))
}

#[no_mangle]
pub extern "C" fn lv_steer_agent(id: i32) -> i32 {
    let s = with_engine(String::from("{}"), |en| en.steer_agent_json(id));
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_steer_dump() -> i32 {
    let s = with_engine(String::from("{\"agents\":[]}"), |en| en.steer_dump_json());
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_steer_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.steer_stats_json());
    set_out(s)
}

// ————————————————————————— v1.6.0：有限状态机（fsm.rs） —————————————————————————

#[no_mangle]
pub extern "C" fn lv_fsm_create() -> i32 {
    with_engine(-1, |en| en.fsm_create())
}

#[no_mangle]
pub extern "C" fn lv_fsm_destroy(mid: i32) -> i32 {
    with_engine(0, |en| en.fsm_destroy(mid))
}

#[no_mangle]
pub extern "C" fn lv_fsm_clear(mid: i32) -> i32 {
    with_engine(0, |en| en.fsm_clear(mid))
}

#[no_mangle]
pub extern "C" fn lv_fsm_add_state(mid: i32, timeout: f64) -> i32 {
    with_engine(-1, |en| en.fsm_add_state(mid, timeout))
}

#[no_mangle]
pub extern "C" fn lv_fsm_add_transition(mid: i32, from: i32, to: i32, event: i32, var: i32, op: i32, threshold: f64) -> i32 {
    with_engine(-1, |en| en.fsm_add_transition(mid, from, to, event, var, op, threshold))
}

#[no_mangle]
pub extern "C" fn lv_fsm_add_var(mid: i32, init: f64) -> i32 {
    with_engine(-1, |en| en.fsm_add_var(mid, init))
}

#[no_mangle]
pub extern "C" fn lv_fsm_set_var(mid: i32, vid: i32, val: f64) -> i32 {
    with_engine(0, |en| en.fsm_set_var(mid, vid, val))
}

#[no_mangle]
pub extern "C" fn lv_fsm_get_var(mid: i32, vid: i32) -> f64 {
    with_engine(f64::NAN, |en| en.fsm_get_var(mid, vid))
}

#[no_mangle]
pub extern "C" fn lv_fsm_set_state(mid: i32, sid: i32) -> i32 {
    with_engine(-1, |en| en.fsm_set_state(mid, sid))
}

#[no_mangle]
pub extern "C" fn lv_fsm_fire(mid: i32, event: i32) -> i32 {
    with_engine(-1, |en| en.fsm_fire(mid, event))
}

#[no_mangle]
pub extern "C" fn lv_fsm_tick(mid: i32, dt: f64) -> i32 {
    with_engine(-1, |en| en.fsm_tick(mid, dt))
}

#[no_mangle]
pub extern "C" fn lv_fsm_current(mid: i32) -> i32 {
    with_engine(-1, |en| en.fsm_current(mid))
}

#[no_mangle]
pub extern "C" fn lv_fsm_state_time(mid: i32) -> f64 {
    with_engine(f64::NAN, |en| en.fsm_state_time(mid))
}

#[no_mangle]
pub extern "C" fn lv_fsm_state_count(mid: i32) -> i32 {
    with_engine(-1, |en| en.fsm_state_count(mid))
}

#[no_mangle]
pub extern "C" fn lv_fsm_machine(mid: i32) -> i32 {
    let s = with_engine(String::from("{}"), |en| en.fsm_machine_json(mid));
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_fsm_dump() -> i32 {
    let s = with_engine(String::from("{\"machines\":[]}"), |en| en.fsm_dump_json());
    set_out(s)
}

#[no_mangle]
pub extern "C" fn lv_fsm_stats() -> i32 {
    let s = with_engine(String::from("{}"), |en| en.fsm_stats_json());
    set_out(s)
}

// ---------------------------------------------------------------------------------------------
// v1.6.1 性能快路径（零 JSON 每帧通道）：
//   lv_tick_fast(now, cap, u, r, p) -> i32 打包：bit0 resized / bit1 skipped / bit2 active / bits4..19 steps
//   lv_tick_field(i) -> f64   (0 dt / 1 rawDt / 2 rawMs / 3 fps / 4 drs)
//   lv_cam_step_fast(dt, tx, ty) -> i32 (1 成功 / 0 引擎不可用)
//   lv_cam_field(i) -> f64    (0 x / 1 y / 2 ox / 3 oy / 4 trauma / 5 punch / 6 zoom / 7 steps)
//   lv_input_down_idx / lv_input_pressed_idx / lv_input_released_idx(idx) -> i32 0/1
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn lv_tick_fast(now: f64, cap: f64, u: f64, r: f64, p: f64) -> i32 {
    with_engine(0, |en| {
        let o = en.tick(now, cap as i32, u, r, p);
        if let Ok(mut t) = TICKF.lock() {
            t[0] = o.dt;
            t[1] = o.raw_dt;
            t[2] = o.raw_ms;
            t[3] = o.fps;
            t[4] = o.drs;
        }
        let mut packed: i32 = (o.steps.clamp(0, 0xFFFF)) << 4;
        if o.resized {
            packed |= 1;
        }
        if o.skipped {
            packed |= 2;
        }
        if o.active {
            packed |= 4;
        }
        packed |= 0x4000_0000; // 成功标记位（引擎锁失败时默认返回 0，宿主据此判定异常）
        packed
    })
}

#[no_mangle]
pub extern "C" fn lv_tick_field(i: i32) -> f64 {
    match TICKF.lock() {
        Ok(t) => {
            let i = i as usize;
            if i < 5 { t[i] } else { 0.0 }
        }
        Err(_) => 0.0,
    }
}

#[no_mangle]
pub extern "C" fn lv_cam_step_fast(dt: f64, tx: f64, ty: f64) -> i32 {
    with_engine(0, |en| {
        let (st, steps) = en.cam_step_raw(dt, tx, ty);
        if let Ok(mut c) = CAMF.lock() {
            c[0] = st.x;
            c[1] = st.y;
            c[2] = st.ox;
            c[3] = st.oy;
            c[4] = st.trauma;
            c[5] = st.punch;
            c[6] = st.zoom;
            c[7] = steps as f64;
        }
        1
    })
}

#[no_mangle]
pub extern "C" fn lv_cam_field(i: i32) -> f64 {
    match CAMF.lock() {
        Ok(c) => {
            let i = i as usize;
            if i < 8 { c[i] } else { 0.0 }
        }
        Err(_) => 0.0,
    }
}

#[no_mangle]
pub extern "C" fn lv_input_down_idx(idx: i32) -> i32 {
    with_engine(0, |en| if en.input_down_idx(idx) { 1 } else { 0 })
}

#[no_mangle]
pub extern "C" fn lv_input_pressed_idx(idx: i32) -> i32 {
    with_engine(0, |en| if en.input_pressed_idx(idx) { 1 } else { 0 })
}

#[no_mangle]
pub extern "C" fn lv_input_released_idx(idx: i32) -> i32 {
    with_engine(0, |en| if en.input_released_idx(idx) { 1 } else { 0 })
}

// ---------------------------------------------------------------------------------------------
// v1.6.3 单次过桥打包通道（每帧 tick+输入快照 / 摄像机 / 摇杆各 1 次导出调用，APK 走同款 JNI 打包）：
//   lv_tick_pack(now, cap, u, r, p) -> 1(OUT 文本) "steps,dt,rawDt,rawMs,fps,drs,resized,active,skipped,downMask,pressedMask,releasedMask"
//   lv_cam_step_pack(dt, tx, ty) -> 1(OUT 文本) "x,y,ox,oy,trauma,punch,zoom,steps"
//   lv_input_stick_pack(x, y, dz, curve) -> 1(OUT 文本) "x,y,len"
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn lv_tick_pack(now: f64, cap: f64, u: f64, r: f64, p: f64) -> i32 {
    let s = with_engine(String::new(), |en| en.tick_pack(now, cap as i32, u, r, p));
    if s.is_empty() { 0 } else { set_out(s); 1 }
}

#[no_mangle]
pub extern "C" fn lv_cam_step_pack(dt: f64, tx: f64, ty: f64) -> i32 {
    let s = with_engine(String::new(), |en| en.cam_step_pack(dt, tx, ty));
    if s.is_empty() { 0 } else { set_out(s); 1 }
}

#[no_mangle]
pub extern "C" fn lv_input_stick_pack(x: f64, y: f64, dz: f64, curve: f64) -> i32 {
    let s = with_engine(String::new(), |en| {
        let (sx, sy, len) = en.input_stick(x, y, dz, curve);
        format!("{:.6},{:.6},{:.6}", sx, sy, len)
    });
    if s.is_empty() { 0 } else { set_out(s); 1 }
}
