//! Android JNI 导出：Java 类 com.lambvespers.game.LVNativeBridge 的 native 方法。
//! 全部为静态方法；返回 int（0/1 或数值）/ double / String（JSON 文本）。
//! 全局单例引擎实例用 Mutex 保护（WebView 的所有调用都发生在主线程，几乎无竞争）。

use crate::engine::Engine;
use crate::VERSION;
use jni::objects::{JByteArray, JClass, JDoubleArray, JObject, JString};
use jni::JNIEnv;
use jni::sys::{jboolean, jdouble, jint, jobject, jstring};
use std::ptr;
use std::sync::Mutex;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
/// v1.6.1 零 JSON 快路径出参缓冲
static TICKF: Mutex<[f64; 5]> = Mutex::new([0.0; 5]);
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

fn to_jstring(env: &mut JNIEnv, s: String) -> jstring {
    match env.new_string(s) {
        Ok(js) => js.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeVersion<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    to_jstring(&mut env, VERSION.to_string())
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInit<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    with_engine((), |e| e.init());
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeResync<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    now: jdouble,
) {
    with_engine((), |e| e.resync(now));
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSetRunning<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    running: jint,
) {
    with_engine((), |e| e.set_running(running != 0));
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSetScene<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    playing: jint,
) -> jint {
    if with_engine(false, |e| e.set_scene(id, playing != 0)) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSetDrs<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    enabled: jint,
) -> jint {
    if with_engine(false, |e| e.set_drs_enabled(enabled != 0)) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeDrsReset<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    if with_engine(false, |e| e.drs_reset()) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeTick<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    now: jdouble,
    fps_cap: jint,
    pu: jdouble,
    pr: jdouble,
    pp: jdouble,
) -> jstring {
    let s = with_engine(String::new(), |e| e.tick_json(now, fps_cap, pu, pr, pp));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeDrsStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.drs_stats_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativePacing<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.pacing_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeProfiler<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.profiler_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeOverlay<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.overlay_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSelftest<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("[]"), |e| e.selftest_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInfo<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.info_json());
    to_jstring(&mut env, s)
}
#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeRngSeed<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    seed: jdouble,
) {
    with_engine((), |e| e.rng_seed(seed as f64));
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeRngNext<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.rng_next() as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeRngStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.rng_stats_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCrc32<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    text: jni::objects::JString<'local>,
) -> jint {
    match env.get_string(&text) {
        Ok(js) => {
            let s: String = js.into();
            with_engine(0, |e| e.hash32(&s) as jint)
        }
        Err(_) => 0,
    }
}

