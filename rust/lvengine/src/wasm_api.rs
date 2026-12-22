//! WASM / C ABI 导出（wasm32-unknown-unknown 构建用）：
//! 让宿主与桌面浏览器（Playwright）能用同一份 Rust 内核代码做联调与回归：
//!   lv_call(op, a, b, c, d, e) -> i32   执行操作；字符串结果写入 OUT 缓冲并返回其长度
//!   lv_out_ptr() / lv_out_len()          读取上一次字符串结果（UTF-8）
//! op: 0 init / 1 resync(now) / 2 setRunning(r) / 3 setScene(id, playing) / 4 setDrs(en) / 5 drsReset
//!     6 tick(now, fpsCap, u, r, p) / 7 drsStats / 8 pacing / 9 profiler / 10 overlay / 11 selftest / 12 info / 13 version
//!     14 rngSeed(seed) / 15 rngNext -> i32 = floor(u*2^31) / 16 rngStats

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
        _ => 0,
    }
}