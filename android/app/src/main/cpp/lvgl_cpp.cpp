// ============================================================================
// 血羔晚祷 · LAMB VESPERS —— LVEngine v2.0.1 C++17 多线程 OpenGL ES 2.0 渲染器
// ----------------------------------------------------------------------------
// 与 Rust 渲染器（rust/lvengine/src/glrender.rs）并存，作为 APK 的第二条原生
// GPU 渲染后端（默认 auto 优先选用，可在设置里切换「C++ 多线程 / Rust GLES」）。
//
// 多线程管线：
//   1) JS/WebView 线程：nativeCppGlFrame 提交文本协议帧（只入邮箱，不阻塞渲染）
//   2) Pipeline 线程：取最新帧拆行，分块派发给 Worker 池
//   3) Worker 池（2~4 线程）：并行解析指令、生成三角扇/描边几何、渐变 LUT、裁剪/包围盒
//   4) GL 渲染线程：独占 EGL 上下文 + GLES2，消费准备好的帧，用 VBO 提交 GPU 并 swap
//   纹理队列在 GL 线程批量上传；帧/纹理邮箱均为「最新优先」，旧帧计数丢弃。
//
// 支持协议：S/R/F/G/K/T/C/U（与 Rust glrender.rs 完全一致）
//   F：凸多边形直绘（无模板清屏）；凹/复合路径走模板非零环绕；G：256×1 渐变 LUT（线性/径向）
//   K：描边四边形 + 圆角接头/线帽；T：纹理四边形（预乘 alpha，source-over/lighter/screen）
//   C/U：逻辑坐标 scissor 栈
// 宿主机（LVGL_HOST_TEST）可用同一份 GlRenderer 离屏 EGL pbuffer 做像素回归。
// ============================================================================

#ifdef __ANDROID__
#include <jni.h>
#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <android/log.h>
#define LVLOG(...) __android_log_print(ANDROID_LOG_INFO, "LVGLCPP", __VA_ARGS__)
#else
#define LVLOG(...) ((void)0)
#endif

#include <EGL/egl.h>
#include <GLES2/gl2.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <utility>
#include <vector>

#define LVGL_CPP_VERSION "2.0.10"

