//! LVEngine 原生内核（Rust）
//!
//! 《血羔晚祷 · LAMB VESPERS》自研引擎的 Rust 核心：
//!   · time      固定时间步时钟（1/60s，≤4 子步）+ 引擎级帧率上限节流 + 平滑 FPS
//!   · drs       动态分辨率缩放状态机（三判据 / 冷却 / 迟滞回退）
//!   · pacing    帧时间遥测（180 帧环形缓冲：avg / p95 / p99 / 1% low / hitch）
//!   · profiler  分阶段工时移动平均（update / render / present / total）
//!   · rng       确定性随机源（SplitMix64）
//!   · hash      内容校验 CRC32（存档信封校验和）
//!   · query     碰撞查询（静态碰撞体均匀网格 + 精确线段/射线测试）
//!   · nav       导航网格 + 有界流场寻路（8 邻域禁切角 / BFS 距离场 / 方向查询）+ A* 网格寻路（最优代价 + LOS 拉直）
//!   · camera    2D 摄像机（指数平滑跟随 / 边界钳制 / 震屏 / 冲击缩放）
//!   · input     输入动作映射（键位绑定 / 按键边沿 / 摇杆死区曲线）
//!   · anim      补间动画与缓动（14 种缓动 / 延迟 / 往返 / 循环 / 分组取消）
//!   · physics   运动学圆体碰撞求解（分步推进 + 两遍顺序推出 + 边界钳制 / 最深穿透查询）
//!   · noise     程序化噪声（值 / Perlin / fBm / 脊状 / 絮状 / Worley，确定性整数哈希）
//!   · steer     转向与群集（seek / flee / arrive / wander / 分离 / 对齐 / 聚拢 / 射线规避，512 智能体池）
//!   · fsm       有限状态机（转移表 / 守卫表达式 / 超时事件 / 黑板变量，数字内核）
//!   · scenes    场景表（gameplay 生效条件）
//!   · engine    组装 + 每帧 tick 状态机 + JSON 诊断输出
//!
//! 编译产物 liblvengine.so 通过 JNI 暴露给 Android 壳（LVNativeBridge），
//! 再经 @JavascriptInterface 注入 WebView 的 window.LVNative；
//! 宿主 / wasm 构建则导出 wasm_api 的 C ABI（用于单测与桌面浏览器联调）。

pub mod anim;
pub mod camera;
pub mod drs;
pub mod engine;
#[cfg(not(target_arch = "wasm32"))]
pub mod glrender;
pub mod fsm;
pub mod hash;
pub mod input;
pub mod nav;
pub mod noise;
pub mod pacing;
pub mod physics;
pub mod profiler;
pub mod query;
pub mod rng;
pub mod scenes;
pub mod steer;
pub mod time;

#[cfg(target_os = "android")]
mod jni_api;

#[cfg(target_arch = "wasm32")]
mod wasm_api;

pub const VERSION: &str = "1.8.10";
pub const NAME: &str = "LVEngine";

/// 版本号编码（major*10000 + minor*100 + patch），供宿主 / 联调查询。
pub fn version_code() -> i32 {
    1 * 10000 + 8 * 100 + 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_constants() {
        assert_eq!(VERSION, "1.8.10");
        assert_eq!(version_code(), 10810);
    }
}