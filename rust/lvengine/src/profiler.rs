//! 剖析器：updates / render / present / total 移动平均（k = 0.08）与最近一帧明细。
//! 与 src/engine.js 的 LVEngine.profiler 输出字段一致。

#[derive(Clone, Copy, Debug, Default)]
pub struct StageAvg {
    pub update: f64,
    pub render: f64,
    pub present: f64,
    pub total: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StageLast {
    pub update: f64,
    pub render: f64,
    pub present: f64,
    pub total: f64,
    pub steps: u32,
}

#[derive(Clone, Debug)]
pub struct Profiler {
    pub avg: StageAvg,
    pub last: StageLast,
    pub samples: u64,
    pub overlay_on: bool,
    pub last_paint: f64,
}

impl Default for Profiler {
    fn default() -> Self {
        Self::new()
    }
}

impl Profiler {
    pub fn new() -> Self {
        Profiler {
            avg: StageAvg::default(),
            last: StageLast::default(),
            samples: 0,
            overlay_on: false,
            last_paint: 0.0,
        }
    }

    /// 结算一帧（对应 JS profiler.endFrame）：移动平均 + 最近帧明细；返回本帧 total（ms）。
    pub fn end_frame(&mut self, u: f64, r: f64, p: f64, steps: u32) -> f64 {
        let total = u + r + p;
        let k = 0.08;
        self.avg.update += (u - self.avg.update) * k;
        self.avg.render += (r - self.avg.render) * k;
        self.avg.present += (p - self.avg.present) * k;
        self.avg.total += (total - self.avg.total) * k;
        self.last = StageLast {
            update: u,
            render: r,
            present: p,
            total,
            steps,
        };
        self.samples += 1;
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_average_converges() {
        let mut p = Profiler::new();
        for _ in 0..200 {
            p.end_frame(2.0, 6.0, 8.0, 1);
        }
        assert!((p.avg.update - 2.0).abs() < 0.05);
        assert!((p.avg.render - 6.0).abs() < 0.05);
        assert!((p.avg.present - 8.0).abs() < 0.05);
        assert!((p.avg.total - 16.0).abs() < 0.05);
        assert_eq!(p.samples, 200);
        assert_eq!(p.last.steps, 1);
        assert!((p.last.total - 16.0).abs() < 1e-9);
    }
}