namespace lvgl {

// ------------------------------------------------------------------ shaders
static const char* VS_FILL =
    "attribute vec2 aPos;\n"
    "uniform vec2 uSize;\n"
    "varying vec2 vPos;\n"
    "void main(){\n"
    "  vPos = aPos;\n"
    "  vec2 p = aPos / uSize * 2.0 - 1.0;\n"
    "  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);\n"
    "}\n";
static const char* FS_FILL =
    "#ifdef GL_FRAGMENT_PRECISION_HIGH\n"
    "precision highp float;\n"
    "#else\n"
    "precision mediump float;\n"
    "#endif\n"
    "varying vec2 vPos;\n"
    "uniform vec4 uColor;\n"
    "uniform float uAlpha;\n"
    "uniform float uGradType;\n"
    "uniform vec4 uGradP;\n"
    "uniform sampler2D uLut;\n"
    "void main(){\n"
    "  vec4 c = uColor;\n"
    "  if (uGradType > 0.5) {\n"
    "    float t;\n"
    "    if (uGradType < 1.5) {\n"
    "      vec2 d = uGradP.zw - uGradP.xy;\n"
    "      float dl = max(length(d), 0.0001);\n"
    "      t = dot(vPos - uGradP.xy, d / dl) / dl;\n"
    "    } else {\n"
    "      float r0 = uGradP.z;\n"
    "      float r1 = max(uGradP.w, r0 + 0.001);\n"
    "      t = (length(vPos - uGradP.xy) - r0) / (r1 - r0);\n"
    "    }\n"
    "    t = clamp(t, 0.0, 1.0);\n"
    "    c = texture2D(uLut, vec2(t, 0.5));\n"
    "  }\n"
    "  float a = c.a * uAlpha;\n"
    "  gl_FragColor = vec4(c.rgb * a, a);\n"
    "}\n";
static const char* VS_BATCH =
    "attribute vec2 aPos;\n"
    "attribute vec4 aColor;\n"
    "uniform vec2 uSize;\n"
    "varying vec4 vColor;\n"
    "void main(){\n"
    "  vColor = aColor;\n"
    "  vec2 p = aPos / uSize * 2.0 - 1.0;\n"
    "  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);\n"
    "}\n";
// v2.0.4：顶点色合批 —— 纯色填充/描边/矩形全部合并进一个 VBO 一次 draw call（顶点色已预乘 alpha）
static const char* FS_BATCH =
    "precision mediump float;\n"
    "varying vec4 vColor;\n"
    "void main(){\n"
    "  gl_FragColor = vColor;\n"
    "}\n";
static const char* VS_TEX =
    "attribute vec2 aPos;\n"
    "attribute vec2 aUV;\n"
    "uniform vec2 uSize;\n"
    "varying vec2 vUV;\n"
    "void main(){\n"
    "  vUV = aUV;\n"
    "  vec2 p = aPos / uSize * 2.0 - 1.0;\n"
    "  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);\n"
    "}\n";
static const char* FS_TEX =
    "precision mediump float;\n"
    "varying vec2 vUV;\n"
    "uniform sampler2D uTex;\n"
    "uniform float uAlpha;\n"
    "void main(){\n"
    "  vec4 c = texture2D(uTex, vUV);\n"
    "  float a = c.a * uAlpha;\n"
    "  gl_FragColor = vec4(c.rgb * uAlpha, a);\n"
    "}\n";

// ------------------------------------------------------------------ prepared frame
enum CmdType : uint8_t { CMD_START = 0, CMD_RECT, CMD_FILL, CMD_GRAD, CMD_STROKE, CMD_TEX, CMD_CLIP, CMD_CLIP_POP };

struct PreparedCmd {
    CmdType type = CMD_RECT;
    int blend = 0;
    int cap = 0;
    int filter = 0;
    int gtype = 0;
    uint32_t texId = 0;
    float color[3] = {1.f, 1.f, 1.f};
    float alpha = 1.f;
    float bbox[4] = {0, 0, 0, 0};   // x0 y0 x1 y1
    float grad[4] = {0, 0, 0, 0};
    float clip[4] = {0, 0, 0, 0};
    float logicalW = 0.f, logicalH = 0.f;
    std::vector<float> verts;       // fill/stroke triangles (x,y)*3
    bool convex = false;            // v1.8.6：单一凸子路径，可跳过模板缓冲直绘
    bool triangulated = false;      // v2.0.5：凹单路径已用耳切法三角化，可并入合批（省掉模板缓冲 2 遍）
    std::vector<uint8_t> lut;       // gradient 256*4 RGBA
    std::array<float, 24> texVerts{}; // 6 vertices * (x,y,u,v)
};

struct PreparedFrame {
    std::vector<PreparedCmd> cmds;
    uint32_t ops = 0;
    int workerThreads = 0;
    float parseMs = 0.f;
    float prepMs = 0.f;
};

// ------------------------------------------------------------------ parsing helpers
static inline float clampf(float v, float a, float b) { return v < a ? a : (v > b ? b : v); }

struct LineCursor {
    const char* p;
    const char* end;
    inline void skip() {
        while (p < end && (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n')) ++p;
    }
    inline float nextF() {
        skip();
        if (p >= end) return 0.f;
        char* e = nullptr;
        float v = std::strtof(p, &e);
        if (e == p) { ++p; return 0.f; }
        p = e;
        return v;
    }
    inline bool nextCmd(char& out) {
        skip();
        if (p >= end) return false;
        out = *p++;
        return true;
    }
};

struct Stop { float t; float c[4]; };
static void sampleStops(const std::vector<Stop>& stops, float t, float out[4]) {
    out[0] = out[1] = out[2] = out[3] = 0.f;
    if (stops.empty()) return;
    if (t <= stops.front().t) { std::memcpy(out, stops.front().c, 16); return; }
    if (t >= stops.back().t) { std::memcpy(out, stops.back().c, 16); return; }
    for (size_t i = 0; i + 1 < stops.size(); ++i) {
        float t0 = stops[i].t, t1 = stops[i + 1].t;
        if (t >= t0 && t <= t1) {
            float k = (std::fabs(t1 - t0) < 1e-5f) ? 0.f : (t - t0) / (t1 - t0);
            for (int j = 0; j < 4; ++j) out[j] = stops[i].c[j] + (stops[i + 1].c[j] - stops[i].c[j]) * k;
            return;
        }
    }
    std::memcpy(out, stops.back().c, 16);
}
static uint8_t toU8(float v) {
    v = clampf(v, 0.f, 1.f) * 255.f + 0.5f;
    return (uint8_t)(int)v;
}

// v2.0.5：简单凹多边形耳切三角化（返回同向三角形列表；自交/退化/带孔路径返回 false 由模板缓冲兜底）
static bool triangulateSimple(const std::vector<std::pair<float, float>>& sp, std::vector<float>& out) {
    const size_t n = sp.size();
    if (n < 3) return false;
    double area2 = 0.0;
    for (size_t i = 0; i < n; ++i) {
        const auto& a = sp[i];
        const auto& b = sp[(i + 1) % n];
        area2 += (double)a.first * b.second - (double)b.first * a.second;
    }
    if (std::fabs(area2) < 1e-6) return false;
    const double orient = area2 > 0.0 ? 1.0 : -1.0;
    std::vector<int> idx(n);
    for (size_t i = 0; i < n; ++i) idx[i] = (int)i;
    auto cross = [&](const std::pair<float, float>& a, const std::pair<float, float>& b,
                     const std::pair<float, float>& c) -> double {
        return ((double)b.first - a.first) * ((double)c.second - b.second) -
               ((double)b.second - a.second) * ((double)c.first - b.first);
    };
    auto inTri = [&](const std::pair<float, float>& a, const std::pair<float, float>& b,
                     const std::pair<float, float>& c, const std::pair<float, float>& p) -> bool {
        double d1 = (((double)b.first - a.first) * ((double)p.second - a.second) -
                     ((double)b.second - a.second) * ((double)p.first - a.first)) * orient;
        double d2 = (((double)c.first - b.first) * ((double)p.second - b.second) -
                     ((double)c.second - b.second) * ((double)p.first - b.first)) * orient;
        double d3 = (((double)a.first - c.first) * ((double)p.second - c.second) -
                     ((double)a.second - c.second) * ((double)p.first - c.first)) * orient;
        return d1 >= -1e-9 && d2 >= -1e-9 && d3 >= -1e-9;
    };
    std::vector<float> tris;
    tris.reserve((n - 2) * 6);
    size_t guard = 0, limit = n * n + 8;
    while (idx.size() > 3 && guard++ < limit) {
        bool earFound = false;
        const size_t m = idx.size();
        for (size_t i = 0; i < m; ++i) {
            int ia = idx[(i + m - 1) % m], ib = idx[i], ic = idx[(i + 1) % m];
            const auto& a = sp[ia]; const auto& b = sp[ib]; const auto& c = sp[ic];
            if (cross(a, b, c) * orient <= 1e-7) continue;   // 凹点/共线点不是耳朵
            bool contains = false;
            for (size_t j = 0; j < m; ++j) {
                int ip = idx[j];
                if (ip == ia || ip == ib || ip == ic) continue;
                const auto& p = sp[ip];
                // 跳过与耳朵三点重合的重复点
                if ((p.first == a.first && p.second == a.second) ||
                    (p.first == b.first && p.second == b.second) ||
                    (p.first == c.first && p.second == c.second)) continue;
                if (inTri(a, b, c, p)) { contains = true; break; }
            }
            if (contains) continue;
            tris.push_back(a.first); tris.push_back(a.second);
            tris.push_back(b.first); tris.push_back(b.second);
            tris.push_back(c.first); tris.push_back(c.second);
            idx.erase(idx.begin() + (long)i);
            earFound = true;
            break;
        }
        if (!earFound) return false;   // 自交或退化：回退模板缓冲
    }
    if (idx.size() == 3) {
        const auto& a = sp[idx[0]]; const auto& b = sp[idx[1]]; const auto& c = sp[idx[2]];
        tris.push_back(a.first); tris.push_back(a.second);
        tris.push_back(b.first); tris.push_back(b.second);
        tris.push_back(c.first); tris.push_back(c.second);
    }
    if (tris.size() != (n - 2) * 6) return false;
    out.swap(tris);
    return true;
}

// Build triangle fan for subpaths + bbox. Returns false if no valid subpath (>=3 pts)
static bool buildFillGeometry(const std::vector<std::vector<std::pair<float, float>>>& subs,
                              std::vector<float>& verts, float bbox[4], bool* convexOut = nullptr,
                              bool* triOut = nullptr) {
    if (triOut) *triOut = false;
    bool any = false;
    float minx = 1e30f, miny = 1e30f, maxx = -1e30f, maxy = -1e30f;
    for (const auto& sp : subs) {
        if (sp.size() < 3) continue;
        any = true;
        for (const auto& pt : sp) {
            if (pt.first < minx) minx = pt.first;
            if (pt.first > maxx) maxx = pt.first;
            if (pt.second < miny) miny = pt.second;
            if (pt.second > maxy) maxy = pt.second;
        }
    }
    if (!any) return false;
    bbox[0] = minx; bbox[1] = miny; bbox[2] = maxx; bbox[3] = maxy;
    if (convexOut) {
        // v1.8.6：单子路径且所有相邻边叉积同号（允许共线）即为凸多边形；扇形三角化不会重叠，
        // 可直接画三角形，省掉一次全屏模板清屏 + 模板写入 + 覆写包围盒。
        bool conv = false;
        if (subs.size() == 1 && subs[0].size() >= 3) {
            const auto& sp = subs[0];
            bool pos = false, neg = false;
            const size_t n = sp.size();
            for (size_t i = 0; i < n; ++i) {
                const auto& a = sp[i];
                const auto& b = sp[(i + 1) % n];
                const auto& c = sp[(i + 2) % n];
                double abx = (double)b.first - a.first, aby = (double)b.second - a.second;
                double bcx = (double)c.first - b.first, bcy = (double)c.second - b.second;
                double cr = abx * bcy - aby * bcx;
                if (cr > 1e-4) pos = true;
                else if (cr < -1e-4) neg = true;
                if (pos && neg) break;
            }
            conv = !(pos && neg);
        }
        *convexOut = conv;
        // v2.0.5：单子路径凹多边形走耳切三角化，成功时直接产出可合批的三角形，不再进模板缓冲
        if (!conv && subs.size() == 1 && subs[0].size() >= 3) {
            if (triangulateSimple(subs[0], verts)) { if (triOut) *triOut = true; return true; }
        }
    }
    size_t total = 0;
    for (const auto& sp : subs) if (sp.size() >= 3) total += (sp.size() - 2) * 6;
    verts.reserve(total);
    for (const auto& sp : subs) {
        if (sp.size() < 3) continue;
        const auto& p0 = sp[0];
        for (size_t i = 1; i + 1 < sp.size(); ++i) {
            verts.push_back(p0.first);  verts.push_back(p0.second);
            verts.push_back(sp[i].first); verts.push_back(sp[i].second);
            verts.push_back(sp[i + 1].first); verts.push_back(sp[i + 1].second);
        }
    }
    return true;
}

// Build stroke triangle geometry (matches Rust glrender.rs draw_stroke)
static void buildStrokeGeometry(const std::vector<std::pair<float, float>>& sp, float width, int cap,
                                std::vector<float>& out, float bbox[4]) {
    if (sp.size() < 2) return;
    float hw = std::max(width * 0.5f, 0.35f);
    auto pushTri = [&](float ax, float ay, float bx, float by, float cx, float cy) {
        out.push_back(ax); out.push_back(ay);
        out.push_back(bx); out.push_back(by);
        out.push_back(cx); out.push_back(cy);
    };
    float minx = 1e30f, miny = 1e30f, maxx = -1e30f, maxy = -1e30f;
    for (const auto& pt : sp) {
        if (pt.first < minx) minx = pt.first;
        if (pt.first > maxx) maxx = pt.first;
        if (pt.second < miny) miny = pt.second;
        if (pt.second > maxy) maxy = pt.second;
    }
    bbox[0] = minx - hw - 2.f; bbox[1] = miny - hw - 2.f;
    bbox[2] = maxx + hw + 2.f; bbox[3] = maxy + hw + 2.f;
    out.reserve(out.size() + sp.size() * 12 + 64);
    for (size_t i = 0; i + 1 < sp.size(); ++i) {
        float ax = sp[i].first, ay = sp[i].second;
        float bx = sp[i + 1].first, by = sp[i + 1].second;
        float dx = bx - ax, dy = by - ay;
        float len = std::sqrt(dx * dx + dy * dy);
        if (len < 1e-4f) continue;
        float nx = -dy / len * hw, ny = dx / len * hw;
        float p0x = ax + nx, p0y = ay + ny;
        float p1x = bx + nx, p1y = by + ny;
        float p2x = bx - nx, p2y = by - ny;
        float p3x = ax - nx, p3y = ay - ny;
        pushTri(p0x, p0y, p1x, p1y, p3x, p3y);
        pushTri(p1x, p1y, p2x, p2y, p3x, p3y);
    }
    const int segs = 8;
    for (size_t i = 1; i + 1 < sp.size(); ++i) {
        float cx = sp[i].first, cy = sp[i].second;
        float prevx = cx + hw, prevy = cy;
        for (int k = 1; k <= segs; ++k) {
            float ang = 6.283185307179586f * (float)k / (float)segs;
            float curx = cx + std::cos(ang) * hw, cury = cy + std::sin(ang) * hw;
            pushTri(cx, cy, prevx, prevy, curx, cury);
            prevx = curx; prevy = cury;
        }
    }
    if (cap == 1) {
        size_t idxs[2] = {0, sp.size() - 1};
        for (size_t idx : idxs) {
            float cx = sp[idx].first, cy = sp[idx].second;
            float prevx = cx + hw, prevy = cy;
            for (int k = 1; k <= segs; ++k) {
                float ang = 6.283185307179586f * (float)k / (float)segs;
                float curx = cx + std::cos(ang) * hw, cury = cy + std::sin(ang) * hw;
                pushTri(cx, cy, prevx, prevy, curx, cury);
                prevx = curx; prevy = cury;
            }
        }
    } else if (cap == 2) {
        size_t idxs[2] = {0, sp.size() - 1};
        for (size_t idx : idxs) {
            float cx = sp[idx].first, cy = sp[idx].second;
            const auto& other = (idx == 0) ? sp[1] : sp[sp.size() - 2];
            float dx = cx - other.first, dy = cy - other.second;
            float len = std::max(std::sqrt(dx * dx + dy * dy), 1e-4f);
            float ex = dx / len * hw, ey = dy / len * hw;
            float nx = -dy / len * hw, ny = dx / len * hw;
            float q0x = cx + nx, q0y = cy + ny;
            float q1x = cx + nx + ex, q1y = cy + ny + ey;
            float q2x = cx - nx + ex, q2y = cy - ny + ey;
            float q3x = cx - nx, q3y = cy - ny;
            pushTri(q0x, q0y, q1x, q1y, q3x, q3y);
            pushTri(q1x, q1y, q2x, q2y, q3x, q3y);
        }
    }
}

static inline bool parseLine(const char* begin, const char* end, PreparedCmd& cmd) {
    LineCursor c{begin, end};
    char op = 0;
    if (!c.nextCmd(op)) return false;
    switch (op) {
        case 'S': {
            float w = c.nextF(), h = c.nextF();
            if (!(w > 0.f && h > 0.f)) return false;
            cmd.type = CMD_START;
            cmd.logicalW = w; cmd.logicalH = h;
            return true;
        }
        case 'R': {
            float r = c.nextF(), g = c.nextF(), b = c.nextF(), a = c.nextF();
            int blend = (int)c.nextF();
            float x = c.nextF(), y = c.nextF(), w = c.nextF(), h = c.nextF();
            if (w <= 0.f || h <= 0.f || a <= 0.255f) return false;
            cmd.type = CMD_RECT;
            cmd.color[0] = r / 255.f; cmd.color[1] = g / 255.f; cmd.color[2] = b / 255.f;
            cmd.alpha = a / 255.f; cmd.blend = blend;
            cmd.bbox[0] = x; cmd.bbox[1] = y; cmd.bbox[2] = x + w; cmd.bbox[3] = y + h;
            return true;
        }
        case 'F': {
            float r = c.nextF(), g = c.nextF(), b = c.nextF(), a = c.nextF() / 255.f;
            int blend = (int)c.nextF();
            int nsub = (int)c.nextF();
            if (nsub <= 0) return false;
            std::vector<std::vector<std::pair<float, float>>> subs;
            subs.reserve((size_t)std::min(nsub, 64));
            for (int i = 0; i < nsub; ++i) {
                int n = (int)c.nextF();
                if (n < 0 || n > 65536) return false;
                std::vector<std::pair<float, float>> sp;
                sp.reserve((size_t)n);
                for (int j = 0; j < n; ++j) {
                    float x = c.nextF(), y = c.nextF();
                    sp.emplace_back(x, y);
                }
                subs.emplace_back(std::move(sp));
            }
            cmd.type = CMD_FILL;
            cmd.color[0] = r / 255.f; cmd.color[1] = g / 255.f; cmd.color[2] = b / 255.f;
            cmd.alpha = a; cmd.blend = blend;
            if (!buildFillGeometry(subs, cmd.verts, cmd.bbox, &cmd.convex, &cmd.triangulated)) return false;
            return true;
        }
        case 'G': {
            int blend = (int)c.nextF();
            int gtype = (int)c.nextF();
            cmd.grad[0] = c.nextF(); cmd.grad[1] = c.nextF(); cmd.grad[2] = c.nextF(); cmd.grad[3] = c.nextF();
            float alphaMul = c.nextF();
            int nstops = std::max(2, (int)c.nextF());
            if (nstops > 1024) return false;
            std::vector<Stop> stops;
            stops.reserve((size_t)nstops);
            for (int i = 0; i < nstops; ++i) {
                Stop st;
                st.t = c.nextF();
                st.c[0] = c.nextF() / 255.f; st.c[1] = c.nextF() / 255.f; st.c[2] = c.nextF() / 255.f;
                st.c[3] = c.nextF() / 255.f * alphaMul;
                stops.push_back(st);
            }
            std::stable_sort(stops.begin(), stops.end(), [](const Stop& a, const Stop& b) { return a.t < b.t; });
            int nsub = (int)c.nextF();
            if (nsub <= 0) return false;
            std::vector<std::vector<std::pair<float, float>>> subs;
            subs.reserve((size_t)std::min(nsub, 64));
            for (int i = 0; i < nsub; ++i) {
                int n = (int)c.nextF();
                if (n < 0 || n > 65536) return false;
                std::vector<std::pair<float, float>> sp;
                sp.reserve((size_t)n);
                for (int j = 0; j < n; ++j) {
                    float x = c.nextF(), y = c.nextF();
                    sp.emplace_back(x, y);
                }
                subs.emplace_back(std::move(sp));
            }
            cmd.type = CMD_GRAD;
            cmd.blend = blend; cmd.gtype = gtype;
            cmd.color[0] = 1.f; cmd.color[1] = 1.f; cmd.color[2] = 1.f;
            cmd.alpha = 1.f;
            if (!buildFillGeometry(subs, cmd.verts, cmd.bbox, &cmd.convex, &cmd.triangulated)) return false;
            cmd.lut.resize(256 * 4);
            for (int i = 0; i < 256; ++i) {
                float t = (float)i / 255.f;
                float col[4];
                sampleStops(stops, t, col);
                cmd.lut[i * 4 + 0] = toU8(col[0]);
                cmd.lut[i * 4 + 1] = toU8(col[1]);
                cmd.lut[i * 4 + 2] = toU8(col[2]);
                cmd.lut[i * 4 + 3] = toU8(col[3]);
            }
            return true;
        }
        case 'K': {
            float r = c.nextF(), g = c.nextF(), b = c.nextF(), a = c.nextF() / 255.f;
            int blend = (int)c.nextF();
            float w = c.nextF();
            int cap = (int)c.nextF();
            int n = (int)c.nextF();
            if (n < 2 || n > 65536 || a <= 0.001f) return false;
            std::vector<std::pair<float, float>> sp;
            sp.reserve((size_t)n);
            for (int i = 0; i < n; ++i) {
                float x = c.nextF(), y = c.nextF();
                sp.emplace_back(x, y);
            }
            cmd.type = CMD_STROKE;
            cmd.color[0] = r / 255.f; cmd.color[1] = g / 255.f; cmd.color[2] = b / 255.f;
            cmd.alpha = a; cmd.blend = blend; cmd.cap = cap;
            buildStrokeGeometry(sp, w, cap, cmd.verts, cmd.bbox);
            return !cmd.verts.empty();
        }
        case 'T': {
            uint32_t id = (uint32_t)c.nextF();
            float alpha = c.nextF();
            int blend = (int)c.nextF();
            int filter = (int)c.nextF();
            float p[4][2];
            for (int i = 0; i < 4; ++i) { p[i][0] = c.nextF(); p[i][1] = c.nextF(); }
            float u0 = c.nextF(), v0 = c.nextF(), u1 = c.nextF(), v1 = c.nextF();
            if (alpha <= 0.001f) return false;
            cmd.type = CMD_TEX;
            cmd.texId = id; cmd.alpha = clampf(alpha, 0.f, 1.f);
            cmd.blend = blend; cmd.filter = filter;
            float uv[4][2] = {{u0, v0}, {u1, v0}, {u1, v1}, {u0, v1}};
            const int order[6] = {0, 1, 3, 1, 2, 3};
            for (int k = 0; k < 6; ++k) {
                int idx = order[k];
                cmd.texVerts[k * 4 + 0] = p[idx][0];
                cmd.texVerts[k * 4 + 1] = p[idx][1];
                cmd.texVerts[k * 4 + 2] = uv[idx][0];
                cmd.texVerts[k * 4 + 3] = uv[idx][1];
            }
            float minx = p[0][0], maxx = p[0][0], miny = p[0][1], maxy = p[0][1];
            for (int i = 1; i < 4; ++i) {
                minx = std::min(minx, p[i][0]); maxx = std::max(maxx, p[i][0]);
                miny = std::min(miny, p[i][1]); maxy = std::max(maxy, p[i][1]);
            }
            cmd.bbox[0] = minx; cmd.bbox[1] = miny; cmd.bbox[2] = maxx; cmd.bbox[3] = maxy;
            return true;
        }
        case 'C': {
            float x = c.nextF(), y = c.nextF(), x2 = c.nextF(), y2 = c.nextF();
            cmd.type = CMD_CLIP;
            cmd.clip[0] = std::min(x, x2); cmd.clip[1] = std::min(y, y2);
            cmd.clip[2] = std::max(x, x2); cmd.clip[3] = std::max(y, y2);
            return true;
        }
        case 'U': {
            cmd.type = CMD_CLIP_POP;
            return true;
        }
        default:
            return false;
    }
}

// ------------------------------------------------------------------ worker pool
class WorkerPool {
public:
    explicit WorkerPool(int n) : n_(std::max(1, n)) {
        workers_.reserve((size_t)n_);
        for (int i = 0; i < n_; ++i) {
            workers_.emplace_back([this, i]() { workerLoop(i); });
        }
    }
    ~WorkerPool() { stop(); }

    int size() const { return n_; }

    // Split [lineBegin,lineEnd) chunks evenly; returns total valid ops.
    void parseParallel(const std::string& frame, std::vector<PreparedCmd>& out, uint32_t& opsOut,
                       float& workerMsOut) {
        auto t0 = std::chrono::steady_clock::now();
        // v1.8.6：游戏帧通常仅 8~12KB（~115 条指令），单线程解析不到 1ms；唤醒 4 个 Worker 的调度开销
        // 在手机上反而更高且抢大核。小帧直接在当前线程解析，大帧才走并行池。
        if (frame.size() < 32768) {
            out.clear();
            uint32_t ops = 0;
            PreparedCmd tmp;
            const char* p = frame.data(); const char* end = p + frame.size();
            while (p < end) {
                const char* nl = (const char*)std::memchr(p, '\n', (size_t)(end - p));
                const char* le = nl ? nl : end;
                if (parseLine(p, le, tmp)) { out.emplace_back(std::move(tmp)); tmp = PreparedCmd(); ++ops; }
                if (!nl) break; p = nl + 1;
            }
            opsOut = ops;
            auto t1 = std::chrono::steady_clock::now();
            workerMsOut = std::chrono::duration<float, std::milli>(t1 - t0).count();
            return;
        }
        // Collect line ranges (non-empty, trimmed)
        lineRanges_.clear();
        const char* base = frame.data();
        const char* end = base + frame.size();
        const char* p = base;
        while (p < end) {
            const char* nl = (const char*)std::memchr(p, '\n', (size_t)(end - p));
            const char* le = nl ? nl : end;
            const char* s = p;
            while (s < le && (*s == ' ' || *s == '\t' || *s == '\r')) ++s;
            const char* e2 = le;
            while (e2 > s && (e2[-1] == ' ' || e2[-1] == '\t' || e2[-1] == '\r')) --e2;
            if (e2 > s) lineRanges_.emplace_back(s, e2);
            if (!nl) break;
            p = nl + 1;
        }
        size_t totalLines = lineRanges_.size();
        int useWorkers = std::min(n_, (int)totalLines);
        if (useWorkers < 1) { out.clear(); opsOut = 0; workerMsOut = 0.f; return; }
        chunkOutputs_.assign((size_t)useWorkers, {});
        chunkRanges_.clear();
        size_t per = (totalLines + (size_t)useWorkers - 1) / (size_t)useWorkers;
        for (int i = 0; i < useWorkers; ++i) {
            size_t s = (size_t)i * per;
            size_t e = std::min(totalLines, s + per);
            if (s >= totalLines) break;
            chunkRanges_.emplace_back(s, e);
            chunkOutputs_[(size_t)i].reserve(e - s);
        }
        activeChunks_.store((int)chunkRanges_.size());
        nextChunk_.store(0);
        jobDone_ = false;
        {
            std::lock_guard<std::mutex> lk(jobMu_);
            jobSeq_++;
        }
        jobCv_.notify_all();
        {
            std::unique_lock<std::mutex> lk(doneMu_);
            doneCv_.wait(lk, [this]() { return jobDone_; });
        }
        out.clear();
        size_t totalCmd = 0;
        for (auto& v : chunkOutputs_) totalCmd += v.size();
        out.reserve(totalCmd);
        uint32_t ops = 0;
        for (auto& v : chunkOutputs_) {
            for (auto& c : v) out.emplace_back(std::move(c));
            ops += (uint32_t)v.size();
        }
        // 清理已 move 的 chunk 缓冲，避免长期占用内存
        for (auto& v : chunkOutputs_) { std::vector<PreparedCmd>().swap(v); }
        opsOut = ops;
        auto t1 = std::chrono::steady_clock::now();
        workerMsOut = std::chrono::duration<float, std::milli>(t1 - t0).count();
    }

    void stop() {
        if (stopped_.exchange(true)) return;
        {
            std::lock_guard<std::mutex> lk(jobMu_);
            stopFlag_ = true;
            jobSeq_++;
        }
        jobCv_.notify_all();
        for (auto& th : workers_) if (th.joinable()) th.join();
        workers_.clear();
    }

private:
    void workerLoop(int) {
        uint64_t seen = 0;
        for (;;) {
            {
                std::unique_lock<std::mutex> lk(jobMu_);
                jobCv_.wait(lk, [this, seen]() { return stopFlag_ || jobSeq_ != seen; });
                if (stopFlag_) return;
                seen = jobSeq_;
            }
            for (;;) {
                int ci = nextChunk_.fetch_add(1);
                if (ci >= (int)chunkRanges_.size()) break;
                auto& range = chunkRanges_[(size_t)ci];
                auto& out = chunkOutputs_[(size_t)ci];
                for (size_t li = range.first; li < range.second; ++li) {
                    PreparedCmd cmd;
                    if (parseLine(lineRanges_[li].first, lineRanges_[li].second, cmd)) {
                        out.emplace_back(std::move(cmd));
                    }
                }
            }
            if (activeChunks_.fetch_sub(1) == 1) {
                {
                    std::lock_guard<std::mutex> lk(doneMu_);
                    jobDone_ = true;
                }
                doneCv_.notify_one();
            }
        }
    }

    int n_;
    std::vector<std::thread> workers_;
    std::atomic<bool> stopped_{false};

    // job state (only valid while a job is in flight)
    std::vector<std::pair<const char*, const char*>> lineRanges_;
    std::vector<std::pair<size_t, size_t>> chunkRanges_;
    std::vector<std::vector<PreparedCmd>> chunkOutputs_;
    std::atomic<int> nextChunk_{0};
    std::atomic<int> activeChunks_{0};

    std::mutex jobMu_;
    std::condition_variable jobCv_;
    uint64_t jobSeq_ = 0;
    bool stopFlag_ = false;

    std::mutex doneMu_;
    std::condition_variable doneCv_;
    bool jobDone_ = true;
};

// ------------------------------------------------------------------ GL renderer
struct TextureInfo { int w = 0, h = 0, filter = 0; };

class GlRenderer {
public:
    GlRenderer() = default;
    ~GlRenderer() = default;

    bool init(int surfaceW, int surfaceH, std::string& err) {
        surfaceW_ = std::max(1, surfaceW);
        surfaceH_ = std::max(1, surfaceH);
        logicalW_ = (float)surfaceW_;
        logicalH_ = (float)surfaceH_;
        glGetIntegerv(GL_MAX_TEXTURE_SIZE, &maxTex_);
        if (maxTex_ < 256) maxTex_ = 256;
        const GLubyte* ver = glGetString(GL_VERSION);
        const GLubyte* ren = glGetString(GL_RENDERER);
        glVersion_ = ver ? (const char*)ver : "";
        glRendererName_ = ren ? (const char*)ren : "";
        if (!buildPrograms(err)) return false;
        glGenTextures(1, &lutTex_);
        glBindTexture(GL_TEXTURE_2D, lutTex_);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glGenBuffers(1, &vbo_);
        glGenBuffers(1, &dynVbo_);
        // v1.8.6：每帧只 orphan 一次大 VBO，帧内各 draw 用 glBufferSubData 追加（原实现每条命令 glBufferData 重新分配）
        vboCap_ = 4u << 20;
        glBindBuffer(GL_ARRAY_BUFFER, vbo_);
        glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)vboCap_, nullptr, GL_STREAM_DRAW);
        vboUsed_ = 0;
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        glStencilMask(0xFF);
        clip_ = {0.f, 0.f, logicalW_, logicalH_};
        return true;
    }

