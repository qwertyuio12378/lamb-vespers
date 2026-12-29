//! LVEngine v1.7.0 —— 自研 Rust 原生 OpenGL ES 2.0 2D 渲染器（APK 专用）
//!
//! 设计：WebView 里的 Canvas2D 记录代理把每帧绘制调用拍平成紧凑文本指令流 →
//! JNI → 原生 GL 线程用 EGL/GLES2 真正光栅化（GPU）：
//!   · 矢量填充：GPU 模板缓冲奇偶/非零环绕填充（支持复合路径/孔洞），多段渐变用 256×1 LUT 纹理
//!   · 描边：线段四边形 + 圆角接头批处理；文本由 JS 侧栅格化成纹理后走原生纹理四边形
//!   · 纹理：Canvas 精灵/缓存/图层 → PNG → Java Bitmap → RGBA8 → GL 纹理（按版本重传）
//!   · 混合：source-over / lighter / screen，裁剪：逻辑坐标 scissor 栈
//!   · 独立 GL 线程：Surface 创建/销毁生命周期、帧合并（慢帧丢弃旧帧）、纹理上传队列
//!   · 宿主机测试：EGL pbuffer 离屏渲染（同一份代码），用于单元测试/像素校验

#![allow(clippy::missing_safety_doc)]

use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;

// ------------------------------------------------------------------ EGL FFI
pub type EGLDisplay = *mut c_void;
pub type EGLConfig = *mut c_void;
pub type EGLSurface = *mut c_void;
pub type EGLContext = *mut c_void;
pub type EGLint = i32;
pub type EGLBoolean = u32;
pub type EGLenum = u32;

const EGL_NO_DISPLAY: EGLDisplay = std::ptr::null_mut();
const EGL_NO_SURFACE: EGLSurface = std::ptr::null_mut();
const EGL_NO_CONTEXT: EGLContext = std::ptr::null_mut();
const EGL_DEFAULT_DISPLAY: EGLDisplay = std::ptr::null_mut();
const EGL_SURFACE_TYPE: EGLint = 0x3033;
const EGL_WINDOW_BIT: EGLint = 0x0004;
const EGL_PBUFFER_BIT: EGLint = 0x0001;
const EGL_RENDERABLE_TYPE: EGLint = 0x3040;
const EGL_OPENGL_ES2_BIT: EGLint = 0x0004;
const EGL_RED_SIZE: EGLint = 0x3024;
const EGL_GREEN_SIZE: EGLint = 0x3023;
const EGL_BLUE_SIZE: EGLint = 0x3022;
const EGL_ALPHA_SIZE: EGLint = 0x3021;
const EGL_DEPTH_SIZE: EGLint = 0x3025;
const EGL_STENCIL_SIZE: EGLint = 0x3026;
const EGL_SAMPLE_BUFFERS: EGLint = 0x3032;
const EGL_SAMPLES: EGLint = 0x3031;
const EGL_NONE: EGLint = 0x3038;
const EGL_WIDTH: EGLint = 0x3057;
const EGL_HEIGHT: EGLint = 0x3056;
const EGL_CONTEXT_CLIENT_VERSION: EGLint = 0x3098;

#[link(name = "EGL")]
extern "C" {
    fn eglGetDisplay(display_id: EGLDisplay) -> EGLDisplay;
    fn eglInitialize(dpy: EGLDisplay, major: *mut EGLint, minor: *mut EGLint) -> EGLBoolean;
    fn eglChooseConfig(dpy: EGLDisplay, attribs: *const EGLint, configs: *mut EGLConfig, size: EGLint, num: *mut EGLint) -> EGLBoolean;
    fn eglCreateContext(dpy: EGLDisplay, cfg: EGLConfig, share: EGLContext, attribs: *const EGLint) -> EGLContext;
    fn eglCreateWindowSurface(dpy: EGLDisplay, cfg: EGLConfig, win: *mut c_void, attribs: *const EGLint) -> EGLSurface;
    fn eglCreatePbufferSurface(dpy: EGLDisplay, cfg: EGLConfig, attribs: *const EGLint) -> EGLSurface;
    fn eglMakeCurrent(dpy: EGLDisplay, draw: EGLSurface, read: EGLSurface, ctx: EGLContext) -> EGLBoolean;
    fn eglSwapBuffers(dpy: EGLDisplay, surf: EGLSurface) -> EGLBoolean;
    fn eglSwapInterval(dpy: EGLDisplay, interval: EGLint) -> EGLBoolean;
    fn eglDestroySurface(dpy: EGLDisplay, surf: EGLSurface) -> EGLBoolean;
    fn eglDestroyContext(dpy: EGLDisplay, ctx: EGLContext) -> EGLBoolean;
    fn eglTerminate(dpy: EGLDisplay) -> EGLBoolean;
    fn eglGetError() -> EGLint;
    fn eglQuerySurface(dpy: EGLDisplay, surf: EGLSurface, attr: EGLint, value: *mut EGLint) -> EGLBoolean;
}

// ------------------------------------------------------------------ GLES2 FFI
type GLuint = u32;
type GLint = i32;
type GLsizei = i32;
type GLfloat = f32;
type GLenum = u32;
type GLboolean = u8;

const GL_FALSE: GLboolean = 0;
const GL_COLOR_BUFFER_BIT: GLenum = 0x4000;
const GL_STENCIL_BUFFER_BIT: GLenum = 0x0400;
const GL_TRIANGLES: GLenum = 0x0004;
const GL_VERTEX_SHADER: GLenum = 0x8B31;
const GL_FRAGMENT_SHADER: GLenum = 0x8B30;
const GL_COMPILE_STATUS: GLenum = 0x8B81;
const GL_LINK_STATUS: GLenum = 0x8B82;
const GL_TEXTURE_2D: GLenum = 0x0DE1;
const GL_RGBA: GLenum = 0x1908;
const GL_UNSIGNED_BYTE: GLenum = 0x1401;
const GL_TEXTURE_MIN_FILTER: GLenum = 0x2801;
const GL_TEXTURE_MAG_FILTER: GLenum = 0x2800;
const GL_TEXTURE_WRAP_S: GLenum = 0x2802;
const GL_TEXTURE_WRAP_T: GLenum = 0x2803;
const GL_NEAREST: GLint = 0x2600;
const GL_LINEAR: GLint = 0x2601;
const GL_CLAMP_TO_EDGE: GLint = 0x812F;
const GL_TEXTURE0: GLenum = 0x84C0;
const GL_TEXTURE1: GLenum = 0x84C1;
const GL_BLEND: GLenum = 0x0BE2;
const GL_STENCIL_TEST: GLenum = 0x0B90;
const GL_SCISSOR_TEST: GLenum = 0x0C11;
const GL_ZERO: GLenum = 0;
const GL_ONE: GLenum = 1;
const GL_ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
const GL_ONE_MINUS_SRC_COLOR: GLenum = 0x0301;
const GL_KEEP: GLenum = 0x1E00;
const GL_REPLACE: GLenum = 0x1E01;
const GL_INCR_WRAP: GLenum = 0x8507;
const GL_DECR_WRAP: GLenum = 0x8508;
const GL_ALWAYS: GLenum = 0x0207;
const GL_NOTEQUAL: GLenum = 0x0205;
const GL_FRONT: GLenum = 0x0404;
const GL_BACK: GLenum = 0x0405;
const GL_UNPACK_ALIGNMENT: GLenum = 0x0CF5;
const GL_MAX_TEXTURE_SIZE: GLenum = 0x0D33;
const GL_VERSION: GLenum = 0x1F02;
const GL_RENDERER: GLenum = 0x1F01;
const GL_ARRAY_BUFFER: GLenum = 0x8892;
const GL_ELEMENT_ARRAY_BUFFER: GLenum = 0x8893;
const GL_FLOAT: GLenum = 0x1406;

