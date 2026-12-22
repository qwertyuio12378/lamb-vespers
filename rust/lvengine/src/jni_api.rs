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