    void setSurfaceSize(int w, int h) { surfaceW_ = std::max(1, w); surfaceH_ = std::max(1, h); }

    bool uploadTexture(uint32_t id, int w, int h, const uint8_t* rgba, size_t len) {
        if (w <= 0 || h <= 0 || w > maxTex_ || h > maxTex_) return false;
        if (len < (size_t)w * (size_t)h * 4) return false;
        GLuint tex = 0;
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba);
        auto it = texNames_.find(id);
        if (it != texNames_.end()) {
            glDeleteTextures(1, &it->second);
            it->second = tex;
        } else {
            texNames_.emplace(id, tex);
        }
        textures_[id] = TextureInfo{w, h, 0};
        curTex_ = UINT32_MAX;
        uploads_++;
        return true;
    }

    // v1.8.5：释放纹理（异步上传换新 ID 前先删旧纹理，避免复用 ID 时闪出旧图）
    void releaseTexture(uint32_t id) {
        auto it = texNames_.find(id);
        if (it != texNames_.end()) {
            glDeleteTextures(1, &it->second);
            texNames_.erase(it);
            if (curTex_ == id) curTex_ = UINT32_MAX;
        }
        textures_.erase(id);
    }

    bool render(const PreparedFrame& frame, int sw, int sh) {
        setSurfaceSize(sw, sh);
        auto t0 = std::chrono::steady_clock::now();
        drawCalls_ = 0;
        lastOps_ = frame.ops;
        clipStack_.clear();
        glViewport(0, 0, surfaceW_, surfaceH_);
        glDisable(GL_STENCIL_TEST);
        glDisable(GL_SCISSOR_TEST);
        glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
        glStencilMask(0xFF);
        glEnableVertexAttribArray(0); glDisableVertexAttribArray(1); attrib1On_ = false;
        glClearColor(4.f / 255.f, 6.f / 255.f, 5.f / 255.f, 1.f);
        glClearStencil(0);
        // v2.0.1：清屏只保留 CMD_START 的一次纯颜色清屏（原来 render 入口 + CMD_START 各清一次颜色+模板，每帧双次全屏清屏）；
        // 模板缓冲区仅在凹/复合路径绘制时按 bbox scissor 清一次，整帧全屏模板清屏没有必要。
        clip_ = {0.f, 0.f, logicalW_, logicalH_};
        curBlend_ = -1;
        curProg_ = 0;
        scissorOn_ = false;
        batch_.clear(); batchBlend_ = -1;
        beginFrameVbo();

        for (const auto& cmd : frame.cmds) {
            switch (cmd.type) {
                case CMD_START:
                    flushBatch();
                    logicalW_ = cmd.logicalW; logicalH_ = cmd.logicalH;
                    clip_ = {0.f, 0.f, logicalW_, logicalH_};
                    glDisable(GL_SCISSOR_TEST); scissorOn_ = false;
                    glViewport(0, 0, surfaceW_, surfaceH_);
                    glClearColor(4.f / 255.f, 6.f / 255.f, 5.f / 255.f, 1.f);
                    glClear(GL_COLOR_BUFFER_BIT);
                    break;
                case CMD_RECT: {
                    if (cmd.alpha <= 0.001f) break;
                    float r[4];
                    if (!clipIntersectsBbox(cmd.bbox, r)) break;
                    if (batchBlend_ != cmd.blend) { flushBatch(); batchBlend_ = cmd.blend; }
                    float v[12] = {
                        r[0], r[1], r[2], r[1], r[0], r[3],
                        r[2], r[1], r[2], r[3], r[0], r[3]
                    };
                    appendBatch(v, 12, cmd.color, cmd.alpha);
                    break;
                }
                case CMD_FILL: {
                    // 纯色凸路径 → 合批；凹/复合路径走模板绘制，渐变走 LUT 绘制
                    if (cmd.alpha > 0.001f && (cmd.convex || cmd.triangulated) && !cmd.verts.empty()) {
                        float r[4];
                        if (!clipIntersectsBbox(cmd.bbox, r)) break;
                        if (batchBlend_ != cmd.blend) { flushBatch(); batchBlend_ = cmd.blend; }
                        appendBatch(cmd.verts.data(), cmd.verts.size(), cmd.color, cmd.alpha);
                    } else {
                        flushBatch();
                        drawFill(cmd);
                    }
                    break;
                }
                case CMD_GRAD:
                    flushBatch();
                    drawFill(cmd);
                    break;
                case CMD_STROKE: {
                    if (cmd.alpha <= 0.001f || cmd.verts.empty()) break;
                    if (cmd.bbox[2] < clip_[0] || cmd.bbox[0] > clip_[2] ||
                        cmd.bbox[3] < clip_[1] || cmd.bbox[1] > clip_[3]) break;
                    if (batchBlend_ != cmd.blend) { flushBatch(); batchBlend_ = cmd.blend; }
                    appendBatch(cmd.verts.data(), cmd.verts.size(), cmd.color, cmd.alpha);
                    break;
                }
                case CMD_TEX:
                    flushBatch();
                    drawTex(cmd);
                    break;
                case CMD_CLIP:
                    flushBatch();
                    clipPush(cmd.clip);
                    break;
                case CMD_CLIP_POP:
                    flushBatch();
                    clipPop();
                    break;
            }
        }
        flushBatch();
        glDisable(GL_SCISSOR_TEST); scissorOn_ = false;
        auto t1 = std::chrono::steady_clock::now();
        lastRenderMs_ = std::chrono::duration<float, std::milli>(t1 - t0).count();
        frames_++;
        return true;
    }