#[link(name = "GLESv2")]
extern "C" {
    fn glViewport(x: GLint, y: GLint, w: GLsizei, h: GLsizei);
    fn glClearColor(r: GLfloat, g: GLfloat, b: GLfloat, a: GLfloat);
    fn glClearStencil(s: GLint);
    fn glClear(mask: GLenum);
    fn glEnable(cap: GLenum);
    fn glDisable(cap: GLenum);
    fn glBlendFunc(sf: GLenum, df: GLenum);
    fn glColorMask(r: GLboolean, g: GLboolean, b: GLboolean, a: GLboolean);
    fn glStencilMask(m: GLuint);
    fn glStencilFunc(func: GLenum, refv: GLint, mask: GLuint);
    fn glStencilOpSeparate(face: GLenum, sfail: GLenum, dpfail: GLenum, dppass: GLenum);
    fn glStencilOp(sfail: GLenum, dpfail: GLenum, dppass: GLenum);
    fn glScissor(x: GLint, y: GLint, w: GLsizei, h: GLsizei);
    fn glCreateShader(kind: GLenum) -> GLuint;
    fn glShaderSource(sh: GLuint, count: GLsizei, src: *const *const c_char, len: *const GLint);
    fn glCompileShader(sh: GLuint);
    fn glGetShaderiv(sh: GLuint, pname: GLenum, params: *mut GLint);
    fn glGetShaderInfoLog(sh: GLuint, maxlen: GLsizei, len: *mut GLsizei, log: *mut c_char);
    fn glCreateProgram() -> GLuint;
    fn glAttachShader(prog: GLuint, sh: GLuint);
    fn glBindAttribLocation(prog: GLuint, idx: GLuint, name: *const c_char);
    fn glLinkProgram(prog: GLuint);
    fn glGetProgramiv(prog: GLuint, pname: GLenum, params: *mut GLint);
    fn glGetProgramInfoLog(prog: GLuint, maxlen: GLsizei, len: *mut GLsizei, log: *mut c_char);
    fn glUseProgram(prog: GLuint);
    fn glGetUniformLocation(prog: GLuint, name: *const c_char) -> GLint;
    fn glUniform1i(loc: GLint, v: GLint);
    fn glUniform1f(loc: GLint, v: GLfloat);
    fn glUniform2f(loc: GLint, a: GLfloat, b: GLfloat);
    fn glUniform4f(loc: GLint, a: GLfloat, b: GLfloat, c: GLfloat, d: GLfloat);
    fn glVertexAttribPointer(idx: GLuint, size: GLint, ty: GLenum, norm: GLboolean, stride: GLsizei, ptr: *const c_void);
    fn glEnableVertexAttribArray(idx: GLuint);
    fn glDisableVertexAttribArray(idx: GLuint);
    fn glDrawArrays(mode: GLenum, first: GLint, count: GLsizei);
    fn glGenTextures(n: GLsizei, tex: *mut GLuint);
    fn glDeleteTextures(n: GLsizei, tex: *const GLuint);
    fn glBindTexture(target: GLenum, tex: GLuint);
    fn glActiveTexture(tex: GLenum);
    fn glTexImage2D(target: GLenum, level: GLint, ifmt: GLint, w: GLsizei, h: GLsizei, border: GLint, fmt: GLenum, ty: GLenum, data: *const c_void);
    fn glTexParameteri(target: GLenum, pname: GLenum, param: GLint);
    fn glPixelStorei(pname: GLenum, param: GLint);
    fn glGetIntegerv(pname: GLenum, data: *mut GLint);
    fn glGetString(name: GLenum) -> *const c_char;
    fn glGetError() -> GLenum;
    fn glReadPixels(x: GLint, y: GLint, w: GLsizei, h: GLsizei, fmt: GLenum, ty: GLenum, data: *mut c_void);
}

// ------------------------------------------------------------------ shader 源码
const VS_FILL: &str = r#"
attribute vec2 aPos;
uniform vec2 uSize;
varying vec2 vPos;
void main(){
  vPos = aPos;
  vec2 p = aPos / uSize * 2.0 - 1.0;
  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
}
"#;
const FS_FILL: &str = r#"
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 vPos;
uniform vec4 uColor;
uniform float uAlpha;
uniform float uGradType;
uniform vec4 uGradP;
uniform sampler2D uLut;
void main(){
  vec4 c = uColor;
  if (uGradType > 0.5) {
    float t;
    if (uGradType < 1.5) {
      vec2 d = uGradP.zw - uGradP.xy;
      float dl = max(length(d), 0.0001);
      t = dot(vPos - uGradP.xy, d / dl) / dl;
    } else {
      float r0 = uGradP.z;
      float r1 = max(uGradP.w, r0 + 0.001);
      t = (length(vPos - uGradP.xy) - r0) / (r1 - r0);
    }
    t = clamp(t, 0.0, 1.0);
    c = texture2D(uLut, vec2(t, 0.5));
  }
  float a = c.a * uAlpha;
  gl_FragColor = vec4(c.rgb * a, a);
}
"#;
const VS_BATCH: &str = r#"
attribute vec2 aPos;
attribute vec4 aColor;
uniform vec2 uSize;
varying vec4 vColor;
void main(){
  vColor = aColor;
  vec2 p = aPos / uSize * 2.0 - 1.0;
  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
}
"#;
// v2.0.4：顶点色合批 —— 纯色填充/描边/矩形合并为一个顶点缓冲一次 draw call（顶点色预乘 alpha）
const FS_BATCH: &str = r#"
precision mediump float;
varying vec4 vColor;
void main(){
  gl_FragColor = vColor;
}
"#;
const VS_TEX: &str = r#"
attribute vec2 aPos;
attribute vec2 aUV;
uniform vec2 uSize;
varying vec2 vUV;
void main(){
  vUV = aUV;
  vec2 p = aPos / uSize * 2.0 - 1.0;
  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
}
"#;
const FS_TEX: &str = r#"
precision mediump float;
varying vec2 vUV;
uniform sampler2D uTex;
uniform float uAlpha;
void main(){
  vec4 c = texture2D(uTex, vUV);
  float a = c.a * uAlpha;
  gl_FragColor = vec4(c.rgb * uAlpha, a);
}
"#;

fn compile_shader(kind: GLenum, src: &str) -> Result<GLuint, String> {
    unsafe {
        let sh = glCreateShader(kind);
        let c = std::ffi::CString::new(src).map_err(|_| "shader nul".to_string())?;
        let ptr = c.as_ptr();
        let len = src.len() as GLint;
        glShaderSource(sh, 1, &ptr, &len);
        glCompileShader(sh);
        let mut ok: GLint = 0;
        glGetShaderiv(sh, GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut buf = [0u8; 1024];
            let mut n: GLsizei = 0;
            glGetShaderInfoLog(sh, buf.len() as GLsizei, &mut n, buf.as_mut_ptr() as *mut c_char);
            let s = String::from_utf8_lossy(&buf[..n.max(0) as usize]).to_string();
            return Err(format!("shader compile failed: {s}"));
        }
        Ok(sh)
    }
}

