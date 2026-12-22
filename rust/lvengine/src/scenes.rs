//! 场景表（与 src/engine.js 的 LVEngine.scenes.defs 一一对应）。
//! 原生内核只关心 gameplay 标志（DRS 生效条件），渲染缩放 / 回调仍在 JS 侧。

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SceneId {
    Boot = 0,
    Attract = 1,
    Chapter = 2,
    Base = 3,
    Road = 4,
    Interior = 5,
    Paused = 6,
    Boat = 7,
    Evac3d = 8,
    Dead = 9,
    Over = 10,
}

pub const SCENE_COUNT: usize = 11;

impl SceneId {
    pub fn from_i32(v: i32) -> SceneId {
        match v {
            1 => SceneId::Attract,
            2 => SceneId::Chapter,
            3 => SceneId::Base,
            4 => SceneId::Road,
            5 => SceneId::Interior,
            6 => SceneId::Paused,
            7 => SceneId::Boat,
            8 => SceneId::Evac3d,
            9 => SceneId::Dead,
            10 => SceneId::Over,
            _ => SceneId::Boot,
        }
    }

    pub fn index(self) -> i32 {
        self as i32
    }

    pub fn gameplay(self) -> bool {
        matches!(
            self,
            SceneId::Chapter | SceneId::Base | SceneId::Road | SceneId::Interior | SceneId::Paused
        )
    }

    pub fn scan_only(self) -> bool {
        matches!(self, SceneId::Evac3d)
    }

    pub fn cinematic(self) -> bool {
        matches!(self, SceneId::Boat | SceneId::Evac3d)
    }

    pub fn label(self) -> &'static str {
        match self {
            SceneId::Boot => "启动",
            SceneId::Attract => "废墟大厅",
            SceneId::Chapter => "章节关卡",
            SceneId::Base => "破晓基地",
            SceneId::Road => "公路驾驶",
            SceneId::Interior => "建筑室内",
            SceneId::Paused => "暂停菜单",
            SceneId::Boat => "乘船航行",
            SceneId::Evac3d => "撤离过场",
            SceneId::Dead => "死亡结算",
            SceneId::Over => "通关结算",
        }
    }

    pub fn all() -> [SceneId; SCENE_COUNT] {
        [
            SceneId::Boot,
            SceneId::Attract,
            SceneId::Chapter,
            SceneId::Base,
            SceneId::Road,
            SceneId::Interior,
            SceneId::Paused,
            SceneId::Boat,
            SceneId::Evac3d,
            SceneId::Dead,
            SceneId::Over,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_ids() {
        for i in 0..SCENE_COUNT as i32 {
            assert_eq!(SceneId::from_i32(i).index(), i);
        }
        assert_eq!(SceneId::from_i32(99), SceneId::Boot);
    }

    #[test]
    fn gameplay_flags_match_js_defs() {
        assert!(SceneId::Chapter.gameplay());
        assert!(SceneId::Base.gameplay());
        assert!(SceneId::Road.gameplay());
        assert!(SceneId::Interior.gameplay());
        assert!(SceneId::Paused.gameplay());
        assert!(!SceneId::Attract.gameplay());
        assert!(!SceneId::Boat.gameplay());
        assert!(!SceneId::Evac3d.gameplay());
        assert!(!SceneId::Dead.gameplay());
        assert!(!SceneId::Over.gameplay());
        assert!(SceneId::Evac3d.scan_only());
        assert!(SceneId::Boat.cinematic());
    }
}