    void resetTextures() { textures_.clear(); texNames_.clear(); curTex_ = UINT32_MAX; }

    int surfaceW_ = 1, surfaceH_ = 1;
    int maxTex_ = 2048;
    std::string glVersion_, glRendererName_;
    uint32_t drawCalls_ = 0;
    uint64_t frames_ = 0, uploads_ = 0;
    uint32_t lastOps_ = 0;
    float lastRenderMs_ = 0.f;

private:
    struct Prog {
        GLuint id = 0;
        GLint uSize = -1, uColor = -1, uAlpha = -1, uGradType = -1, uGradP = -1, uLut = -1, uTex = -1;
    };
    Prog fillProg_, texProg_, batchProg_;
    std::vector<float> batch_;
    int batchBlend_ = -1;
    bool scissorOn_ = false, attrib1On_ = false;
    GLuint lutTex_ = 0, vbo_ = 0, dynVbo_ = 0;
    size_t vboCap_ = 0, vboUsed_ = 0;
    bool vboNeedGrow_ = false;
    GLuint curProg_ = 0;
    std::vector<uint8_t> lastLut_;
    std::unordered_map<uint32_t, GLuint> texNames_;
    std::unordered_map<uint32_t, TextureInfo> textures_;
    float logicalW_ = 1.f, logicalH_ = 1.f;
    std::vector<std::array<float, 4>> clipStack_;
    std::array<float, 4> clip_{0.f, 0.f, 1.f, 1.f};
    int curBlend_ = -1;
    uint32_t curTex_ = UINT32_MAX;
    int curTexFilter_ = -1;

