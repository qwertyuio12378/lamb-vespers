//! Android JNI 导出：Java 类 com.lambvespers.game.LVNativeBridge 的 native 方法。
//! 全部为静态方法；返回 int（0/1 或数值）/ double / String（JSON 文本）。
//! 全局单例引擎实例用 Mutex 保护（WebView 的所有调用都发生在主线程，几乎无竞争）。

use crate::engine::Engine;
use crate::VERSION;
use jni::objects::JClass;
use jni::JNIEnv;
use jni::sys::{jdouble, jint, jstring};
use std::ptr;
use std::sync::Mutex;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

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
