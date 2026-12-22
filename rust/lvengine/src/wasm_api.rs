//! WASM / C ABI 导出（wasm32-unknown-unknown 构建用）：
//! 让宿主与桌面浏览器（Playwright）能用同一份 Rust 内核代码做联调与回归：
//!   lv_call(op, a, b, c, d, e) -> i32   执行操作；字符串结果写入 OUT 缓冲并返回其长度
//!   lv_out_ptr() / lv_out_len()          读取上一次字符串结果（UTF-8）
//! op: 0 init / 1 resync(now) / 2 setRunning(r) / 3 setScene(id, playing) / 4 setDrs(en) / 5 drsReset
//!     6 tick(now, fpsCap, u, r, p) / 7 drsStats / 8 pacing / 9 profiler / 10 overlay / 11 selftest / 12 info / 13 version
//!     14 rngSeed(seed) / 15 rngNext -> i32 = floor(u*2^31) / 16 rngStats / 17 queryStats
//!   碰撞查询（v1.3.8）走独立导出：lv_col_begin/lv_col_box/lv_col_circle/lv_col_end、lv_query_clear、lv_query_ray、lv_hit_t/nx/ny/id

use crate::engine::Engine;
use crate::VERSION;
use std::sync::Mutex;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
static OUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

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
    let b = s.into_bytes();
    let len = b.len() as i32;
    if let Ok(mut o) = OUT.lock() {
        *o = b;
    }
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