    static GLuint compileShader(GLenum kind, const char* src, std::string& err) {
        GLuint sh = glCreateShader(kind);
        glShaderSource(sh, 1, &src, nullptr);
        glCompileShader(sh);
        GLint ok = 0;
        glGetShaderiv(sh, GL_COMPILE_STATUS, &ok);
        if (!ok) {
            char buf[1024];
            GLsizei n = 0;
            glGetShaderInfoLog(sh, sizeof(buf), &n, buf);
            err = "shader compile failed: " + std::string(buf, (size_t)std::max(0, (int)n));
            glDeleteShader(sh);
            return 0;
        }
        return sh;
    }
    bool linkProgram(const char* vs, const char* fs, const char* attrs[], int nattrs, Prog& out,
                     std::string& err) {
        GLuint v = compileShader(GL_VERTEX_SHADER, vs, err);
        if (!v) return false;
        GLuint f = compileShader(GL_FRAGMENT_SHADER, fs, err);
        if (!f) { glDeleteShader(v); return false; }
        GLuint p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        for (int i = 0; i < nattrs; ++i) glBindAttribLocation(p, (GLuint)i, attrs[i]);
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        GLint ok = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &ok);
        if (!ok) {
            char buf[1024];
            GLsizei n = 0;
            glGetProgramInfoLog(p, sizeof(buf), &n, buf);
            err = "program link failed: " + std::string(buf, (size_t)std::max(0, (int)n));
            glDeleteProgram(p);
            return false;
        }
        out.id = p;
        out.uSize = glGetUniformLocation(p, "uSize");
        out.uColor = glGetUniformLocation(p, "uColor");
        out.uAlpha = glGetUniformLocation(p, "uAlpha");
        out.uGradType = glGetUniformLocation(p, "uGradType");
        out.uGradP = glGetUniformLocation(p, "uGradP");
        out.uLut = glGetUniformLocation(p, "uLut");
        out.uTex = glGetUniformLocation(p, "uTex");
        return true;
    }
    bool buildPrograms(std::string& err) {
        const char* fillAttrs[] = {"aPos"};
        const char* texAttrs[] = {"aPos", "aUV"};
        const char* batchAttrs[] = {"aPos", "aColor"};
        if (!linkProgram(VS_FILL, FS_FILL, fillAttrs, 1, fillProg_, err)) return false;
        if (!linkProgram(VS_TEX, FS_TEX, texAttrs, 2, texProg_, err)) return false;
        if (!linkProgram(VS_BATCH, FS_BATCH, batchAttrs, 2, batchProg_, err)) return false;
        return true;
    }

    void setBlend(int blend) {
        if (curBlend_ == blend) return;
        curBlend_ = blend;
        // v2.0.1：blend=3 为不透明覆盖快路径（整屏不透明背景分块等）：关闭混合，省掉每像素读目标缓冲的混合带宽
        if (blend == 3) { glDisable(GL_BLEND); return; }
        glEnable(GL_BLEND);
        if (blend == 1) glBlendFunc(GL_ONE, GL_ONE);
        else if (blend == 2) glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_COLOR);
        else glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
    }
    void viewScale(float& sx, float& sy) const {
        sx = (float)surfaceW_ / std::max(1.f, logicalW_);
        sy = (float)surfaceH_ / std::max(1.f, logicalH_);
    }
    void applyClip() {
        // v2.0.1：全画布裁剪（绝大多数绘制）不开 scissor，省掉每条绘制命令的 glEnable/glScissor 状态提交
        bool full = clip_[0] <= 0.001f && clip_[1] <= 0.001f && clip_[2] >= logicalW_ - 0.001f && clip_[3] >= logicalH_ - 0.001f;
        if (full) {
            if (scissorOn_) { glDisable(GL_SCISSOR_TEST); scissorOn_ = false; }
            return;
        }
        glEnable(GL_SCISSOR_TEST); scissorOn_ = true;
        float sx, sy; viewScale(sx, sy);
        int x0 = (int)std::floor(std::max(0.f, clip_[0]) * sx);
        int y0 = (int)std::floor(std::max(0.f, clip_[1]) * sy);
        int x1 = (int)std::min((float)surfaceW_, std::ceil(clip_[2] * sx));
        int y1 = (int)std::min((float)surfaceH_, std::ceil(clip_[3] * sy));
        if (x0 < 0) x0 = 0; if (y0 < 0) y0 = 0;
        int w = std::max(0, x1 - x0);
        int h = std::max(0, y1 - y0);
        glScissor(x0, std::max(0, surfaceH_ - y0 - h), w, h);
    }
    bool clipIntersectsBbox(const float bbox[4], float out[4]) {
        out[0] = std::max(clip_[0], bbox[0]);
        out[1] = std::max(clip_[1], bbox[1]);
        out[2] = std::min(clip_[2], bbox[2]);
        out[3] = std::min(clip_[3], bbox[3]);
        return !(out[2] - out[0] < 0.05f || out[3] - out[1] < 0.05f);
    }
    void clipPush(const float r[4]) {
        clipStack_.push_back(clip_);
        std::array<float, 4> n{std::max(clip_[0], r[0]), std::max(clip_[1], r[1]),
                               std::min(clip_[2], r[2]), std::min(clip_[3], r[3])};
        if (n[2] - n[0] < 0.5f || n[3] - n[1] < 0.5f) clip_ = {0.f, 0.f, 0.f, 0.f};
        else clip_ = n;
        applyClip();
    }
    void clipPop() {
        if (clipStack_.empty()) return;
        clip_ = clipStack_.back();
        clipStack_.pop_back();
        applyClip();
    }

    struct VboView { GLuint buf; GLintptr offset; };
    void attribsFill() {
        if (!attrib1On_) return;
        glEnableVertexAttribArray(0); glDisableVertexAttribArray(1); attrib1On_ = false;
    }
    void attribsTex() {
        if (attrib1On_) return;
        glEnableVertexAttribArray(0); glEnableVertexAttribArray(1); attrib1On_ = true;
    }
    void useProg(const Prog& p) {
        if (curProg_ != p.id) { glUseProgram(p.id); curProg_ = p.id; }
    }
    void beginFrameVbo() {
        if (vboNeedGrow_ && vboCap_ < (16u << 20)) { vboCap_ *= 2; vboNeedGrow_ = false; }
        glBindBuffer(GL_ARRAY_BUFFER, vbo_);
        glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)vboCap_, nullptr, GL_STREAM_DRAW);
        vboUsed_ = 0;
    }
    VboView pushVbo(const float* data, size_t floats) {
        size_t bytes = floats * sizeof(float);
        if (bytes > vboCap_ || vboUsed_ + bytes > vboCap_) {
            // 极端溢出：退回一次性缓冲，并标记下帧扩容（正常每帧顶点数据 < 300KB，4MB 上限不会触发）
            glBindBuffer(GL_ARRAY_BUFFER, dynVbo_);
            glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)bytes, data, GL_STREAM_DRAW);
            vboNeedGrow_ = true;
            return {dynVbo_, 0};
        }
        size_t off = vboUsed_;
        glBindBuffer(GL_ARRAY_BUFFER, vbo_);
        glBufferSubData(GL_ARRAY_BUFFER, (GLintptr)off, (GLsizeiptr)bytes, data);
        vboUsed_ += bytes;
        return {vbo_, (GLintptr)off};
    }
    void setFillPaint(const PreparedCmd& cmd, bool isGrad) {
        if (isGrad) {
            glActiveTexture(GL_TEXTURE1);
            glBindTexture(GL_TEXTURE_2D, lutTex_);
            // 同一渐变 LUT 不重复上传（原实现每个渐变填充每帧都 glTexImage2D 256×1）
            if (lastLut_.size() != cmd.lut.size() || std::memcmp(lastLut_.data(), cmd.lut.data(), cmd.lut.size()) != 0) {
                glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 256, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, cmd.lut.data());
                lastLut_ = cmd.lut;
            }
            glActiveTexture(GL_TEXTURE0);
            glUniform1i(fillProg_.uLut, 1);
            glUniform1f(fillProg_.uGradType, (float)cmd.gtype);
            glUniform4f(fillProg_.uGradP, cmd.grad[0], cmd.grad[1], cmd.grad[2], cmd.grad[3]);
            glUniform4f(fillProg_.uColor, 1.f, 1.f, 1.f, 1.f);
            glUniform1f(fillProg_.uAlpha, 1.f);
        } else {
            glUniform1f(fillProg_.uGradType, 0.f);
            glUniform4f(fillProg_.uColor, cmd.color[0], cmd.color[1], cmd.color[2], 1.f);
            glUniform1f(fillProg_.uAlpha, cmd.alpha);
        }
    }

    // v2.0.4：合批追加顶点（每顶点 x,y,r,g,b,a，已预乘 alpha）；用于纯色 fill/stroke/rect，把每帧上百次 draw call 合并成个位数
    void appendBatch(const float* verts, size_t nfloats, const float color[3], float alpha) {
        float pr = color[0] * alpha, pg = color[1] * alpha, pb = color[2] * alpha;
        size_t n = nfloats >> 1;
        batch_.reserve(batch_.size() + n * 6);
        for (size_t i = 0; i < n; ++i) {
            batch_.push_back(verts[i * 2]);
            batch_.push_back(verts[i * 2 + 1]);
            batch_.push_back(pr); batch_.push_back(pg); batch_.push_back(pb); batch_.push_back(alpha);
        }
    }
    void flushBatch() {
        if (batch_.empty()) return;
        applyClip();
        setBlend(batchBlend_);
        useProg(batchProg_);
        glUniform2f(batchProg_.uSize, logicalW_, logicalH_);
        attribsTex();                                   // 启用 attr0(pos)+attr1(color)
        VboView v = pushVbo(batch_.data(), batch_.size());
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 24, (const void*)(uintptr_t)v.offset);
        glVertexAttribPointer(1, 4, GL_FLOAT, GL_FALSE, 24, (const void*)(uintptr_t)(v.offset + 8));
        glDrawArrays(GL_TRIANGLES, 0, (GLsizei)(batch_.size() / 6));
        drawCalls_++;
        batch_.clear();
        batchBlend_ = -1;
    }

    // solid rect fast path (R) — no stencil, direct cover quad
    void drawRect(const PreparedCmd& cmd) {
        if (cmd.alpha <= 0.001f) return;
        float r[4];
        if (!clipIntersectsBbox(cmd.bbox, r)) return;
        float verts[12] = {
            r[0], r[1], r[2], r[1], r[0], r[3],
            r[2], r[1], r[2], r[3], r[0], r[3]
        };
        applyClip();
        setBlend(cmd.blend);
        useProg(fillProg_);
        glUniform2f(fillProg_.uSize, logicalW_, logicalH_);
        glUniform1f(fillProg_.uGradType, 0.f);
        glUniform4f(fillProg_.uColor, cmd.color[0], cmd.color[1], cmd.color[2], 1.f);
        glUniform1f(fillProg_.uAlpha, cmd.alpha);
        attribsFill();
        VboView v = pushVbo(verts, 12);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, (const void*)(uintptr_t)v.offset);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        drawCalls_++;
    }

    // fill / gradient：凸单路径直绘；凹/复合路径走模板非零环绕
    void drawFill(const PreparedCmd& cmd) {
        if (cmd.verts.empty()) return;
        float r[4];
        if (!clipIntersectsBbox(cmd.bbox, r)) return;
        bool isGrad = (cmd.type == CMD_GRAD);
        if (!isGrad && cmd.alpha <= 0.001f) return;
        applyClip();
        setBlend(cmd.blend);
        useProg(fillProg_);
        glUniform2f(fillProg_.uSize, logicalW_, logicalH_);
        attribsFill();
        // v1.8.6 fast path：凸多边形（圆/椭圆/矩形/圆角框等）扇形三角化无重叠，直接着色，无需模板清屏
        if (cmd.convex) {
            setFillPaint(cmd, isGrad);
            VboView v = pushVbo(cmd.verts.data(), cmd.verts.size());
            glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, (const void*)(uintptr_t)v.offset);
            glDrawArrays(GL_TRIANGLES, 0, (GLsizei)(cmd.verts.size() / 2));
            drawCalls_++;
            return;
        }
        // 1) stencil pass
        glEnable(GL_STENCIL_TEST);
        glColorMask(GL_FALSE, GL_FALSE, GL_FALSE, GL_FALSE);
        glStencilMask(0xFF);
        glStencilFunc(GL_ALWAYS, 0, 0xFF);
        glStencilOpSeparate(GL_FRONT, GL_KEEP, GL_KEEP, GL_INCR_WRAP);
        glStencilOpSeparate(GL_BACK, GL_KEEP, GL_KEEP, GL_DECR_WRAP);
        glClearStencil(0);
        {
            // v1.8.6：模板清屏只清填充 bbox 覆盖的屏幕区域（原来清整个 clip/全屏，小图形也按全屏付费）
            float csx, csy; viewScale(csx, csy);
            int sx0 = std::max(0, (int)std::floor(r[0] * csx) - 1);
            int sy0 = std::max(0, (int)std::floor(r[1] * csy) - 1);
            int sx1 = std::min(surfaceW_, (int)std::ceil(r[2] * csx) + 1);
            int sy1 = std::min(surfaceH_, (int)std::ceil(r[3] * csy) + 1);
            glEnable(GL_SCISSOR_TEST); scissorOn_ = true;
            glScissor(sx0, std::max(0, surfaceH_ - sy1), std::max(0, sx1 - sx0), std::max(0, sy1 - sy0));
            glClear(GL_STENCIL_BUFFER_BIT);
        }
        glUniform1f(fillProg_.uGradType, 0.f);
        glUniform4f(fillProg_.uColor, 0.f, 0.f, 0.f, 0.f);
        glUniform1f(fillProg_.uAlpha, 0.f);
        VboView sv = pushVbo(cmd.verts.data(), cmd.verts.size());
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, (const void*)(uintptr_t)sv.offset);
        glDrawArrays(GL_TRIANGLES, 0, (GLsizei)(cmd.verts.size() / 2));
        drawCalls_++;
        // 2) cover pass
        glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
        glStencilMask(0x00);
        glStencilFunc(GL_NOTEQUAL, 0, 0xFF);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        setFillPaint(cmd, isGrad);
        float cover[12] = {
            r[0], r[1], r[2], r[1], r[0], r[3],
            r[2], r[1], r[2], r[3], r[0], r[3]
        };
        VboView cv = pushVbo(cover, 12);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, (const void*)(uintptr_t)cv.offset);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        drawCalls_++;
        glDisable(GL_STENCIL_TEST);
        glStencilMask(0xFF);
        glStencilFunc(GL_ALWAYS, 0, 0xFF);
    }

    void drawStroke(const PreparedCmd& cmd) {
        if (cmd.verts.empty() || cmd.alpha <= 0.001f) return;
        // 描边 bbox 已在解析阶段向外扩 hw+2；只做裁剪外剔除
        if (cmd.bbox[2] < clip_[0] || cmd.bbox[0] > clip_[2] ||
            cmd.bbox[3] < clip_[1] || cmd.bbox[1] > clip_[3]) return;
        applyClip();
        setBlend(cmd.blend);
        useProg(fillProg_);
        glUniform2f(fillProg_.uSize, logicalW_, logicalH_);
        glUniform1f(fillProg_.uGradType, 0.f);
        glUniform4f(fillProg_.uColor, cmd.color[0], cmd.color[1], cmd.color[2], 1.f);
        glUniform1f(fillProg_.uAlpha, cmd.alpha);
        attribsFill();
        VboView v = pushVbo(cmd.verts.data(), cmd.verts.size());
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, (const void*)(uintptr_t)v.offset);
        glDrawArrays(GL_TRIANGLES, 0, (GLsizei)(cmd.verts.size() / 2));
        drawCalls_++;
    }

    bool bindTexture(uint32_t id, int filter) {
        auto it = texNames_.find(id);
        if (it == texNames_.end()) return false;
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, it->second);
        if (curTex_ != id || curTexFilter_ != filter) {
            GLint f = (filter == 1) ? GL_NEAREST : GL_LINEAR;
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, f);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, f);
            curTex_ = id;
            curTexFilter_ = filter;
        }
        return true;
    }

    void drawTex(const PreparedCmd& cmd) {
        if (cmd.alpha <= 0.001f) return;
        if (cmd.bbox[2] < clip_[0] || cmd.bbox[0] > clip_[2] ||
            cmd.bbox[3] < clip_[1] || cmd.bbox[1] > clip_[3]) return;
        if (!bindTexture(cmd.texId, cmd.filter)) return;
        applyClip();
        setBlend(cmd.blend);
        useProg(texProg_);
        glUniform2f(texProg_.uSize, logicalW_, logicalH_);
        glUniform1i(texProg_.uTex, 0);
        glUniform1f(texProg_.uAlpha, cmd.alpha);
        attribsTex();
        VboView tv = pushVbo(cmd.texVerts.data(), cmd.texVerts.size());
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 16, (const void*)(uintptr_t)tv.offset);
        glVertexAttribPointer(1, 2, GL_FLOAT, GL_FALSE, 16, (const void*)(uintptr_t)(tv.offset + 8));
        glDrawArrays(GL_TRIANGLES, 0, 6);
        drawCalls_++;
    }
};