fn link_program(vs: &str, fs: &str, attrs: &[(&str, GLuint)]) -> Result<GLuint, String> {
    unsafe {
        let v = compile_shader(GL_VERTEX_SHADER, vs)?;
        let f = compile_shader(GL_FRAGMENT_SHADER, fs)?;
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        for (name, idx) in attrs {
            let c = std::ffi::CString::new(*name).unwrap();
            glBindAttribLocation(p, *idx, c.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok == 0 {
            let mut buf = [0u8; 1024];
            let mut n: GLsizei = 0;
            glGetProgramInfoLog(p, buf.len() as GLsizei, &mut n, buf.as_mut_ptr() as *mut c_char);
            return Err(format!("program link failed: {}", String::from_utf8_lossy(&buf[..n.max(0) as usize])));
        }
        Ok(p)
    }
}

struct FillProg {
    id: GLuint,
    u_size: GLint,
    u_color: GLint,
    u_alpha: GLint,
    u_grad_type: GLint,
    u_grad_p: GLint,
    u_lut: GLint,
}
struct TexProg {
    id: GLuint,
    u_size: GLint,
    u_tex: GLint,
    u_alpha: GLint,
}
struct BatchProg {
    id: GLuint,
    u_size: GLint,
}

struct Texture {
    w: i32,
    h: i32,
    filter: i32,
}

struct Gradient {
    gtype: i32, // 1 linear, 2 radial
    p: [f32; 4],
    stops: Vec<(f32, [f32; 4])>,
}

/// v2.0.5：简单凹多边形耳切三角化（返回三角形顶点平铺 [x,y]*3n；自交/退化/带孔返回 None 由模板缓冲兜底）
fn triangulate_simple(sp: &[[f32; 2]]) -> Option<Vec<f32>> {
    let n = sp.len();
    if n < 3 { return None; }
    let mut area2 = 0.0f64;
    for i in 0..n {
        let a = sp[i]; let b = sp[(i + 1) % n];
        area2 += a[0] as f64 * b[1] as f64 - b[0] as f64 * a[1] as f64;
    }
    if area2.abs() < 1e-6 { return None; }
    let orient = if area2 > 0.0 { 1.0 } else { -1.0 };
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> f64 {
        (b[0] as f64 - a[0] as f64) * (c[1] as f64 - b[1] as f64) -
        (b[1] as f64 - a[1] as f64) * (c[0] as f64 - b[0] as f64)
    };
    let in_tri = |a: [f32; 2], b: [f32; 2], c: [f32; 2], p: [f32; 2]| -> bool {
        let d1 = ((b[0] as f64 - a[0] as f64) * (p[1] as f64 - a[1] as f64) -
                  (b[1] as f64 - a[1] as f64) * (p[0] as f64 - a[0] as f64)) * orient;
        let d2 = ((c[0] as f64 - b[0] as f64) * (p[1] as f64 - b[1] as f64) -
                  (c[1] as f64 - b[1] as f64) * (p[0] as f64 - b[0] as f64)) * orient;
        let d3 = ((a[0] as f64 - c[0] as f64) * (p[1] as f64 - c[1] as f64) -
                  (a[1] as f64 - c[1] as f64) * (p[0] as f64 - c[0] as f64)) * orient;
        d1 >= -1e-9 && d2 >= -1e-9 && d3 >= -1e-9
    };
    let mut idx: Vec<usize> = (0..n).collect();
    let mut tris: Vec<f32> = Vec::with_capacity((n - 2) * 6);
    let mut guard = 0usize;
    let limit = n * n + 8;
    while idx.len() > 3 && guard < limit {
        guard += 1;
        let m = idx.len();
        let mut ear: Option<usize> = None;
        for i in 0..m {
            let ia = idx[(i + m - 1) % m]; let ib = idx[i]; let ic = idx[(i + 1) % m];
            let (a, b, c) = (sp[ia], sp[ib], sp[ic]);
            if cross(a, b, c) * orient <= 1e-7 { continue; }
            let mut contains = false;
            for j in 0..m {
                let ip = idx[j];
                if ip == ia || ip == ib || ip == ic { continue; }
                let p = sp[ip];
                if (p[0] == a[0] && p[1] == a[1]) || (p[0] == b[0] && p[1] == b[1]) || (p[0] == c[0] && p[1] == c[1]) { continue; }
                if in_tri(a, b, c, p) { contains = true; break; }
            }
            if contains { continue; }
            tris.extend_from_slice(&[a[0], a[1], b[0], b[1], c[0], c[1]]);
            ear = Some(i);
            break;
        }
        match ear { Some(i) => { idx.remove(i); }, None => return None }
    }
    if idx.len() == 3 {
        let (a, b, c) = (sp[idx[0]], sp[idx[1]], sp[idx[2]]);
        tris.extend_from_slice(&[a[0], a[1], b[0], b[1], c[0], c[1]]);
    }
    if tris.len() != (n - 2) * 6 { return None; }
    Some(tris)
}

pub struct GlRenderer {
    fill: FillProg,
    tex: TexProg,
    batch: BatchProg,
    batch_buf: Vec<f32>,
    batch_blend: i32,
    textures: HashMap<u32, Texture>,
    tex_names: HashMap<u32, GLuint>,
    lut_tex: GLuint,
    logical_w: f32,
    logical_h: f32,
    surface_w: i32,
    surface_h: i32,
    max_tex: i32,
    clip_stack: Vec<[f32; 4]>,
    clip: [f32; 4],
    cur_blend: i32,
    cur_tex: u32,
    cur_tex_filter: i32,
    pub draw_calls: u32,
    pub frames: u64,
    pub uploads: u64,
    pub last_ops: u32,
    pub gl_version: String,
    pub gl_renderer: String,
    // 工作缓冲（复用避免每帧分配）
    pts: Vec<f32>,
    pts2: Vec<f32>,
    stroke_buf: Vec<f32>,
    lut_buf: Vec<u8>,
}

impl GlRenderer {
    /// 需要当前线程已有 EGL context
    pub fn new(surface_w: i32, surface_h: i32) -> Result<Self, String> {
        unsafe {
            let mut max_tex: GLint = 2048;
            glGetIntegerv(GL_MAX_TEXTURE_SIZE, &mut max_tex);
            let gl_version = cstr_gl(GL_VERSION);
            let gl_renderer = cstr_gl(GL_RENDERER);
            let fill_id = link_program(VS_FILL, FS_FILL, &[("aPos", 0)])?;
            let tex_id = link_program(VS_TEX, FS_TEX, &[("aPos", 0), ("aUV", 1)])?;
            let batch_id = link_program(VS_BATCH, FS_BATCH, &[("aPos", 0), ("aColor", 1)])?;
            let loc = |p: GLuint, n: &str| -> GLint {
                let c = std::ffi::CString::new(n).unwrap();
                glGetUniformLocation(p, c.as_ptr())
            };
            let fill = FillProg {
                id: fill_id,
                u_size: loc(fill_id, "uSize"),
                u_color: loc(fill_id, "uColor"),
                u_alpha: loc(fill_id, "uAlpha"),
                u_grad_type: loc(fill_id, "uGradType"),
                u_grad_p: loc(fill_id, "uGradP"),
                u_lut: loc(fill_id, "uLut"),
            };
            let tex = TexProg {
                id: tex_id,
                u_size: loc(tex_id, "uSize"),
                u_tex: loc(tex_id, "uTex"),
                u_alpha: loc(tex_id, "uAlpha"),
            };
            let batch = BatchProg {
                id: batch_id,
                u_size: loc(batch_id, "uSize"),
            };
            let mut lut_tex: GLuint = 0;
            glGenTextures(1, &mut lut_tex);
            glActiveTexture(GL_TEXTURE1);
            glBindTexture(GL_TEXTURE_2D, lut_tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            glActiveTexture(GL_TEXTURE0);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
            glStencilMask(0xFF);
            Ok(GlRenderer {
                fill, tex, batch,
                batch_buf: Vec::with_capacity(8192),
                batch_blend: -1,
                textures: HashMap::new(),
                tex_names: HashMap::new(),
                lut_tex,
                logical_w: surface_w.max(1) as f32,
                logical_h: surface_h.max(1) as f32,
                surface_w,
                surface_h,
                max_tex: max_tex.max(256),
                clip_stack: Vec::new(),
                clip: [0.0, 0.0, surface_w.max(1) as f32, surface_h.max(1) as f32],
                cur_blend: -1,
                cur_tex: u32::MAX,
                cur_tex_filter: -1,
                draw_calls: 0, frames: 0, uploads: 0, last_ops: 0,
                gl_version, gl_renderer,
                pts: Vec::with_capacity(4096),
                pts2: Vec::with_capacity(1024),
                stroke_buf: Vec::with_capacity(4096),
                lut_buf: vec![0u8; 256 * 4],
            })
        }
    }

    pub fn set_surface_size(&mut self, w: i32, h: i32) {
        self.surface_w = w.max(1);
        self.surface_h = h.max(1);
    }

    fn use_fill(&self) {
        unsafe { glUseProgram(self.fill.id); }
    }
    fn use_tex(&self) {
        unsafe { glUseProgram(self.tex.id); }
    }
    fn use_batch(&self) {
        unsafe { glUseProgram(self.batch.id); }
    }
    /// v2.0.4：把若干三角形（[x,y] 顶点序列，已按 3 个一组）追加进合批缓冲；color.rgb 与 alpha 预乘
    fn batch_add(&mut self, verts: &[f32], color: [f32; 4], alpha: f32) {
        let pr = color[0] * alpha; let pg = color[1] * alpha; let pb = color[2] * alpha;
        self.batch_buf.reserve(verts.len() / 2 * 6);
        let mut i = 0;
        while i + 1 < verts.len() {
            self.batch_buf.extend_from_slice(&[verts[i], verts[i + 1], pr, pg, pb, alpha]);
            i += 2;
        }
    }
    fn flush_batch(&mut self) {
        if self.batch_buf.is_empty() { return; }
        unsafe {
            self.apply_clip();
            self.set_blend(self.batch_blend);
            self.use_batch();
            glUniform2f(self.batch.u_size, self.logical_w, self.logical_h);
            glEnableVertexAttribArray(0);
            glEnableVertexAttribArray(1);
            let stride = 24;
            glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, stride, self.batch_buf.as_ptr() as *const c_void);
            glVertexAttribPointer(1, 4, GL_FLOAT, GL_FALSE, stride, self.batch_buf.as_ptr().add(2) as *const c_void);
            glDrawArrays(GL_TRIANGLES, 0, (self.batch_buf.len() / 6) as GLsizei);
            self.draw_calls += 1;
        }
        self.batch_buf.clear();
        self.batch_blend = -1;
    }

    unsafe fn set_blend(&mut self, blend: i32) {
        if self.cur_blend == blend { return; }
        self.cur_blend = blend;
        if blend == 3 { glDisable(GL_BLEND); return; }        // v2.0.1：不透明覆盖快路径（免混合）
        glEnable(GL_BLEND);
        match blend {
            1 => glBlendFunc(GL_ONE, GL_ONE),                 // lighter
            2 => glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_COLOR), // screen
            _ => glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA), // source-over (premultiplied)
        }
    }

    fn view_scale(&self) -> (f32, f32) {
        (self.surface_w as f32 / self.logical_w.max(1.0), self.surface_h as f32 / self.logical_h.max(1.0))
    }

    fn apply_clip(&self) {
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            let c = self.clip;
            let (sx, sy) = self.view_scale();
            let x0 = (c[0].max(0.0) * sx).floor().max(0.0) as GLint;
            let y0 = (c[1].max(0.0) * sy).floor().max(0.0) as GLint;
            let x1 = ((c[2] * sx).ceil()).min(self.surface_w as f32) as GLint;
            let y1 = ((c[3] * sy).ceil()).min(self.surface_h as f32) as GLint;
            let w = (x1 - x0).max(0);
            let h = (y1 - y0).max(0);
            // GL scissor 原点在左下
            glScissor(x0, (self.surface_h - y0 - h).max(0), w, h);
        }
    }

    fn intersect_clip(&mut self, r: [f32; 4]) -> bool {
        let c = self.clip;
        let n = [c[0].max(r[0]), c[1].max(r[1]), c[2].min(r[2]), c[3].min(r[3])];
        if n[2] - n[0] < 0.5 || n[3] - n[1] < 0.5 {
            self.clip = [0.0, 0.0, 0.0, 0.0];
            self.apply_clip();
            return false;
        }
        self.clip = n;
        self.apply_clip();
        true
    }

    pub fn upload_texture(&mut self, id: u32, w: i32, h: i32, rgba: &[u8]) -> bool {
        if w <= 0 || h <= 0 || w > self.max_tex || h > self.max_tex { return false; }
        if rgba.len() < (w as usize) * (h as usize) * 4 { return false; }
        unsafe {
            let mut gl_tex = 0u32;
            glActiveTexture(GL_TEXTURE0);
            glGenTextures(1, &mut gl_tex);
            glBindTexture(GL_TEXTURE_2D, gl_tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_ptr() as *const c_void);
            if let Some(old) = self.textures.insert(id, Texture { w, h, filter: 0 }) {
                if let Some(old_name) = self.tex_names.insert(id, gl_tex) {
                    glDeleteTextures(1, &old_name as *const GLuint);
                }
                let _ = old;
            } else {
                self.tex_names.insert(id, gl_tex);
            }
            self.cur_tex = u32::MAX;
            self.uploads += 1;
        }
        true
    }

    /// v1.8.5：释放纹理（异步上传换新 ID 前先删旧纹理，避免复用 ID 时闪出旧图）
    pub fn release_texture(&mut self, id: u32) {
        self.textures.remove(&id);
        if let Some(name) = self.tex_names.remove(&id) {
            unsafe { glDeleteTextures(1, &name as *const GLuint); }
            if self.cur_tex == id { self.cur_tex = u32::MAX; }
        }
    }

    fn bind_texture(&mut self, id: u32, filter: i32) -> bool {
        let Some(name) = self.tex_names.get(&id).copied() else { return false; };
        unsafe {
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, name);
            if self.cur_tex != id || self.cur_tex_filter != filter {
                let f = if filter == 1 { GL_NEAREST } else { GL_LINEAR };
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, f);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, f);
                self.cur_tex = id;
                self.cur_tex_filter = filter;
            }
        }
        true
    }

    pub fn draw_quad_solid(&mut self, color: [f32; 4], alpha: f32, blend: i32, x: f32, y: f32, w: f32, h: f32) {
        if alpha <= 0.001 || w <= 0.0 || h <= 0.0 { return; }
        let poly = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        self.draw_fill_raw(&[&poly], color, alpha, blend, None);
    }

    fn draw_fill_raw(&mut self, subpaths: &[&[[f32; 2]]], color: [f32; 4], alpha: f32, blend: i32, grad: Option<&Gradient>) {
        if alpha <= 0.001 && grad.is_none() { return; }
        let mut minx = f32::MAX; let mut miny = f32::MAX; let mut maxx = f32::MIN; let mut maxy = f32::MIN;
        let mut any = false;
        for sp in subpaths {
            if sp.len() < 3 { continue; }
            any = true;
            for p in sp.iter() {
                if p[0] < minx { minx = p[0]; } if p[0] > maxx { maxx = p[0]; }
                if p[1] < miny { miny = p[1]; } if p[1] > maxy { maxy = p[1]; }
            }
        }
        if !any { return; }
        minx = minx.max(self.clip[0]); miny = miny.max(self.clip[1]);
        maxx = maxx.min(self.clip[2]); maxy = maxy.min(self.clip[3]);
        if maxx - minx < 0.05 || maxy - miny < 0.05 { return; }
        // v1.8.6：单凸子路径直绘，跳过全屏模板清屏 + 模板写入 + 包围盒覆盖（R 指令/圆形/圆弧/圆角框都走这条）
        let mut convex = false;
        if subpaths.len() == 1 && subpaths[0].len() >= 3 {
            let sp = subpaths[0];
            let n = sp.len();
            let mut pos = false; let mut neg = false;
            for i in 0..n {
                let a = sp[i]; let b = sp[(i + 1) % n]; let c = sp[(i + 2) % n];
                let abx = (b[0] - a[0]) as f64; let aby = (b[1] - a[1]) as f64;
                let bcx = (c[0] - b[0]) as f64; let bcy = (c[1] - b[1]) as f64;
                let cr = abx * bcy - aby * bcx;
                if cr > 1e-4 { pos = true; } else if cr < -1e-4 { neg = true; }
                if pos && neg { break; }
            }
            convex = !(pos && neg);
        }
        // v2.0.4：纯色凸路径直接进合批缓冲（不产生单独 draw call）
        if convex && grad.is_none() {
            let sp = subpaths[0];
            self.pts.clear();
            let p0 = sp[0];
            for i in 1..sp.len() - 1 {
                self.pts.extend_from_slice(&[p0[0], p0[1], sp[i][0], sp[i][1], sp[i + 1][0], sp[i + 1][1]]);
            }
            if self.batch_blend != blend { self.flush_batch(); self.batch_blend = blend; }
            self.batch_add(&self.pts.clone(), color, alpha);
            return;
        }
        // v2.0.5：单子路径凹多边形走耳切三角化，成功后同样并入合批（不再走模板缓冲两遍）
        if !convex && grad.is_none() && subpaths.len() == 1 && subpaths[0].len() >= 3 {
            if let Some(tris) = triangulate_simple(subpaths[0]) {
                if self.batch_blend != blend { self.flush_batch(); self.batch_blend = blend; }
                self.batch_add(&tris, color, alpha);
                return;
            }
        }
        self.flush_batch();
        unsafe {
            self.set_blend(blend);
            self.use_fill();
            glUniform2f(self.fill.u_size, self.logical_w, self.logical_h);
            glEnableVertexAttribArray(0);
            glDisableVertexAttribArray(1);
            self.apply_clip();
            if convex {
                if let Some(g) = grad {
                    self.lut_buf.fill(0);
                    let stops = &g.stops;
                    for i in 0..256 {
                        let t = i as f32 / 255.0;
                        let c = sample_stops(stops, t);
                        self.lut_buf[i * 4] = (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        self.lut_buf[i * 4 + 1] = (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        self.lut_buf[i * 4 + 2] = (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        self.lut_buf[i * 4 + 3] = (c[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    }
                    glActiveTexture(GL_TEXTURE1);
                    glBindTexture(GL_TEXTURE_2D, self.lut_tex);
                    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 256, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, self.lut_buf.as_ptr() as *const c_void);
                    glActiveTexture(GL_TEXTURE0);
                    glUniform1i(self.fill.u_lut, 1);
                    glUniform1f(self.fill.u_grad_type, g.gtype as f32);
                    glUniform4f(self.fill.u_grad_p, g.p[0], g.p[1], g.p[2], g.p[3]);
                    glUniform4f(self.fill.u_color, 1.0, 1.0, 1.0, 1.0);
                    glUniform1f(self.fill.u_alpha, alpha);
                } else {
                    glUniform1f(self.fill.u_grad_type, 0.0);
                    glUniform4f(self.fill.u_color, color[0], color[1], color[2], color[3]);
                    glUniform1f(self.fill.u_alpha, alpha);
                }
                let sp = subpaths[0];
                self.pts.clear();
                let p0 = sp[0];
                for i in 1..sp.len() - 1 {
                    self.pts.extend_from_slice(&[p0[0], p0[1], sp[i][0], sp[i][1], sp[i + 1][0], sp[i + 1][1]]);
                }
                glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, self.pts.as_ptr() as *const c_void);
                glDrawArrays(GL_TRIANGLES, 0, (self.pts.len() / 2) as GLsizei);
                self.draw_calls += 1;
                return;
            }
            // 1) 模板写入：三角形扇做非零环绕计数
            glEnable(GL_STENCIL_TEST);
            glColorMask(0, 0, 0, 0);
            glStencilMask(0xFF);
            glStencilFunc(GL_ALWAYS, 0, 0xFF);
            glStencilOpSeparate(GL_FRONT, GL_KEEP, GL_KEEP, GL_INCR_WRAP);
            glStencilOpSeparate(GL_BACK, GL_KEEP, GL_KEEP, GL_DECR_WRAP);
            glClearStencil(0);
            {
                // v1.8.6：模板清屏限定在图形 bbox 的屏幕矩形内（小图形不再按全屏付费）
                let (sx, sy) = self.view_scale();
                let sx0 = ((minx * sx).floor() as i32 - 1).max(0);
                let sy0 = ((miny * sy).floor() as i32 - 1).max(0);
                let sx1 = ((maxx * sx).ceil() as i32 + 1).min(self.surface_w);
                let sy1 = ((maxy * sy).ceil() as i32 + 1).min(self.surface_h);
                glEnable(GL_SCISSOR_TEST);
                glScissor(sx0, (self.surface_h - sy1).max(0), (sx1 - sx0).max(0), (sy1 - sy0).max(0));
                glClear(GL_STENCIL_BUFFER_BIT);
            }
            glUniform1f(self.fill.u_grad_type, 0.0);
            glUniform4f(self.fill.u_color, 0.0, 0.0, 0.0, 0.0);
            glUniform1f(self.fill.u_alpha, 0.0);
            // 逐子路径三角扇（以首点为扇心）
            for sp in subpaths {
                if sp.len() < 3 { continue; }
                self.pts.clear();
                let p0 = sp[0];
                for i in 1..sp.len() - 1 {
                    self.pts.extend_from_slice(&[p0[0], p0[1], sp[i][0], sp[i][1], sp[i + 1][0], sp[i + 1][1]]);
                }
                glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, self.pts.as_ptr() as *const c_void);
                glDrawArrays(GL_TRIANGLES, 0, (self.pts.len() / 2) as GLsizei);
                self.draw_calls += 1;
            }
            // 2) 覆盖包围盒：模板非零处着色
            glColorMask(1, 1, 1, 1);
            glStencilMask(0x00);
            glStencilFunc(GL_NOTEQUAL, 0, 0xFF);
            glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
            if let Some(g) = grad {
                // 生成 256×1 LUT
                self.lut_buf.fill(0);
                let stops = &g.stops;
                for i in 0..256 {
                    let t = i as f32 / 255.0;
                    let c = sample_stops(stops, t);
                    self.lut_buf[i * 4] = (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    self.lut_buf[i * 4 + 1] = (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    self.lut_buf[i * 4 + 2] = (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    self.lut_buf[i * 4 + 3] = (c[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
                glActiveTexture(GL_TEXTURE1);
                glBindTexture(GL_TEXTURE_2D, self.lut_tex);
                glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 256, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, self.lut_buf.as_ptr() as *const c_void);
                glActiveTexture(GL_TEXTURE0);
                glUniform1i(self.fill.u_lut, 1);
                glUniform1f(self.fill.u_grad_type, g.gtype as f32);
                glUniform4f(self.fill.u_grad_p, g.p[0], g.p[1], g.p[2], g.p[3]);
                glUniform4f(self.fill.u_color, 1.0, 1.0, 1.0, 1.0);
                glUniform1f(self.fill.u_alpha, alpha);
            } else {
                glUniform1f(self.fill.u_grad_type, 0.0);
                glUniform4f(self.fill.u_color, color[0], color[1], color[2], color[3]);
                glUniform1f(self.fill.u_alpha, alpha);
            }
            self.pts.clear();
            self.pts.extend_from_slice(&[minx, miny, maxx, miny, minx, maxy, maxx, miny, maxx, maxy, minx, maxy]);
            glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, self.pts.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            self.draw_calls += 1;
            glDisable(GL_STENCIL_TEST);
            glStencilMask(0xFF);
            glStencilFunc(GL_ALWAYS, 0, 0xFF);
            glEnableVertexAttribArray(0);
        }
    }

    pub fn draw_poly(&mut self, sp: &[Vec<[f32; 2]>], color: [f32; 4], alpha: f32, blend: i32, grad: Option<&Gradient>) {
        let refs: Vec<&[[f32; 2]]> = sp.iter().map(|v| v.as_slice()).collect();
        self.draw_fill_raw(&refs, color, alpha, blend, grad);
    }

    pub fn draw_texture_quad(&mut self, id: u32, alpha: f32, blend: i32, filter: i32,
                             p: [[f32; 2]; 4], uv: [[f32; 2]; 4]) {
        self.flush_batch();
        if alpha <= 0.001 { return; }
        if !self.bind_texture(id, filter) { return; }
        // 两个三角形 TL,TR,BL + TR,BR,BL；每顶点 4 float (x,y,u,v)
        let src = [
            p[0][0], p[0][1], uv[0][0], uv[0][1],
            p[1][0], p[1][1], uv[1][0], uv[1][1],
            p[2][0], p[2][1], uv[2][0], uv[2][1],
            p[3][0], p[3][1], uv[3][0], uv[3][1],
        ];
        let order = [0usize, 1, 3, 1, 2, 3];
        let mut verts = [0f32; 24];
        for (k, idx) in order.iter().enumerate() {
            verts[k * 4..k * 4 + 4].copy_from_slice(&src[idx * 4..idx * 4 + 4]);
        }
        unsafe {
            self.set_blend(blend);
            self.use_tex();
            glUniform2f(self.tex.u_size, self.logical_w, self.logical_h);
            glUniform1i(self.tex.u_tex, 0);
            glUniform1f(self.tex.u_alpha, alpha.clamp(0.0, 1.0));
            glEnableVertexAttribArray(0);
            glEnableVertexAttribArray(1);
            let stride = 16;
            glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, stride, verts.as_ptr() as *const c_void);
            glVertexAttribPointer(1, 2, GL_FLOAT, GL_FALSE, stride, verts.as_ptr().add(2) as *const c_void);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            self.draw_calls += 1;
        }
    }

    pub fn draw_stroke(&mut self, sp: &[[f32; 2]], color: [f32; 4], alpha: f32, blend: i32, width: f32, cap: i32) {
        if sp.len() < 2 || alpha <= 0.001 { return; }
        let hw = (width * 0.5).max(0.35);
        self.stroke_buf.clear();
        let mut push_tri = |a: [f32; 2], b: [f32; 2], c: [f32; 2], buf: &mut Vec<f32>| {
            buf.extend_from_slice(&[a[0], a[1], b[0], b[1], c[0], c[1]]);
        };
        let mut last_n = [0.0f32, 0.0];
        for i in 0..sp.len() - 1 {
            let a = sp[i]; let b = sp[i + 1];
            let dx = b[0] - a[0]; let dy = b[1] - a[1];
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-4 { continue; }
            let nx = -dy / len * hw; let ny = dx / len * hw;
            last_n = [nx, ny];
            let p0 = [a[0] + nx, a[1] + ny]; let p1 = [b[0] + nx, b[1] + ny];
            let p2 = [b[0] - nx, b[1] - ny]; let p3 = [a[0] - nx, a[1] - ny];
            push_tri(p0, p1, p3, &mut self.stroke_buf);
            push_tri(p1, p2, p3, &mut self.stroke_buf);
        }
        // 圆角接头：每个内部顶点补一个小圆盘（8 段）
        let segs = 8i32;
        for i in 1..sp.len().saturating_sub(1) {
            let c = sp[i];
            let mut prev = [c[0] + hw, c[1]];
            for k in 1..=segs {
                let ang = std::f32::consts::PI * 2.0 * k as f32 / segs as f32;
                let cur = [c[0] + ang.cos() * hw, c[1] + ang.sin() * hw];
                push_tri(c, prev, cur, &mut self.stroke_buf);
                prev = cur;
            }
        }
        if cap == 1 {
            // 圆头端点
            for idx in [0usize, sp.len() - 1] {
                let c = sp[idx];
                let mut prev = [c[0] + hw, c[1]];
                for k in 1..=segs {
                    let ang = std::f32::consts::PI * 2.0 * k as f32 / segs as f32;
                    let cur = [c[0] + ang.cos() * hw, c[1] + ang.sin() * hw];
                    push_tri(c, prev, cur, &mut self.stroke_buf);
                    prev = cur;
                }
            }
        } else if cap == 2 {
            // 方头：两端补矩形
            for idx in [0usize, sp.len() - 1] {
                let c = sp[idx];
                let other = if idx == 0 { sp[1] } else { sp[sp.len() - 2] };
                let dx = c[0] - other[0]; let dy = c[1] - other[1];
                let len = (dx * dx + dy * dy).sqrt().max(1e-4);
                let ex = dx / len * hw; let ey = dy / len * hw;
                let nx = -dy / len * hw; let ny = dx / len * hw;
                let q0 = [c[0] + nx, c[1] + ny]; let q1 = [c[0] + nx + ex, c[1] + ny + ey];
                let q2 = [c[0] - nx + ex, c[1] - ny + ey]; let q3 = [c[0] - nx, c[1] - ny];
                push_tri(q0, q1, q3, &mut self.stroke_buf);
                push_tri(q1, q2, q3, &mut self.stroke_buf);
            }
        }
        if self.stroke_buf.is_empty() { return; }
        // v2.0.4：描边三角形同样进合批缓冲
        if self.batch_blend != blend { self.flush_batch(); self.batch_blend = blend; }
        let buf = std::mem::take(&mut self.stroke_buf);
        self.batch_add(&buf, color, alpha);
        self.stroke_buf = buf;
        let _ = last_n;
    }

    pub fn clip_push(&mut self, r: [f32; 4]) {
        self.flush_batch();
        self.clip_stack.push(self.clip);
        self.intersect_clip(r);
    }
    pub fn clip_pop(&mut self) {
        self.flush_batch();
        if let Some(c) = self.clip_stack.pop() {
            self.clip = c;
            self.apply_clip();
        }
    }

    /// 渲染一帧文本协议；返回解析到的命令数
    pub fn render_frame(&mut self, frame: &str, sw: i32, sh: i32) -> Result<u32, String> {
        self.set_surface_size(sw, sh);
        let t0 = Instant::now();
        self.draw_calls = 0;
        self.last_ops = 0;
        self.clip_stack.clear();
        unsafe {
            glViewport(0, 0, self.surface_w, self.surface_h);
            glDisable(GL_STENCIL_TEST);
            glDisable(GL_SCISSOR_TEST);
            glColorMask(1, 1, 1, 1);
            glStencilMask(0xFF);
            glClearColor(4.0 / 255.0, 6.0 / 255.0, 5.0 / 255.0, 1.0);
            glClearStencil(0);
            glClear(GL_COLOR_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            self.clip = [0.0, 0.0, self.logical_w, self.logical_h];
            self.cur_blend = -1;
        }
        self.batch_buf.clear();
        self.batch_blend = -1;
        let mut ops = 0u32;
        let mut lines = frame.split('\n');
        for line in lines.by_ref() {
            let line = line.trim();
            if line.is_empty() { continue; }
            let mut it = line.split_whitespace();
            let cmd = it.next().unwrap_or("");
            match cmd {
                "S" => {
                    self.flush_batch();
                    let w: f32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(self.logical_w);
                    let h: f32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(self.logical_h);
                    if w > 0.0 && h > 0.0 {
                        self.logical_w = w; self.logical_h = h;
                        self.clip = [0.0, 0.0, w, h];
                        unsafe {
                            glDisable(GL_SCISSOR_TEST);
                            glViewport(0, 0, self.surface_w, self.surface_h);
                            glClearColor(4.0 / 255.0, 6.0 / 255.0, 5.0 / 255.0, 1.0);
                            glClear(GL_COLOR_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
                        }
                    }
                    ops += 1;
                }
                "R" => {
                    // R r g b a blend x y w h
                    let v = take_nums(&mut it, 9);
                    if v.len() == 9 {
                        self.draw_quad_solid([v[0] as f32 / 255.0, v[1] as f32 / 255.0, v[2] as f32 / 255.0, 1.0],
                                             v[3] as f32 / 255.0, v[4] as i32, v[5], v[6], v[7], v[8]);
                        ops += 1;
                    }
                }
                "F" => {
                    // F r g b a blend nsub [n x y ...]...
                    let r = nextf(&mut it); let g = nextf(&mut it); let b = nextf(&mut it);
                    let a = nextf(&mut it) / 255.0; let blend = nextf(&mut it) as i32;
                    let nsub = nextf(&mut it) as usize;
                    let mut subs: Vec<Vec<[f32; 2]>> = Vec::with_capacity(nsub);
                    for _ in 0..nsub {
                        let n = nextf(&mut it) as usize;
                        let mut sp = Vec::with_capacity(n);
                        for _ in 0..n {
                            let x = nextf(&mut it); let y = nextf(&mut it);
                            sp.push([x, y]);
                        }
                        subs.push(sp);
                    }
                    self.draw_poly(&subs, [r / 255.0, g / 255.0, b / 255.0, 1.0], a, blend, None);
                    ops += 1;
                }
                "G" => {
                    // G blend gtype g0 g1 g2 g3 alphaMul nstops [t r g b sa]... nsub [...]
                    let blend = nextf(&mut it) as i32;
                    let gtype = nextf(&mut it) as i32;
                    let g = [nextf(&mut it), nextf(&mut it), nextf(&mut it), nextf(&mut it)];
                    let alpha_mul = nextf(&mut it);
                    let nstops = nextf(&mut it).max(2.0) as usize;
                    let mut stops = Vec::with_capacity(nstops);
                    for _ in 0..nstops {
                        let t = nextf(&mut it);
                        let r = nextf(&mut it) / 255.0; let gg = nextf(&mut it) / 255.0; let b = nextf(&mut it) / 255.0;
                        let a = nextf(&mut it) / 255.0 * alpha_mul;
                        stops.push((t, [r, gg, b, a]));
                    }
                    // 按 t 排序
                    stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    let grad = Gradient { gtype, p: g, stops };
                    let nsub = nextf(&mut it) as usize;
                    let mut subs: Vec<Vec<[f32; 2]>> = Vec::with_capacity(nsub);
                    for _ in 0..nsub {
                        let n = nextf(&mut it) as usize;
                        let mut sp = Vec::with_capacity(n);
                        for _ in 0..n {
                            let x = nextf(&mut it); let y = nextf(&mut it);
                            sp.push([x, y]);
                        }
                        subs.push(sp);
                    }
                    let refs: Vec<&[[f32; 2]]> = subs.iter().map(|v| v.as_slice()).collect();
                    self.draw_fill_raw(&refs, [1.0, 1.0, 1.0, 1.0], 1.0, blend, Some(&grad));
                    ops += 1;
                }
                "K" => {
                    // K r g b a blend w cap n x y ...
                    let r = nextf(&mut it); let g = nextf(&mut it); let b = nextf(&mut it);
                    let a = nextf(&mut it) / 255.0; let blend = nextf(&mut it) as i32;
                    let w = nextf(&mut it); let cap = nextf(&mut it) as i32;
                    let n = nextf(&mut it) as usize;
                    let mut sp = Vec::with_capacity(n);
                    for _ in 0..n { let x = nextf(&mut it); let y = nextf(&mut it); sp.push([x, y]); }
                    self.draw_stroke(&sp, [r / 255.0, g / 255.0, b / 255.0, 1.0], a, blend, w, cap);
                    ops += 1;
                }
                "T" => {
                    // T texId alpha blend filter x0 y0 x1 y1 x2 y2 x3 y3 u0 v0 u1 v1
                    let id = nextf(&mut it) as u32;
                    let alpha = nextf(&mut it);
                    let blend = nextf(&mut it) as i32;
                    let filter = nextf(&mut it) as i32;
                    let mut p = [[0.0f32; 2]; 4];
                    for i in 0..4 { p[i][0] = nextf(&mut it); p[i][1] = nextf(&mut it); }
                    let u0 = nextf(&mut it); let v0 = nextf(&mut it); let u1 = nextf(&mut it); let v1 = nextf(&mut it);
                    let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
                    self.draw_texture_quad(id, alpha, blend, filter, p, uv);
                    ops += 1;
                }
                "C" => {
                    let x = nextf(&mut it); let y = nextf(&mut it); let x2 = nextf(&mut it); let y2 = nextf(&mut it);
                    self.clip_push([x.min(x2), y.min(y2), x.max(x2), y.max(y2)]);
                    ops += 1;
                }
                "U" => { self.clip_pop(); ops += 1; }
                _ => {}
            }
        }
        self.flush_batch();
        unsafe { glDisable(GL_SCISSOR_TEST); }
        self.frames += 1;
        self.last_ops = ops;
        let _ = t0;
        Ok(ops)
    }

    pub fn reset_textures(&mut self) {
        self.tex_names.clear();
        self.textures.clear();
    }
}

// ------------------------------------------------------------------ 文本协议辅助
fn nextf<'a>(it: &mut impl Iterator<Item = &'a str>) -> f32 {
    it.next().and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0)
}
fn take_nums<'a>(it: &mut impl Iterator<Item = &'a str>, n: usize) -> Vec<f32> {
    let mut v = Vec::with_capacity(n);
    for _ in 0..n { v.push(nextf(it)); }
    v
}
fn sample_stops(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    if stops.is_empty() { return [0.0, 0.0, 0.0, 0.0]; }
    if t <= stops[0].0 { return stops[0].1; }
    if t >= stops[stops.len() - 1].0 { return stops[stops.len() - 1].1; }
    for i in 0..stops.len() - 1 {
        let (t0, c0) = stops[i];
        let (t1, c1) = stops[i + 1];
        if t >= t0 && t <= t1 {
            let k = if (t1 - t0).abs() < 1e-5 { 0.0 } else { (t - t0) / (t1 - t0) };
            return [c0[0] + (c1[0] - c0[0]) * k, c0[1] + (c1[1] - c0[1]) * k,
                    c0[2] + (c1[2] - c0[2]) * k, c0[3] + (c1[3] - c0[3]) * k];
        }
    }
    stops[stops.len() - 1].1
}
unsafe fn cstr_gl(name: GLenum) -> String {
    let p = glGetString(name);
    if p.is_null() { return String::new(); }
    std::ffi::CStr::from_ptr(p).to_string_lossy().to_string()
}

// ------------------------------------------------------------------ EGL context
struct EglCtx {
    dpy: EGLDisplay,
    surf: EGLSurface,
    ctx: EGLContext,
    window: *mut c_void,
    width: i32,
    height: i32,
}

impl Drop for EglCtx {
    fn drop(&mut self) {
        unsafe {
            eglMakeCurrent(self.dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
            if !self.surf.is_null() { eglDestroySurface(self.dpy, self.surf); }
            if !self.ctx.is_null() { eglDestroyContext(self.dpy, self.ctx); }
            if !self.dpy.is_null() { eglTerminate(self.dpy); }
            if !self.window.is_null() {
                #[cfg(target_os = "android")]
                {
                    extern "C" { fn ANativeWindow_release(window: *mut c_void); }
                    ANativeWindow_release(self.window);
                }
            }
        }
    }
}

fn egl_err_str() -> String {
    unsafe { format!("EGL error 0x{:04x}", eglGetError()) }
}

unsafe fn choose_config(dpy: EGLDisplay, surface_bit: EGLint) -> Result<EGLConfig, String> {
    // v1.8.6：默认不开 2x MSAA（固定 0.5× 缓冲再由合成器放大，MSAA 只会抬升模板清屏/混合带宽）
    let attempts = [
        vec![
            EGL_SURFACE_TYPE, surface_bit, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
            EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
            EGL_STENCIL_SIZE, 8, EGL_DEPTH_SIZE, 0, EGL_NONE,
        ],
        vec![
            EGL_SURFACE_TYPE, surface_bit, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
            EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
            EGL_STENCIL_SIZE, 8, EGL_DEPTH_SIZE, 0,
            EGL_SAMPLE_BUFFERS, 1, EGL_SAMPLES, 2, EGL_NONE,
        ],
    ];
    for attrs in attempts {
        let mut cfg: EGLConfig = std::ptr::null_mut();
        let mut num: EGLint = 0;
        let ok = eglChooseConfig(dpy, attrs.as_ptr(), &mut cfg, 1, &mut num);
        if ok != 0 && num > 0 && !cfg.is_null() { return Ok(cfg); }
    }
    Err(format!("eglChooseConfig 无可用配置（需要 stencil8） {}", egl_err_str()))
}

unsafe fn create_egl_common(surface_bit: EGLint, window: *mut c_void, pb_w: i32, pb_h: i32) -> Result<EglCtx, String> {
    let dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if dpy.is_null() { return Err("eglGetDisplay 失败".into()); }
    let mut maj: EGLint = 0; let mut min: EGLint = 0;
    if eglInitialize(dpy, &mut maj, &mut min) == 0 {
        return Err(format!("eglInitialize 失败 {}", egl_err_str()));
    }
    let cfg = match choose_config(dpy, surface_bit) {
        Ok(c) => c,
        Err(e) => { eglTerminate(dpy); return Err(e); }
    };
    let ctx_attrs = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
    let ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attrs.as_ptr());
    if ctx.is_null() { eglTerminate(dpy); return Err(format!("eglCreateContext 失败 {}", egl_err_str())); }
    let surf = if window.is_null() {
        let attrs = [EGL_WIDTH, pb_w.max(1), EGL_HEIGHT, pb_h.max(1), EGL_NONE];
        eglCreatePbufferSurface(dpy, cfg, attrs.as_ptr())
    } else {
        let attrs = [EGL_NONE];
        eglCreateWindowSurface(dpy, cfg, window, attrs.as_ptr())
    };
    if surf.is_null() {
        eglDestroyContext(dpy, ctx);
        eglTerminate(dpy);
        return Err(format!("eglCreate*Surface 失败 {}", egl_err_str()));
    }
    if eglMakeCurrent(dpy, surf, surf, ctx) == 0 {
        eglDestroySurface(dpy, surf);
        eglDestroyContext(dpy, ctx);
        eglTerminate(dpy);
        return Err(format!("eglMakeCurrent 失败 {}", egl_err_str()));
    }
    let _ = eglSwapInterval(dpy, 1);
    Ok(EglCtx { dpy, surf, ctx, window, width: pb_w, height: pb_h })
}

fn create_egl_window(window: *mut c_void) -> Result<EglCtx, String> {
    unsafe { create_egl_common(EGL_WINDOW_BIT, window, 0, 0) }
}
fn create_egl_pbuffer(w: i32, h: i32) -> Result<EglCtx, String> {
    unsafe { create_egl_common(EGL_PBUFFER_BIT, std::ptr::null_mut(), w, h) }
}
impl EglCtx {
    fn query_size(&mut self) -> (i32, i32) {
        unsafe {
            let mut w: EGLint = 0; let mut h: EGLint = 0;
            if eglQuerySurface(self.dpy, self.surf, EGL_WIDTH, &mut w) != 0
                && eglQuerySurface(self.dpy, self.surf, EGL_HEIGHT, &mut h) != 0
                && w > 0 && h > 0 {
                self.width = w; self.height = h;
            }
            (self.width.max(1), self.height.max(1))
        }
    }
    fn swap(&self) -> bool {
        unsafe { eglSwapBuffers(self.dpy, self.surf) != 0 }
    }
}

// ------------------------------------------------------------------ 帧/纹理队列 + GL 线程
pub struct TexUpload {
    pub id: u32,
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u8>,
    pub release: bool,
}

struct Queue {
    uploads: Vec<TexUpload>,
    frame: Option<String>,
    stop: bool,
    window: usize,
    sw: i32,
    sh: i32,
    gen: u32,
    rendered: u64,
    dropped: u64,
    last_ms: f32,
    draw_calls: u32,
    ops: u32,
    error: String,
    gl: String,
    frame_bytes: usize,
}

impl Default for Queue {
    fn default() -> Self {
        Queue {
            uploads: Vec::new(), frame: None, stop: false, window: 0, sw: 0, sh: 0, gen: 0,
            rendered: 0, dropped: 0, last_ms: 0.0, draw_calls: 0, ops: 0,
            error: String::new(), gl: String::new(), frame_bytes: 0,
        }
    }
}

struct Hub {
    shared: Option<Arc<(Mutex<Queue>, Condvar)>>,
    join: Option<JoinHandle<()>>,
    ready: bool,
    gen: u32,
    renderer_available: bool,
}

impl Default for Hub {
    fn default() -> Self {
        Hub { shared: None, join: None, ready: false, gen: 0, renderer_available: true }
    }
}

static HUB: OnceLock<Mutex<Hub>> = OnceLock::new();
fn hub() -> &'static Mutex<Hub> { HUB.get_or_init(|| Mutex::new(Hub::default())) }

fn gl_thread(shared: Arc<(Mutex<Queue>, Condvar)>) {
    let (lock, cv) = &*shared;
    let (window_ptr, init_sw, init_sh) = {
        let q = lock.lock().unwrap();
        (q.window as *mut c_void, q.sw, q.sh)
    };
    let mut egl = match create_egl_window(window_ptr) {
        Ok(e) => e,
        Err(e) => {
            {
                let mut q = lock.lock().unwrap();
                q.error = format!("EGL 初始化失败: {e}");
            }
            let mut h = hub().lock().unwrap();
            h.ready = false;
            h.renderer_available = false;
            return;
        }
    };
    let (mut sw, mut sh) = egl.query_size();
    if sw <= 1 || sh <= 1 { sw = init_sw.max(2); sh = init_sh.max(2); }
    let mut renderer = match GlRenderer::new(sw, sh) {
        Ok(r) => r,
        Err(e) => {
            { let mut q = lock.lock().unwrap(); q.error = format!("GL 初始化失败: {e}"); }
            let mut h = hub().lock().unwrap();
            h.ready = false;
            h.renderer_available = false;
            return;
        }
    };
    let gl_desc = format!("{} | {}", renderer.gl_renderer, renderer.gl_version);
    let my_gen = {
        let mut h = hub().lock().unwrap();
        h.gen += 1;
        h.ready = true;
        h.renderer_available = true;
        let g = h.gen;
        let mut q = lock.lock().unwrap();
        q.gen = g;
        q.gl = gl_desc;
        g
    };
    let _ = my_gen;
    loop {
        // v2.0.3：每拍最多消费 1 个纹理上传（原实现一次上传队列里全部纹理，多张 1.6MB 纹理会把单帧预算打爆）；
        // 其余留在队列里后续拍继续，画面最多晚 1~2 帧。
        let (upload, frame_opt) = {
            let mut q = lock.lock().unwrap();
            while q.uploads.is_empty() && q.frame.is_none() && !q.stop {
                q = cv.wait(q).unwrap();
            }
            if q.stop { break; }
            let up = if q.uploads.is_empty() { None } else { Some(q.uploads.remove(0)) };
            let fr = q.frame.take();
            (up, fr)
        };
        if let Some(u) = upload {
            if u.release { renderer.release_texture(u.id); }
            else { renderer.upload_texture(u.id, u.w, u.h, &u.pixels); }
        }
        if let Some(frame) = frame_opt {
            let t0 = Instant::now();
            let (nw, nh) = egl.query_size();
            sw = nw; sh = nh;
            let res = renderer.render_frame(&frame, sw, sh);
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            let mut ok = false;
            if res.is_ok() {
                ok = egl.swap();
            }
            let mut q = lock.lock().unwrap();
            q.last_ms = ms;
            q.draw_calls = renderer.draw_calls;
            q.ops = renderer.last_ops;
            q.frame_bytes = frame.len();
            if let Err(e) = res {
                q.error = e;
            } else if !ok {
                q.error = format!("eglSwapBuffers 失败 {}", egl_err_str());
            } else {
                q.rendered += 1;
                q.error.clear();
            }
            drop(q);
            let _ = ms;
        }
    }
    {
        let mut h = hub().lock().unwrap();
        h.ready = false;
    }
    drop(renderer);
    drop(egl);
}

pub fn gl_surface_created(window: usize, w: i32, h: i32) -> bool {
    gl_surface_destroyed();
    let shared = Arc::new((Mutex::new(Queue { window, sw: w, sh: h, ..Default::default() }), Condvar::new()));
    let shared2 = shared.clone();
    let join = thread::Builder::new().name("lv-gl-render".into()).spawn(move || gl_thread(shared2));
    match join {
        Ok(j) => {
            let mut h = hub().lock().unwrap();
            h.shared = Some(shared);
            h.join = Some(j);
            h.ready = false;
            true
        }
        Err(e) => {
            eprintln!("[LVGL] spawn gl thread failed: {e}");
            false
        }
    }
}

pub fn gl_surface_resize(w: i32, h: i32) {
    let shared_opt = { hub().lock().unwrap().shared.clone() };
    if let Some(shared) = shared_opt {
        let mut q = shared.0.lock().unwrap();
        q.sw = w.max(1); q.sh = h.max(1);
    }
}

pub fn gl_surface_destroyed() {
    let (shared_opt, join_opt) = {
        let mut h = hub().lock().unwrap();
        h.ready = false;
        (h.shared.take(), h.join.take())
    };
    if let Some(shared) = shared_opt {
        let (lock, cv) = &*shared;
        if let Ok(mut q) = lock.lock() { q.stop = true; q.frame = None; q.uploads.clear(); cv.notify_all(); }
    }
    if let Some(j) = join_opt { let _ = j.join(); }
}

pub fn gl_upload_tex(id: u32, w: i32, h: i32, pixels: Vec<u8>) -> bool {
    let shared_opt = { hub().lock().unwrap().shared.clone() };
    if let Some(shared) = shared_opt {
        if let Ok(mut q) = shared.0.lock() {
            if q.uploads.len() < 128 {
                q.uploads.push(TexUpload { id, w, h, pixels, release: false });
                return true;
            }
        }
    }
    false
}

pub fn gl_release_tex(id: u32) -> bool {
    let shared_opt = { hub().lock().unwrap().shared.clone() };
    if let Some(shared) = shared_opt {
        if let Ok(mut q) = shared.0.lock() {
            if !q.stop && q.uploads.len() < 128 {
                q.uploads.push(TexUpload { id, w: 0, h: 0, pixels: Vec::new(), release: true });
                shared.1.notify_one();
                return true;
            }
        }
    }
    false
}

pub fn gl_submit_frame(frame: String) -> bool {
    let shared_opt = { hub().lock().unwrap().shared.clone() };
    if let Some(shared) = shared_opt {
        let (lock, cv) = &*shared;
        if let Ok(mut q) = lock.lock() {
            if !q.stop {
                if q.frame.is_some() { q.dropped += 1; }
                q.frame = Some(frame);
                cv.notify_one();
                return true;
            }
        }
    }
    false
}

pub fn gl_ready() -> bool {
    hub().lock().map(|h| h.ready).unwrap_or(false)
}
pub fn gl_generation() -> i32 {
    hub().lock().map(|h| h.gen as i32).unwrap_or(0)
}
pub fn gl_renderer_available() -> bool {
    hub().lock().map(|h| h.renderer_available).unwrap_or(true)
}
pub fn gl_set_renderer_available(v: bool) {
    if let Ok(mut h) = hub().lock() { h.renderer_available = v; }
}

fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            _ => o.push(ch),
        }
    }
    o
}

pub fn gl_stats_json() -> String {
    let h = hub().lock().unwrap();
    let (ready, gen) = (h.ready, h.gen);
    let shared = h.shared.clone();
    drop(h);
    let (rendered, dropped, last_ms, draw_calls, ops, error, gl, bytes) = if let Some(sh) = shared {
        let q = sh.0.lock().unwrap();
        (q.rendered, q.dropped, q.last_ms, q.draw_calls, q.ops, q.error.clone(), q.gl.clone(), q.frame_bytes)
    } else {
        (0, 0, 0.0, 0, 0, String::new(), String::new(), 0)
    };
    format!(
        "{{\"ready\":{},\"gen\":{},\"rendered\":{},\"dropped\":{},\"lastMs\":{:.3},\"drawCalls\":{},\"ops\":{},\"frameBytes\":{},\"gl\":\"{}\",\"error\":\"{}\",\"backend\":\"lvgl-rust\"}}",
        ready, gen, rendered, dropped, last_ms, draw_calls, ops, bytes, json_escape(&gl), json_escape(&error)
    )
}

// ------------------------------------------------------------------ 宿主机离线测试辅助
/// 创建 EGL pbuffer 渲染目标并在当前线程激活上下文
pub struct HostSurface {
    egl: EglCtx,
    pub w: i32,
    pub h: i32,
}
impl HostSurface {
    pub fn new(w: i32, h: i32) -> Result<Self, String> {
        let egl = create_egl_pbuffer(w, h)?;
        Ok(HostSurface { egl, w, h })
    }
    pub fn swap(&self) {}
    pub fn read_pixels_rgba(&self) -> Vec<u8> {
        let mut buf = vec![0u8; (self.w * self.h * 4) as usize];
        unsafe {
            glPixelStorei(0x0D05 /* GL_PACK_ALIGNMENT */, 1);
            glReadPixels(0, 0, self.w, self.h, GL_RGBA, GL_UNSIGNED_BYTE, buf.as_mut_ptr() as *mut c_void);
        }
        // GL 行序自下而上 → 翻成自上而下
        let row = (self.w * 4) as usize;
        let mut out = vec![0u8; buf.len()];
        for y in 0..self.h as usize {
            let src = (self.h as usize - 1 - y) * row;
            out[y * row..(y + 1) * row].copy_from_slice(&buf[src..src + row]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn gl_smoke_offscreen() {
        let surf = match HostSurface::new(320, 180) {
            Ok(s) => s,
            Err(e) => { eprintln!("skip host EGL test (no EGL display): {e}"); return; }
        };
        let mut r = GlRenderer::new(320, 180).expect("renderer init");
        assert!(r.gl_version.contains("OpenGL ES"));
        // 2×2 纯红 premult 纹理
        let tex = vec![255u8, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255];
        assert!(r.upload_texture(7, 2, 2, &tex));
        let frame = "\
S 320 180
R 0 0 255 255 0 0 0 320 180
C 0 0 320 180
F 0 255 0 255 0 1 4 40 40 120 40 120 120 40 120
G 0 1 0 0 320 0 1 2 0 255 0 0 255 1 0 255 0 255 1 4 180 40 280 40 280 120 180 120
K 255 255 255 255 0 6 1 2 40 150 280 150
T 7 0.5 0 0 240 10 300 10 300 30 240 30 0 0 1 1
U
E
";
        let ops = r.render_frame(frame, 320, 180).expect("render");
        assert!(ops >= 6, "ops={ops}");
        surf.swap();
        let buf = surf.read_pixels_rgba();
        // 背景蓝
        let bg = px(&buf, 320, 2, 2);
        assert!(bg[2] > 200 && bg[0] < 30, "bg={bg:?}");
        // 绿色方框内部
        let g = px(&buf, 320, 80, 80);
        assert!(g[1] > 220 && g[0] < 40, "green={g:?}");
        // 半透明红色纹理叠在蓝底上 → 紫（红+蓝）
        let t = px(&buf, 320, 270, 20);
        assert!(t[0] > 100 && t[2] > 100 && t[1] < 40, "tex blend={t:?}");
        // 白色描边
        let k = px(&buf, 320, 160, 150);
        assert!(k[0] > 200 && k[1] > 200 && k[2] > 200, "stroke={k:?}");
        // 渐变（左红右绿 → 中间偏黄/暗）
        let grad = px(&buf, 320, 230, 80);
        assert!(grad[0] > 60 && grad[1] > 60, "grad={grad:?}");
    }

    #[test]
    fn gl_compound_hole() {
        let surf = match HostSurface::new(120, 120) {
            Ok(s) => s,
            Err(_) => return,
        };
        let mut r = GlRenderer::new(120, 120).unwrap();
        // 外框顺时针 + 内框逆时针 → 非零环绕形成孔洞
        let frame = "\
S 120 120
R 0 0 0 255 0 0 0 120 120
F 255 0 0 255 0 2 4 10 10 110 10 110 110 10 110 4 40 40 40 80 80 80 80 40
";
        r.render_frame(frame, 120, 120).unwrap();
        let buf = surf.read_pixels_rgba();
        let ring = px(&buf, 120, 25, 25);
        let hole = px(&buf, 120, 60, 60);
        assert!(ring[0] > 220 && ring[1] < 30, "ring={ring:?}");
        assert!(hole[0] < 30 && hole[1] < 30, "hole={hole:?}");
    }

    /// 宿主机回归：读取 JS mock 捕获的一帧协议流 + 对应纹理（PNG 解码后的 premult RGBA raw），用同一份 GLES 代码离屏渲染成 PPM
    #[test]
    fn gl_capture_file_render() {
        let frame_path = match std::env::var("LV_CAPTURE") { Ok(v) if !v.is_empty() => v, _ => { eprintln!("skip capture render (LV_CAPTURE not set)"); return; } };
        let tex_dir = std::env::var("LV_TEX_DIR").unwrap_or_else(|_| "/tmp/cap_tex_raw".into());
        let out_ppm = std::env::var("LV_OUT_PPM").unwrap_or_else(|_| "/tmp/cap_out.ppm".into());
        let frame = std::fs::read_to_string(&frame_path).expect("read frame");
        let first = frame.lines().next().unwrap_or("");
        let mut it = first.split_whitespace();
        let _s = it.next(); let w: i32 = it.next().unwrap_or("0").parse().unwrap_or(0); let h: i32 = it.next().unwrap_or("0").parse().unwrap_or(0);
        assert!(w > 0 && h > 0, "bad S line: {first}");
        let surf = match HostSurface::new(w, h) { Ok(s) => s, Err(e) => { eprintln!("skip capture (no EGL): {e}"); return; } };
        let mut r = GlRenderer::new(w, h).expect("renderer init");
        let mut ntex = 0;
        for ent in std::fs::read_dir(&tex_dir).unwrap_or_else(|_| std::fs::create_dir_all(&tex_dir).map(|_| std::fs::read_dir(&tex_dir).unwrap()).unwrap()) {
            let path = ent.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("raw") { continue; }
            let id: u32 = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok()).unwrap_or(0);
            let data = std::fs::read(&path).unwrap();
            if data.len() < 8 { continue; }
            let tw = i32::from_le_bytes(data[0..4].try_into().unwrap());
            let th = i32::from_le_bytes(data[4..8].try_into().unwrap());
            if tw <= 0 || th <= 0 || data.len() < 8 + (tw * th * 4) as usize { continue; }
            assert!(r.upload_texture(id, tw, th, &data[8..8 + (tw * th * 4) as usize]), "upload tex {id}");
            ntex += 1;
        }
        let ops = r.render_frame(&frame, w, h).expect("render capture");
        let buf = surf.read_pixels_rgba();
        let mut out = format!("P6\n{} {}\n255\n", w, h).into_bytes();
        for i in 0..(w * h) as usize { out.push(buf[i * 4]); out.push(buf[i * 4 + 1]); out.push(buf[i * 4 + 2]); }
        std::fs::write(&out_ppm, &out).unwrap();
        eprintln!("capture rendered: {}x{} tex={} ops={} -> {}", w, h, ntex, ops, out_ppm);
        assert!(ops >= 5 && ntex >= 1);
    }
}