// ---------------------------------------------------------------------------------------------
// 碰撞查询（v1.3.8）：静态碰撞体世界登记 + 精确线段 / 射线查询（见 query.rs）
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeColBegin<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    cell: jdouble,
    max_pad: jdouble,
    w: jdouble,
    h: jdouble,
) {
    with_engine((), |e| e.col_begin(cell, max_pad, w, h));
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeColAddBox<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    kind: jint,
    id: jint,
    x0: jdouble,
    y0: jdouble,
    x1: jdouble,
    y1: jdouble,
) -> jint {
    with_engine(0, |e| e.col_add_box(kind as u8, id as i32, x0, y0, x1, y1) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeColAddCircle<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    cx: jdouble,
    cy: jdouble,
    r: jdouble,
) -> jint {
    with_engine(0, |e| e.col_add_circle(id as i32, cx, cy, r) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeColEnd<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    with_engine(0, |e| e.col_end() as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeQueryClear<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x0: jdouble,
    y0: jdouble,
    x1: jdouble,
    y1: jdouble,
    pad: jdouble,
    flags: jint,
) -> jint {
    with_engine(0, |e| if e.query_clear(x0, y0, x1, y1, pad, flags as i32) { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeQueryRay<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x0: jdouble,
    y0: jdouble,
    dx: jdouble,
    dy: jdouble,
    range: jdouble,
    flags: jint,
) -> jint {
    with_engine(0, |e| if e.query_ray(x0, y0, dx, dy, range, flags as i32) { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeHitT<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.hit_t() as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeHitNx<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.hit_nx() as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeHitNy<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.hit_ny() as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeHitId<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    with_engine(-1, |e| e.hit_id() as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeQueryStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.query_stats_json());
    to_jstring(&mut env, s)
}

// ---------------------------------------------------------------------------------------------
// 导航流场（v1.4.0，见 nav.rs）
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavBuild<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    cell: jdouble,
    pad: jdouble,
    w: jdouble,
    h: jdouble,
) -> jint {
    with_engine(-1, |e| e.nav_build(cell, pad, w, h) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavFlow<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    tx: jdouble,
    ty: jdouble,
    max_d: jint,
) -> jint {
    with_engine(0, |e| e.nav_flow(tx, ty, max_d as i32) as jint)
}

/// 方向查询：返回打包 i32（高 16 位 = round(x·32767)，低 16 位 = round(y·32767)，二进制补码）
fn pack_dir_jni(x: f64, y: f64) -> jint {
    let q = |v: f64| -> i32 {
        let v = if v.is_finite() { v } else { 0.0 };
        (v * 32767.0).round().clamp(-32767.0, 32767.0) as i32
    };
    let rx = q(x);
    let ry = q(y);
    (((rx & 0xFFFF) << 16) | (ry & 0xFFFF)) as jint
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavDir<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
) -> jint {
    with_engine(0, |e| {
        let (dx, dy) = e.nav_dir(x, y);
        pack_dir_jni(dx, dy)
    })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavDirX<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.nav.last_dir().0 as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavDirY<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.nav.last_dir().1 as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavBlockedAt<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    cx: jint,
    cy: jint,
) -> jint {
    with_engine(1, |e| e.nav.blocked_at(cx, cy) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavDistAt<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    cx: jint,
    cy: jint,
) -> jint {
    with_engine(-1, |e| e.nav.dist_at(cx, cy) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.nav_stats_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavFocusX<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(crate::nav::FOCUS_NONE, |e| e.nav_focus_x() as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavFocusY<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(crate::nav::FOCUS_NONE, |e| e.nav_focus_y() as jdouble)
}

// ---------------------------------------------------------------------------------------------
// 摄像机（v1.4.0，见 camera.rs）
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamConfigure<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    vw: jdouble,
    vh: jdouble,
    w: jdouble,
    h: jdouble,
) -> jint {
    with_engine(0, |e| e.cam_configure(vw, vh, w, h) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamSnap<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
) {
    with_engine((), |e| e.cam_snap(x, y));
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamReset<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    with_engine((), |e| e.cam_reset());
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamShake<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    v: jdouble,
) {
    with_engine((), |e| e.cam_shake(v));
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamPunch<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    v: jdouble,
) {
    with_engine((), |e| e.cam_punch(v));
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamStep<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    dt: jdouble,
    tx: jdouble,
    ty: jdouble,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.cam_step_json(dt, tx, ty));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.cam_stats_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamZoom<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(1.0, |e| e.cam_zoom() as jdouble)
}

// ---------------------------------------------------------------------------------------------
// 输入映射（v1.4.0，见 input.rs）
// ---------------------------------------------------------------------------------------------

fn jstr_of(env: &mut JNIEnv, s: &jni::objects::JString) -> String {
    match env.get_string(s) {
        Ok(js) => js.into(),
        Err(_) => String::new(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputBind<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    action: jni::objects::JString<'local>,
    code: jni::objects::JString<'local>,
    append: jint,
) -> jint {
    let a = jstr_of(&mut env, &action);
    let c = jstr_of(&mut env, &code);
    with_engine(-1, |e| e.input_bind(&a, &c, append != 0) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputUnbind<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    action: jni::objects::JString<'local>,
) -> jint {
    let a = jstr_of(&mut env, &action);
    with_engine(0, |e| e.input_unbind_action(&a) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputKeyDown<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    code: jni::objects::JString<'local>,
) -> jint {
    let c = jstr_of(&mut env, &code);
    with_engine(-1, |e| e.input_key_down(&c) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputKeyUp<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    code: jni::objects::JString<'local>,
) -> jint {
    let c = jstr_of(&mut env, &code);
    with_engine(0, |e| e.input_key_up(&c) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputClear<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    with_engine((), |e| e.input_clear());
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputEndFrame<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    with_engine((), |e| e.input_end_frame());
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputDown<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    action: jni::objects::JString<'local>,
) -> jint {
    let a = jstr_of(&mut env, &action);
    with_engine(0, |e| if e.input_down(&a) { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputPressed<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    action: jni::objects::JString<'local>,
) -> jint {
    let a = jstr_of(&mut env, &action);
    with_engine(0, |e| if e.input_pressed(&a) { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputReleased<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    action: jni::objects::JString<'local>,
) -> jint {
    let a = jstr_of(&mut env, &action);
    with_engine(0, |e| if e.input_released(&a) { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputClearBindings<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    with_engine((), |e| e.input_clear_bindings());
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputStick<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    dz: jdouble,
    curve: jdouble,
) -> jint {
    with_engine(0, |e| {
        e.input_stick(x, y, dz, curve);
        1
    })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputStickX<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.input.stick.x as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputStickY<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.input.stick.y as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputStickLen<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jdouble {
    with_engine(0.0, |e| e.input.stick.len as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.input_stats_json());
    to_jstring(&mut env, s)
}

// ————————————————————————— v1.5.0：补间动画（anim.rs） —————————————————————————

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimEase<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    ease_id: jint,
    t: jdouble,
) -> jdouble {
    with_engine(0.0, |e| e.anim_ease(ease_id, t) as jdouble)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimStart<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    from: jdouble,
    to: jdouble,
    dur: jdouble,
    ease_id: jint,
    delay: jdouble,
    yoyo: jint,
    loops: jint,
    group: jint,
) -> jint {
    with_engine(-1, |e| e.anim_start(from, to, dur, ease_id, delay, yoyo != 0, loops, group) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimTick<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    dt: jdouble,
) -> jint {
    with_engine(0, |e| e.anim_tick(dt) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimValue<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.anim_value(id) as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimProgress<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.anim_progress(id) as jdouble)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimDone<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jint {
    with_engine(-1, |e| e.anim_done(id) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimCancel<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jint {
    with_engine(0, |e| e.anim_cancel(id) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimCancelGroup<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    group: jint,
) -> jint {
    with_engine(0, |e| e.anim_cancel_group(group) as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimCancelAll<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    with_engine(0, |e| e.anim_cancel_all() as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimActive<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    with_engine(0, |e| e.anim_active() as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimDump<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{\"tweens\":[]}"), |e| e.anim_dump_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeAnimStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.anim_stats_json());
    to_jstring(&mut env, s)
}

// ————————————————————————— v1.5.0：运动学碰撞求解（physics.rs） —————————————————————————

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativePhysMove<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    r: jdouble,
    dx: jdouble,
    dy: jdouble,
    max_step: jdouble,
    w: jdouble,
    h: jdouble,
    margin: jdouble,
) -> jstring {
    let s = with_engine(String::from("{\"ok\":0}"), |e| e.phys_move_json(x, y, r, dx, dy, max_step, w, h, margin));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativePhysOverlap<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    r: jdouble,
) -> jstring {
    let s = with_engine(String::from("{\"hit\":false}"), |e| e.phys_overlap_json(x, y, r));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativePhysStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.phys_stats_json());
    to_jstring(&mut env, s)
}

// ————————————————————————— v1.5.0：A* 网格寻路（nav.rs） —————————————————————————

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavFindPath<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x0: jdouble,
    y0: jdouble,
    x1: jdouble,
    y1: jdouble,
    max_expand: jint,
) -> jstring {
    let s = with_engine(
        String::from("{\"ok\":0,\"reason\":\"not_ready\",\"len\":0,\"rawLen\":0,\"steps\":0,\"expanded\":0,\"waypoints\":[]}"),
        |e| e.nav_find_path_json(x0, y0, x1, y1, max_expand),
    );
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNavPathStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.nav_path_stats_json());
    to_jstring(&mut env, s)
}

// ————————————————————————— v1.6.0：程序化噪声（noise.rs） —————————————————————————

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNoiseValue<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    seed: jint,
) -> jdouble {
    with_engine(0.0, |e| e.noise_value(x, y, seed))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNoisePerlin<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    seed: jint,
) -> jdouble {
    with_engine(0.0, |e| e.noise_perlin(x, y, seed))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNoiseFbm<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    seed: jint,
    octaves: jint,
    lacunarity: jdouble,
    gain: jdouble,
) -> jdouble {
    with_engine(0.0, |e| e.noise_fbm(x, y, seed, octaves, lacunarity, gain))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNoiseRidged<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    seed: jint,
    octaves: jint,
    lacunarity: jdouble,
    gain: jdouble,
) -> jdouble {
    with_engine(0.0, |e| e.noise_ridged(x, y, seed, octaves, lacunarity, gain))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNoiseBillow<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    seed: jint,
    octaves: jint,
    lacunarity: jdouble,
    gain: jdouble,
) -> jdouble {
    with_engine(0.0, |e| e.noise_billow(x, y, seed, octaves, lacunarity, gain))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNoiseWorley<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    seed: jint,
) -> jdouble {
    with_engine(0.0, |e| e.noise_worley(x, y, seed))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeNoiseStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.noise_stats_json());
    to_jstring(&mut env, s)
}

// ————————————————————————— v1.6.0：转向与群集（steer.rs） —————————————————————————

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerAdd<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    vx: jdouble,
    vy: jdouble,
    max_speed: jdouble,
    max_force: jdouble,
    group: jint,
) -> jint {
    with_engine(-1, |e| e.steer_add(x, y, vx, vy, max_speed, max_force, group))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerRemove<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jint {
    with_engine(0, |e| e.steer_remove(id))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerClear<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    with_engine(0, |e| e.steer_clear())
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerCount<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    with_engine(0, |e| e.steer_count())
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerSetTarget<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    tx: jdouble,
    ty: jdouble,
) -> jint {
    with_engine(0, |e| e.steer_set_target(id, tx, ty))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerSetFlags<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    flags: jint,
) -> jint {
    with_engine(0, |e| e.steer_set_flags(id, flags as u32))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerSetParams<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    radius: jdouble,
    arrive_slow: jdouble,
    avoid_look: jdouble,
) -> jint {
    with_engine(0, |e| e.steer_set_params(id, radius, arrive_slow, avoid_look))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerSeed<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    s: jdouble,
) -> jint {
    with_engine(0, |e| e.steer_seed(s))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerStep<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    dt: jdouble,
) -> jint {
    with_engine(-1, |e| e.steer_step(dt))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerX<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.steer_x(id))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerY<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.steer_y(id))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerVx<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.steer_vx(id))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerVy<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.steer_vy(id))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerAgent<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.steer_agent_json(id));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerDump<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{\"agents\":[]}"), |e| e.steer_dump_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeSteerStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.steer_stats_json());
    to_jstring(&mut env, s)
}

// ————————————————————————— v1.6.0：有限状态机（fsm.rs） —————————————————————————

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmCreate<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    with_engine(-1, |e| e.fsm_create())
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmDestroy<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
) -> jint {
    with_engine(0, |e| e.fsm_destroy(mid))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmClear<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
) -> jint {
    with_engine(0, |e| e.fsm_clear(mid))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmAddState<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    timeout: jdouble,
) -> jint {
    with_engine(-1, |e| e.fsm_add_state(mid, timeout))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmAddTransition<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    from: jint,
    to: jint,
    event: jint,
    var: jint,
    op: jint,
    threshold: jdouble,
) -> jint {
    with_engine(-1, |e| e.fsm_add_transition(mid, from, to, event, var, op, threshold))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmAddVar<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    init: jdouble,
) -> jint {
    with_engine(-1, |e| e.fsm_add_var(mid, init))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmSetVar<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    vid: jint,
    val: jdouble,
) -> jint {
    with_engine(0, |e| e.fsm_set_var(mid, vid, val))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmGetVar<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    vid: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.fsm_get_var(mid, vid))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmSetState<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    sid: jint,
) -> jint {
    with_engine(-1, |e| e.fsm_set_state(mid, sid))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmFire<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    event: jint,
) -> jint {
    with_engine(-1, |e| e.fsm_fire(mid, event))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmTick<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
    dt: jdouble,
) -> jint {
    with_engine(-1, |e| e.fsm_tick(mid, dt))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmCurrent<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
) -> jint {
    with_engine(-1, |e| e.fsm_current(mid))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmStateTime<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
) -> jdouble {
    with_engine(f64::NAN, |e| e.fsm_state_time(mid))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmStateCount<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
) -> jint {
    with_engine(-1, |e| e.fsm_state_count(mid))
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmMachine<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mid: jint,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.fsm_machine_json(mid));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmDump<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{\"machines\":[]}"), |e| e.fsm_dump_json());
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeFsmStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let s = with_engine(String::from("{}"), |e| e.fsm_stats_json());
    to_jstring(&mut env, s)
}

// ---------------------------------------------------------------------------------------------
// v1.6.1 性能快路径：nativeTickFast / nativeCamStepFast / nativeInput*Idx
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeTickFast<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    now_ms: jdouble,
    fps_cap: jint,
    prev_u: jdouble,
    prev_r: jdouble,
    prev_p: jdouble,
    out: JDoubleArray<'local>,
) -> jint {
    let (packed, vals) = with_engine((0i32, [0.0f64; 5]), |e| {
        let o = e.tick(now_ms, fps_cap, prev_u, prev_r, prev_p);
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
        packed |= 0x4000_0000; // 成功标记位（引擎锁失败时默认返回 0）
        let vals = [o.dt, o.raw_dt, o.raw_ms, o.fps, o.drs];
        if let Ok(mut t) = TICKF.lock() {
            t.copy_from_slice(&vals);
        }
        (packed, vals)
    });
    let _ = env.set_double_array_region(&out, 0, &vals);
    packed
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeTickField<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    i: jint,
) -> jdouble {
    match TICKF.lock() {
        Ok(t) => {
            let i = i as usize;
            if i < 5 { t[i] } else { 0.0 }
        }
        Err(_) => 0.0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamStepFast<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    dt: jdouble,
    tx: jdouble,
    ty: jdouble,
    out: JDoubleArray<'local>,
) -> jint {
    let (ok, vals) = with_engine((0i32, [0.0f64; 8]), |e| {
        let (st, steps) = e.cam_step_raw(dt, tx, ty);
        let vals = [st.x, st.y, st.ox, st.oy, st.trauma, st.punch, st.zoom, steps as f64];
        if let Ok(mut c) = CAMF.lock() {
            c.copy_from_slice(&vals);
        }
        (1i32, vals)
    });
    let _ = env.set_double_array_region(&out, 0, &vals);
    ok
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamField<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    i: jint,
) -> jdouble {
    match CAMF.lock() {
        Ok(c) => {
            let i = i as usize;
            if i < 8 { c[i] } else { 0.0 }
        }
        Err(_) => 0.0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputDownIdx<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    idx: jint,
) -> jint {
    with_engine(0, |e| if e.input_down_idx(idx) { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputPressedIdx<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    idx: jint,
) -> jint {
    with_engine(0, |e| if e.input_pressed_idx(idx) { 1 } else { 0 })
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputReleasedIdx<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    idx: jint,
) -> jint {
    with_engine(0, |e| if e.input_released_idx(idx) { 1 } else { 0 })
}

// ---------------------------------------------------------------------------------------------
// v1.6.3 单次过桥打包通道：tickPack / camStepPack / inputStickPack（每次返回一行逗号分隔数值）
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeTickPack<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    now_ms: jdouble,
    fps_cap: jint,
    prev_u: jdouble,
    prev_r: jdouble,
    prev_p: jdouble,
) -> jstring {
    let s = with_engine(String::new(), |e| e.tick_pack(now_ms, fps_cap, prev_u, prev_r, prev_p));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeCamStepPack<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    dt: jdouble,
    tx: jdouble,
    ty: jdouble,
) -> jstring {
    let s = with_engine(String::new(), |e| e.cam_step_pack(dt, tx, ty));
    to_jstring(&mut env, s)
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeInputStickPack<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    x: jdouble,
    y: jdouble,
    dz: jdouble,
    curve: jdouble,
) -> jstring {
    let s = with_engine(String::new(), |e| {
        let (sx, sy, len) = e.input_stick(x, y, dz, curve);
        format!("{:.6},{:.6},{:.6}", sx, sy, len)
    });
    to_jstring(&mut env, s)
}


// ------------------------------------------------------------------ v1.7.0 原生 GLES 渲染器 JNI
#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlCapable<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    1
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlSurfaceCreated<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    surface: JObject<'local>,
    w: jint,
    h: jint,
) -> jboolean {
    extern "C" {
        fn ANativeWindow_fromSurface(env: *mut std::ffi::c_void, surface: jobject) -> *mut std::ffi::c_void;
    }
    let raw = surface.into_raw();
    let win = unsafe { ANativeWindow_fromSurface(env.get_raw() as *mut std::ffi::c_void, raw as jobject) };
    if win.is_null() { return 0; }
    crate::glrender::gl_set_renderer_available(true);
    if crate::glrender::gl_surface_created(win as usize, w, h) { 1 } else { 0 }
}

#[cfg(not(target_os = "android"))]
#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlSurfaceCreated<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    _surface: JObject<'local>,
    _w: jint,
    _h: jint,
) -> jboolean { 0 }

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlSurfaceResize<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    w: jint,
    h: jint,
) {
    crate::glrender::gl_surface_resize(w, h);
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlSurfaceDestroyed<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    crate::glrender::gl_surface_destroyed();
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlUploadTex<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    w: jint,
    h: jint,
    pixels: JByteArray<'local>,
) -> jboolean {
    match env.convert_byte_array(&pixels) {
        Ok(v) => {
            if w <= 0 || h <= 0 || v.len() < (w as usize) * (h as usize) * 4 { return 0; }
            if crate::glrender::gl_upload_tex(id as u32, w, h, v) { 1 } else { 0 }
        }
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlReleaseTex<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
) -> jboolean {
    if id > 0 && crate::glrender::gl_release_tex(id as u32) { 1 } else { 0 }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlFrame<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    frame: JString<'local>,
) -> jboolean {
    match env.get_string(&frame) {
        Ok(s) => {
            let st: String = s.into();
            if crate::glrender::gl_submit_frame(st) { 1 } else { 0 }
        }
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlReady<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    if crate::glrender::gl_ready() { 1 } else { 0 }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlAvailable<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    if crate::glrender::gl_renderer_available() { 1 } else { 0 }
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlGeneration<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jint {
    crate::glrender::gl_generation()
}

#[no_mangle]
pub extern "system" fn Java_com_lambvespers_game_LVNativeBridge_nativeGlStats<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    to_jstring(&mut env, crate::glrender::gl_stats_json())
}