// ------------------------------------------------------------------ EGL context
struct EglCtx {
    EGLDisplay dpy = EGL_NO_DISPLAY;
    EGLSurface surf = EGL_NO_SURFACE;
    EGLContext ctx = EGL_NO_CONTEXT;
    void* window = nullptr;
    int width = 1, height = 1;

    ~EglCtx() { destroy(); }
    void destroy() {
        if (dpy != EGL_NO_DISPLAY) {
            eglMakeCurrent(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
            if (surf != EGL_NO_SURFACE) eglDestroySurface(dpy, surf);
            if (ctx != EGL_NO_CONTEXT) eglDestroyContext(dpy, ctx);
            eglTerminate(dpy);
        }
        dpy = EGL_NO_DISPLAY; surf = EGL_NO_SURFACE; ctx = EGL_NO_CONTEXT;
#ifdef __ANDROID__
        if (window) { ANativeWindow_release((ANativeWindow*)window); window = nullptr; }
#endif
    }
    bool querySize(int& w, int& h) {
        EGLint ew = 0, eh = 0;
        if (eglQuerySurface(dpy, surf, EGL_WIDTH, &ew) && eglQuerySurface(dpy, surf, EGL_HEIGHT, &eh) && ew > 0 && eh > 0) {
            width = ew; height = eh;
        }
        w = std::max(1, width); h = std::max(1, height);
        return true;
    }
    bool swap() { return eglSwapBuffers(dpy, surf) != 0; }
};

static bool chooseConfig(EGLDisplay dpy, EGLint surfaceBit, EGLConfig& out) {
    const EGLint attrsMsaa[] = {
        EGL_SURFACE_TYPE, surfaceBit, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
        EGL_STENCIL_SIZE, 8, EGL_DEPTH_SIZE, 0,
        EGL_SAMPLE_BUFFERS, 1, EGL_SAMPLES, 2, EGL_NONE
    };
    const EGLint attrsPlain[] = {
        EGL_SURFACE_TYPE, surfaceBit, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
        EGL_STENCIL_SIZE, 8, EGL_DEPTH_SIZE, 0, EGL_NONE
    };
    // v1.8.6：默认关闭 2x MSAA —— 固定 0.5× 缓冲再由合成器双线性放大后，MSAA 的边际画质收益很小，
    // 但 2x MSAA 会让颜色/模板存储翻倍、放大每帧模板清屏与混合带宽；真机卡顿时优先保证帧率。
    const EGLint* lists[2] = {attrsPlain, attrsMsaa};
    for (const EGLint* attrs : lists) {
        EGLConfig cfg = nullptr;
        EGLint num = 0;
        if (eglChooseConfig(dpy, attrs, &cfg, 1, &num) && num > 0 && cfg) { out = cfg; return true; }
    }
    return false;
}

static bool createEglCommon(EglCtx& e, bool windowSurface, void* window, int pbW, int pbH, std::string& err) {
#ifdef __ANDROID__
    if (windowSurface && window) e.window = window; // EglCtx 接管 ANativeWindow 引用
#endif
    e.dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if (e.dpy == EGL_NO_DISPLAY) { err = "eglGetDisplay failed"; return false; }
    EGLint maj = 0, min = 0;
    if (!eglInitialize(e.dpy, &maj, &min)) { err = "eglInitialize failed"; e.dpy = EGL_NO_DISPLAY; return false; }
    EGLConfig cfg = nullptr;
    if (!chooseConfig(e.dpy, windowSurface ? EGL_WINDOW_BIT : EGL_PBUFFER_BIT, cfg)) {
        err = "eglChooseConfig failed (stencil8 required)";
        eglTerminate(e.dpy); e.dpy = EGL_NO_DISPLAY; return false;
    }
    const EGLint ctxAttrs[] = {EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE};
    e.ctx = eglCreateContext(e.dpy, cfg, EGL_NO_CONTEXT, ctxAttrs);
    if (e.ctx == EGL_NO_CONTEXT) {
        err = "eglCreateContext failed";
        eglTerminate(e.dpy); e.dpy = EGL_NO_DISPLAY; return false;
    }
    if (windowSurface) {
        const EGLint attrs[] = {EGL_NONE};
        e.surf = eglCreateWindowSurface(e.dpy, cfg, (EGLNativeWindowType)window, attrs);
    } else {
        const EGLint attrs[] = {EGL_WIDTH, std::max(1, pbW), EGL_HEIGHT, std::max(1, pbH), EGL_NONE};
        e.surf = eglCreatePbufferSurface(e.dpy, cfg, attrs);
    }
    if (e.surf == EGL_NO_SURFACE) {
        err = "eglCreateSurface failed";
        eglDestroyContext(e.dpy, e.ctx); e.ctx = EGL_NO_CONTEXT;
        eglTerminate(e.dpy); e.dpy = EGL_NO_DISPLAY; return false;
    }
    if (!eglMakeCurrent(e.dpy, e.surf, e.surf, e.ctx)) {
        err = "eglMakeCurrent failed";
        eglDestroySurface(e.dpy, e.surf); e.surf = EGL_NO_SURFACE;
        eglDestroyContext(e.dpy, e.ctx); e.ctx = EGL_NO_CONTEXT;
        eglTerminate(e.dpy); e.dpy = EGL_NO_DISPLAY; return false;
    }
    eglSwapInterval(e.dpy, 1);
    e.width = std::max(1, pbW); e.height = std::max(1, pbH);
    return true;
}

// ------------------------------------------------------------------ multithreaded session
struct TexUpload { uint32_t id; int w, h; std::vector<uint8_t> pixels; bool release = false; };

struct Session {
    void* window = nullptr;
    int initW = 1, initH = 1;
    int workThreads = 3;

    std::mutex mtx;
    std::condition_variable cv;

    // raw frame mailbox (JS -> pipeline)
    std::string rawFrame;
    uint64_t rawSeq = 0;
    bool hasRaw = false;
    uint64_t droppedRaw = 0;

    // prepared frame mailbox (pipeline -> GL)
    std::shared_ptr<PreparedFrame> readyFrame;
    uint64_t readySeq = 0;
    bool hasReady = false;
    uint64_t droppedReady = 0;

    // textures (JS -> GL)
    std::vector<TexUpload> uploads;

    bool stop = false;

    // stats
    bool ready = false;
    bool available = true;
    int gen = 0;
    uint64_t rendered = 0;
    uint64_t dropped = 0;
    float lastMs = 0.f;
    float parseMs = 0.f;
    float prepMs = 0.f;
    uint32_t drawCalls = 0;
    uint32_t ops = 0;
    size_t frameBytes = 0;
    std::string error;
    std::string glDesc;
    std::atomic<uint64_t> parsedFrames{0};

    std::thread pipelineThread;
    std::thread glThread;
    std::unique_ptr<WorkerPool> pool;
};

static std::mutex gHubMutex;
static std::shared_ptr<Session> gSession;
static std::atomic<int> gGenCounter{0};
static std::atomic<bool> gAvailable{true};

static void pipelineLoop(std::shared_ptr<Session> s) {
    WorkerPool* pool = s->pool.get();
    for (;;) {
        std::string frame;
        uint64_t seq = 0;
        {
            std::unique_lock<std::mutex> lk(s->mtx);
            s->cv.wait(lk, [&]() { return s->stop || s->hasRaw; });
            if (s->stop) break;
            frame = std::move(s->rawFrame);
            s->rawFrame.clear();
            seq = s->rawSeq;
            s->hasRaw = false;
        }
        auto t0 = std::chrono::steady_clock::now();
        auto pf = std::make_shared<PreparedFrame>();
        pf->workerThreads = pool ? pool->size() : 1;
        uint32_t ops = 0;
        float workerMs = 0.f;
        if (pool) pool->parseParallel(frame, pf->cmds, ops, workerMs);
        else {
            // fallback single-thread parse (pool missing)
            PreparedCmd tmp;
            const char* p = frame.data(); const char* end = p + frame.size();
            while (p < end) {
                const char* nl = (const char*)std::memchr(p, '\n', (size_t)(end - p));
                const char* le = nl ? nl : end;
                if (parseLine(p, le, tmp)) { pf->cmds.emplace_back(std::move(tmp)); tmp = PreparedCmd(); }
                if (!nl) break; p = nl + 1;
            }
            ops = (uint32_t)pf->cmds.size();
        }
        auto t1 = std::chrono::steady_clock::now();
        pf->ops = ops;
        pf->prepMs = workerMs;
        pf->parseMs = std::chrono::duration<float, std::milli>(t1 - t0).count();
        if (s->stop) break;
        {
            std::lock_guard<std::mutex> lk(s->mtx);
            if (s->hasReady) s->droppedReady++;
            s->readyFrame = std::move(pf);
            s->readySeq = seq;
            s->hasReady = true;
        }
        s->cv.notify_all();
        s->parsedFrames.fetch_add(1);
    }
}

static void glThreadLoop(std::shared_ptr<Session> s) {
    EglCtx egl;
    std::string err;
    if (!createEglCommon(egl, true, s->window, 0, 0, err)) {
        {
            std::lock_guard<std::mutex> lk(s->mtx);
            s->error = "EGL init failed: " + err;
            s->ready = false;
            s->available = false;
        }
        gAvailable.store(false);
        LVLOG("EGL init failed: %s", err.c_str());
        return;
    }
    int sw = s->initW, sh = s->initH;
    egl.querySize(sw, sh);
    if (sw <= 1 || sh <= 1) { sw = std::max(2, s->initW); sh = std::max(2, s->initH); }
    auto renderer = std::make_unique<GlRenderer>();
    if (!renderer->init(sw, sh, err)) {
        {
            std::lock_guard<std::mutex> lk(s->mtx);
            s->error = "GL init failed: " + err;
            s->ready = false;
            s->available = false;
        }
        gAvailable.store(false);
        LVLOG("GL init failed: %s", err.c_str());
        return;
    }
    int myGen = 1000 + (++gGenCounter);
    {
        std::lock_guard<std::mutex> lk(s->mtx);
        s->gen = myGen;
        s->ready = true;
        s->available = true;
        s->glDesc = renderer->glRendererName_ + " | " + renderer->glVersion_;
    }
    gAvailable.store(true);
    LVLOG("C++ GL renderer ready: %s (threads=%d)", s->glDesc.c_str(), s->workThreads);

    for (;;) {
        std::vector<TexUpload> ups;
        std::shared_ptr<PreparedFrame> frame;
        {
            std::unique_lock<std::mutex> lk(s->mtx);
            s->cv.wait(lk, [&]() { return s->stop || !s->uploads.empty() || s->hasReady; });
            if (s->stop) break;
            // v2.0.3：每拍最多消费 1 个纹理上传（原实现一次把队列里所有 648² 纹理全传完，预取/冷启动时
            // 一帧里连续上传多张 1.6MB 纹理会把 GL 线程预算打爆 → 掉帧/卡顿）。其余留到后续拍，画面最多晚 1~2 帧。
            if (!s->uploads.empty()) {
                ups.push_back(std::move(s->uploads.front()));
                s->uploads.erase(s->uploads.begin());
            }
            if (s->hasReady) {
                frame = std::move(s->readyFrame);
                s->hasReady = false;
            }
        }
        for (auto& u : ups) {
            if (u.release) renderer->releaseTexture(u.id);
            else renderer->uploadTexture(u.id, u.w, u.h, u.pixels.data(), u.pixels.size());
        }
        if (frame) {
            auto t0 = std::chrono::steady_clock::now();
            int nw = 1, nh = 1;
            egl.querySize(nw, nh);
            bool ok = renderer->render(*frame, nw, nh);
            if (ok) ok = egl.swap();
            auto t1 = std::chrono::steady_clock::now();
            float ms = std::chrono::duration<float, std::milli>(t1 - t0).count();
            {
                std::lock_guard<std::mutex> lk(s->mtx);
                s->lastMs = ms;
                s->parseMs = frame->parseMs;
                s->prepMs = frame->prepMs;
                s->drawCalls = renderer->drawCalls_;
                s->ops = renderer->lastOps_;
                s->frameBytes = 0;
                if (ok) {
                    s->rendered++;
                    s->dropped = s->droppedRaw + s->droppedReady;
                    s->error.clear();
                } else {
                    s->error = "eglSwapBuffers failed";
                }
            }
        }
    }
    {
        std::lock_guard<std::mutex> lk(s->mtx);
        s->ready = false;
    }
    renderer.reset();
    egl.destroy();
}

static void destroySessionLocked() {
    std::shared_ptr<Session> s = gSession;
    gSession.reset();
    if (!s) return;
    {
        std::lock_guard<std::mutex> lk(s->mtx);
        s->stop = true;
        s->hasRaw = false;
        s->hasReady = false;
        s->rawFrame.clear();
        s->readyFrame.reset();
        s->uploads.clear();
    }
    s->cv.notify_all();
    if (s->pipelineThread.joinable()) s->pipelineThread.join();
    if (s->pool) s->pool->stop();
    if (s->glThread.joinable()) s->glThread.join();
    // ANativeWindow 引用由 GL 线程的 EglCtx 接管并在销毁时释放
    s->window = nullptr;
}

static bool startSessionLocked(void* window, int w, int h) {
    destroySessionLocked();
    auto s = std::make_shared<Session>();
    s->window = window;
    s->initW = std::max(1, w);
    s->initH = std::max(1, h);
    unsigned hw = std::thread::hardware_concurrency();
    if (hw < 2) hw = 2;
    s->workThreads = (int)std::min(4u, std::max(2u, hw > 2 ? hw - 1 : 2u));
    s->pool = std::make_unique<WorkerPool>(s->workThreads);
    gAvailable.store(true);
    gSession = s;
    s->pipelineThread = std::thread(pipelineLoop, s);
    s->glThread = std::thread(glThreadLoop, s);
    return true;
}

// Public API used by JNI + host test
static void surfaceCreated(void* window, int w, int h) {
    std::lock_guard<std::mutex> lk(gHubMutex);
    startSessionLocked(window, w, h);
}
static void surfaceResize(int w, int h) {
    std::shared_ptr<Session> s;
    { std::lock_guard<std::mutex> lk(gHubMutex); s = gSession; }
    if (!s) return;
    std::lock_guard<std::mutex> lk(s->mtx);
    s->initW = std::max(1, w);
    s->initH = std::max(1, h);
}
static void surfaceDestroyed() {
    std::lock_guard<std::mutex> lk(gHubMutex);
    destroySessionLocked();
}
static bool uploadTex(uint32_t id, int w, int h, const uint8_t* data, size_t len) {
    if (w <= 0 || h <= 0 || len < (size_t)w * (size_t)h * 4) return false;
    std::shared_ptr<Session> s;
    { std::lock_guard<std::mutex> lk(gHubMutex); s = gSession; }
    if (!s) return false;
    std::lock_guard<std::mutex> lk(s->mtx);
    if (s->uploads.size() >= 128) return false;
    TexUpload u;
    u.id = id; u.w = w; u.h = h;
    size_t bytes = (size_t)w * (size_t)h * 4;
    u.pixels.assign(data, data + bytes);
    s->uploads.emplace_back(std::move(u));
    s->cv.notify_all();
    return true;
}
static bool releaseTex(uint32_t id) {
    std::shared_ptr<Session> s;
    { std::lock_guard<std::mutex> lk(gHubMutex); s = gSession; }
    if (!s) return false;
    std::lock_guard<std::mutex> lk(s->mtx);
    if (s->stop || s->uploads.size() >= 128) return false;
    TexUpload u;
    u.id = id; u.release = true;
    s->uploads.emplace_back(std::move(u));
    s->cv.notify_all();
    return true;
}
static bool submitFrame(std::string frame) {
    std::shared_ptr<Session> s;
    { std::lock_guard<std::mutex> lk(gHubMutex); s = gSession; }
    if (!s) return false;
    std::lock_guard<std::mutex> lk(s->mtx);
    if (s->stop) return false;
    if (s->hasRaw) s->droppedRaw++;
    s->rawFrame = std::move(frame);
    s->rawSeq++;
    s->hasRaw = true;
    s->cv.notify_all();
    return true;
}
static bool ready() {
    std::lock_guard<std::mutex> lk(gHubMutex);
    if (!gSession) return false;
    std::lock_guard<std::mutex> lk2(gSession->mtx);
    return gSession->ready;
}
static bool available() { return gAvailable.load(); }
static void setAvailable(bool v) { gAvailable.store(v); }
static int generation() {
    std::lock_guard<std::mutex> lk(gHubMutex);
    if (!gSession) return 0;
    std::lock_guard<std::mutex> lk2(gSession->mtx);
    return gSession->gen;
}

static std::string jsonEscape(const std::string& s) {
    std::string o;
    o.reserve(s.size() + 8);
    for (char ch : s) {
        switch (ch) {
            case '"': o += "\\\""; break;
            case '\\': o += "\\\\"; break;
            case '\n': o += "\\n"; break;
            case '\r': o += "\\r"; break;
            default: o.push_back(ch);
        }
    }
    return o;
}
static std::string statsJson() {
    std::shared_ptr<Session> s;
    { std::lock_guard<std::mutex> lk(gHubMutex); s = gSession; }
    if (!s) {
        return "{\"ready\":false,\"gen\":0,\"rendered\":0,\"dropped\":0,\"lastMs\":0,\"parseMs\":0,\"prepMs\":0,\"drawCalls\":0,\"ops\":0,\"frameBytes\":0,\"gl\":\"\",\"error\":\"no surface\",\"backend\":\"lvgl-cpp\",\"threads\":0,\"workers\":0,\"version\":\"" LVGL_CPP_VERSION "\"}";
    }
    std::lock_guard<std::mutex> lk(s->mtx);
    char buf[1024];
    std::snprintf(buf, sizeof(buf),
        "{\"ready\":%s,\"gen\":%d,\"rendered\":%llu,\"dropped\":%llu,\"lastMs\":%.3f,\"parseMs\":%.3f,\"prepMs\":%.3f,"
        "\"drawCalls\":%u,\"ops\":%u,\"frameBytes\":%zu,\"gl\":\"%s\",\"error\":\"%s\",\"backend\":\"lvgl-cpp\","
        "\"threads\":%d,\"workers\":%d,\"version\":\"" LVGL_CPP_VERSION "\"}",
        s->ready ? "true" : "false", s->gen,
        (unsigned long long)s->rendered, (unsigned long long)(s->droppedRaw + s->droppedReady),
        s->lastMs, s->parseMs, s->prepMs,
        s->drawCalls, s->ops, s->frameBytes,
        jsonEscape(s->glDesc).c_str(), jsonEscape(s->error).c_str(),
        s->workThreads + 2, s->workThreads);
    return std::string(buf);
}

} // namespace lvgl

// ------------------------------------------------------------------ JNI bridge (Android)
#ifdef __ANDROID__
extern "C" JNIEXPORT jint JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlCapable(JNIEnv*, jclass) {
    return 1;
}

extern "C" JNIEXPORT jboolean JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlSurfaceCreated(JNIEnv* env, jclass, jobject surface, jint w, jint h) {
    if (!surface) return JNI_FALSE;
    ANativeWindow* win = ANativeWindow_fromSurface(env, surface);
    if (!win) return JNI_FALSE;
    lvgl::setAvailable(true);
    lvgl::surfaceCreated((void*)win, w, h);
    return JNI_TRUE;
}

extern "C" JNIEXPORT void JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlSurfaceResize(JNIEnv*, jclass, jint w, jint h) {
    lvgl::surfaceResize(w, h);
}

extern "C" JNIEXPORT void JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlSurfaceDestroyed(JNIEnv*, jclass) {
    lvgl::surfaceDestroyed();
}

extern "C" JNIEXPORT jboolean JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlUploadTex(JNIEnv* env, jclass, jint id, jint w, jint h, jbyteArray pixels) {
    if (!pixels || w <= 0 || h <= 0) return JNI_FALSE;
    jsize len = env->GetArrayLength(pixels);
    if (len < w * h * 4) return JNI_FALSE;
    std::vector<uint8_t> buf((size_t)len);
    env->GetByteArrayRegion(pixels, 0, len, (jbyte*)buf.data());
    return lvgl::uploadTex((uint32_t)id, w, h, buf.data(), buf.size()) ? JNI_TRUE : JNI_FALSE;
}

extern "C" JNIEXPORT jboolean JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlReleaseTex(JNIEnv*, jclass, jint id) {
    if (id <= 0) return JNI_FALSE;
    return lvgl::releaseTex((uint32_t)id) ? JNI_TRUE : JNI_FALSE;
}

extern "C" JNIEXPORT jboolean JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlFrame(JNIEnv* env, jclass, jstring frame) {
    if (!frame) return JNI_FALSE;
    const char* utf = env->GetStringUTFChars(frame, nullptr);
    if (!utf) return JNI_FALSE;
    jsize len = env->GetStringUTFLength(frame);
    std::string s(utf, (size_t)len);
    env->ReleaseStringUTFChars(frame, utf);
    return lvgl::submitFrame(std::move(s)) ? JNI_TRUE : JNI_FALSE;
}

extern "C" JNIEXPORT jint JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlReady(JNIEnv*, jclass) {
    return lvgl::ready() ? 1 : 0;
}

extern "C" JNIEXPORT jint JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlAvailable(JNIEnv*, jclass) {
    return lvgl::available() ? 1 : 0;
}

extern "C" JNIEXPORT jint JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlGeneration(JNIEnv*, jclass) {
    return lvgl::generation();
}

extern "C" JNIEXPORT jstring JNICALL
Java_com_lambvespers_game_LVNativeBridge_nativeCppGlStats(JNIEnv* env, jclass) {
    std::string s = lvgl::statsJson();
    return env->NewStringUTF(s.c_str());
}
#endif

// ------------------------------------------------------------------ host test harness
#ifdef LVGL_HOST_TEST
#include <cstdio>
#include <fstream>
#include <sstream>
#include <dirent.h>

static bool readFile(const std::string& path, std::string& out) {
    std::ifstream f(path, std::ios::binary);
    if (!f) return false;
    std::ostringstream ss;
    ss << f.rdbuf();
    out = ss.str();
    return true;
}

static int hostCapture(const std::string& framePath, const std::string& texDir, const std::string& outPpm) {
    std::string frame;
    if (!readFile(framePath, frame)) { std::fprintf(stderr, "read frame failed: %s\n", framePath.c_str()); return 2; }
    // first line S w h
    int w = 0, h = 0;
    {
        const char* p = frame.c_str();
        const char* end = p + frame.size();
        while (p < end && *p != '\n') ++p;
        std::string first(frame.c_str(), (size_t)(p - frame.c_str()));
        std::stringstream ss(first);
        std::string tag; ss >> tag >> w >> h;
    }
    if (w <= 0 || h <= 0) { std::fprintf(stderr, "bad S line\n"); return 2; }
    lvgl::EglCtx egl;
    std::string err;
    if (!lvgl::createEglCommon(egl, false, nullptr, w, h, err)) {
        std::fprintf(stderr, "EGL failed: %s\n", err.c_str());
        return 3;
    }
    lvgl::GlRenderer r;
    if (!r.init(w, h, err)) { std::fprintf(stderr, "GL init failed: %s\n", err.c_str()); return 3; }
    // upload raw textures: each file "<id>.raw" = int32 w, int32 h, RGBA bytes (little endian)
    int ntex = 0;
    DIR* d = opendir(texDir.c_str());
    if (d) {
        struct dirent* ent;
        while ((ent = readdir(d)) != nullptr) {
            std::string name = ent->d_name;
            if (name.size() < 5 || name.substr(name.size() - 4) != ".raw") continue;
            std::string raw;
            if (!readFile(texDir + "/" + name, raw) || raw.size() < 8) continue;
            int32_t tw = 0, th = 0;
            std::memcpy(&tw, raw.data(), 4);
            std::memcpy(&th, raw.data() + 4, 4);
            if (tw <= 0 || th <= 0 || raw.size() < 8 + (size_t)tw * th * 4) continue;
            uint32_t id = (uint32_t)std::strtoul(name.c_str(), nullptr, 10);
            r.uploadTexture(id, tw, th, (const uint8_t*)raw.data() + 8, raw.size() - 8);
            ntex++;
        }
        closedir(d);
    }
    // Parallel parse via worker pool
    lvgl::WorkerPool pool(std::min(4, std::max(2, (int)std::thread::hardware_concurrency())));
    lvgl::PreparedFrame pf;
    pf.workerThreads = pool.size();
    uint32_t ops = 0; float workerMs = 0.f;
    auto t0 = std::chrono::steady_clock::now();
    pool.parseParallel(frame, pf.cmds, ops, workerMs);
    auto t1 = std::chrono::steady_clock::now();
    pf.ops = ops; pf.prepMs = workerMs;
    pf.parseMs = std::chrono::duration<float, std::milli>(t1 - t0).count();
    r.render(pf, w, h);
    std::vector<uint8_t> buf((size_t)w * h * 4);
    glPixelStorei(GL_PACK_ALIGNMENT, 1);
    glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, buf.data());
    std::vector<uint8_t> out;
    out.reserve((size_t)w * h * 3);
    for (int y = h - 1; y >= 0; --y) {
        const uint8_t* row = buf.data() + (size_t)y * w * 4;
        for (int x = 0; x < w; ++x) {
            out.push_back(row[x * 4]); out.push_back(row[x * 4 + 1]); out.push_back(row[x * 4 + 2]);
        }
    }
    std::ofstream of(outPpm, std::ios::binary);
    of << "P6\n" << w << " " << h << "\n255\n";
    of.write((const char*)out.data(), (std::streamsize)out.size());
    std::printf("cpp capture rendered: %dx%d tex=%d ops=%u threads=%d parseMs=%.3f workerMs=%.3f drawCalls=%u renderMs=%.3f -> %s\n",
                w, h, ntex, ops, pool.size(), pf.parseMs, workerMs, r.drawCalls_, r.lastRenderMs_, outPpm.c_str());
    return 0;
}

static int hostSmoke() {
    const int W = 320, H = 180;
    lvgl::EglCtx egl;
    std::string err;
    if (!lvgl::createEglCommon(egl, false, nullptr, W, H, err)) {
        std::fprintf(stderr, "skip host EGL smoke (no EGL display): %s\n", err.c_str());
        return 0;
    }
    lvgl::GlRenderer r;
    if (!r.init(W, H, err)) { std::fprintf(stderr, "GL init failed: %s\n", err.c_str()); return 1; }
    uint8_t tex[16] = {255,0,0,255, 255,0,0,255, 255,0,0,255, 255,0,0,255};
    if (!r.uploadTexture(7, 2, 2, tex, sizeof(tex))) return 1;
    std::string frame =
        "S 320 180\n"
        "R 0 0 255 255 0 0 0 320 180\n"
        "C 0 0 320 180\n"
        "F 0 255 0 255 0 1 4 40 40 120 40 120 120 40 120\n"
        "G 0 1 0 0 320 0 1 2 0 255 0 0 255 1 0 255 0 255 1 4 180 40 280 40 280 120 180 120\n"
        "K 255 255 255 255 0 6 1 2 40 150 280 150\n"
        "T 7 0.5 0 0 240 10 300 10 300 30 240 30 0 0 1 1\n"
        "U\n";
    lvgl::WorkerPool pool(3);
    lvgl::PreparedFrame pf; uint32_t ops = 0; float wms = 0.f;
    pool.parseParallel(frame, pf.cmds, ops, wms); pf.ops = ops;
    r.render(pf, W, H);
    std::vector<uint8_t> buf((size_t)W * H * 4);
    glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, buf.data());
    auto px = [&](int x, int y) {
        int gy = H - 1 - y;
        size_t i = ((size_t)gy * W + x) * 4;
        return std::array<int, 4>{buf[i], buf[i + 1], buf[i + 2], buf[i + 3]};
    };
    auto bg = px(2, 2);
    auto g = px(80, 80);
    auto t = px(270, 20);
    auto k = px(160, 150);
    auto grad = px(230, 80);
    std::printf("smoke bg=%d,%d,%d fill=%d,%d,%d tex=%d,%d,%d stroke=%d,%d,%d grad=%d,%d,%d ops=%u\n",
                bg[0], bg[1], bg[2], g[0], g[1], g[2], t[0], t[1], t[2], k[0], k[1], k[2], grad[0], grad[1], grad[2], ops);
    bool ok = (bg[2] > 200 && bg[0] < 30) && (g[1] > 220 && g[0] < 40) &&
              (t[0] > 100 && t[2] > 100 && t[1] < 40) &&
              (k[0] > 200 && k[1] > 200 && k[2] > 200) && (grad[0] > 60 && grad[1] > 60);
    std::printf("smoke %s\n", ok ? "PASS" : "FAIL");
    return ok ? 0 : 1;
}

static int hostHole() {
    const int W = 120, H = 120;
    lvgl::EglCtx egl; std::string err;
    if (!lvgl::createEglCommon(egl, false, nullptr, W, H, err)) return 0;
    lvgl::GlRenderer r;
    if (!r.init(W, H, err)) return 1;
    std::string frame =
        "S 120 120\n"
        "R 0 0 0 255 0 0 0 120 120\n"
        "F 255 0 0 255 0 2 4 10 10 110 10 110 110 10 110 4 40 40 40 80 80 80 80 40\n";
    lvgl::WorkerPool pool(2);
    lvgl::PreparedFrame pf; uint32_t ops = 0; float wms = 0.f;
    pool.parseParallel(frame, pf.cmds, ops, wms); pf.ops = ops;
    r.render(pf, W, H);
    std::vector<uint8_t> buf((size_t)W * H * 4);
    glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, buf.data());
    auto px = [&](int x, int y) {
        int gy = H - 1 - y; size_t i = ((size_t)gy * W + x) * 4;
        return std::array<int, 4>{buf[i], buf[i + 1], buf[i + 2], buf[i + 3]};
    };
    auto ring = px(25, 25); auto hole = px(60, 60);
    bool ok = ring[0] > 220 && ring[1] < 30 && hole[0] < 30 && hole[1] < 30;
    std::printf("hole ring=%d,%d,%d hole=%d,%d,%d %s\n", ring[0], ring[1], ring[2], hole[0], hole[1], hole[2], ok ? "PASS" : "FAIL");
    return ok ? 0 : 1;
}

int main(int argc, char** argv) {
    if (argc >= 2 && std::strcmp(argv[1], "smoke") == 0) return hostSmoke();
    if (argc >= 2 && std::strcmp(argv[1], "hole") == 0) return hostHole();
    if (argc >= 5 && std::strcmp(argv[1], "capture") == 0) return hostCapture(argv[2], argv[3], argv[4]);
    std::fprintf(stderr, "usage: %s smoke|hole|capture <frame> <texdir> <out.ppm>\n", argv[0]);
    return 2;
}
#endif