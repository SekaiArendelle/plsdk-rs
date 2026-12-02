//! Wire colours, switch states, and circuit tags used by the model.

use std::fmt;

/// A wire colour and its exact `.plsav` representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WireColor {
    /// Black wire (黑色导线).
    Black,
    /// Blue wire (蓝色导线).
    #[default]
    Blue,
    /// Red wire (红色导线).
    Red,
    /// Green wire (绿色导线).
    Green,
    /// Yellow wire (黄色导线).
    Yellow,
}

impl WireColor {
    const ALL: [Self; 5] = [
        Self::Black,
        Self::Blue,
        Self::Red,
        Self::Green,
        Self::Yellow,
    ];

    /// Returns this colour's `.plsav` wire value.
    pub const fn as_plsav_str(self) -> &'static str {
        match self {
            Self::Black => "黑色导线",
            Self::Blue => "蓝色导线",
            Self::Red => "红色导线",
            Self::Green => "绿色导线",
            Self::Yellow => "黄色导线",
        }
    }

    /// Parses a `.plsav` wire value, if it is a known colour.
    pub fn from_plsav_str(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|color| color.as_plsav_str() == value)
    }

    /// Returns all wire colours in stable enum order.
    pub const fn all() -> &'static [Self] {
        &Self::ALL
    }
}

impl fmt::Display for WireColor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_plsav_str())
    }
}

/// A binary switch state (`OFF`/`ON`, wire values `0`/`1`).
///
/// The DPDT switch does **not** use this type: like the SPDT switch it uses
/// [`PdtSwitchState`], whose `RIGHT` value is `2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i64)]
pub enum SwitchState {
    /// The switch is off.
    Off = 0,
    /// The switch is on.
    On = 1,
}

impl SwitchState {
    /// Returns this state's integer wire value.
    pub const fn as_i64(self) -> i64 {
        self as i64
    }

    /// Parses an integer wire value, if it is a known state.
    pub const fn from_i64(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::Off),
            1 => Some(Self::On),
            _ => None,
        }
    }
}

/// A three-position switch state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i64)]
pub enum PdtSwitchState {
    /// The switch is off.
    Off = 0,
    /// The switch is connected to the left position.
    Left = 1,
    /// The switch is connected to the right position.
    Right = 2,
}

impl PdtSwitchState {
    /// Returns this state's integer wire value.
    pub const fn as_i64(self) -> i64 {
        self as i64
    }

    /// Parses an integer wire value, if it is a known state.
    pub const fn from_i64(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::Off),
            1 => Some(Self::Left),
            2 => Some(Self::Right),
            _ => None,
        }
    }
}

/// A circuit or community tag with its exact Python enum string value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tag {
    /// 知识库.
    KnowledgeBase,
    /// 精选.
    Featured,
    /// 小学.
    PrimarySchool,
    /// 高中.
    HighSchool,
    /// 初中.
    MiddleSchool,
    /// 大学.
    University,
    /// 专科.
    JuniorCollege,
    /// 娱乐实验.
    EntertainmentExperiment,
    /// 小作品.
    SmallWork,
    /// 教学实验.
    TeachingExperiment,
    /// 禁止改编.
    NoRemix,
    /// 精选申请.
    FeaturedApplication,
    /// BUG.
    Bug,
    /// 交流.
    Communication,
    /// 小说专区.
    NovelArea,
    /// 聊天.
    Chat,
    /// 问与答.
    QuestionsAndAnswers,
    /// 逻辑电路.
    LogicCircuit,
    /// 直流电路.
    DirectCurrentCircuit,
    /// 交流电路.
    AlternatingCurrentCircuit,
    /// 电子电路.
    ElectronicCircuit,
    /// 兴趣.
    Interest,
}

impl Tag {
    /// Returns this tag's exact Python string value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KnowledgeBase => "知识库",
            Self::Featured => "精选",
            Self::PrimarySchool => "小学",
            Self::HighSchool => "高中",
            Self::MiddleSchool => "初中",
            Self::University => "大学",
            Self::JuniorCollege => "专科",
            Self::EntertainmentExperiment => "娱乐实验",
            Self::SmallWork => "小作品",
            Self::TeachingExperiment => "教学实验",
            Self::NoRemix => "禁止改编",
            Self::FeaturedApplication => "精选申请",
            Self::Bug => "BUG",
            Self::Communication => "交流",
            Self::NovelArea => "小说专区",
            Self::Chat => "聊天",
            Self::QuestionsAndAnswers => "问与答",
            Self::LogicCircuit => "逻辑电路",
            Self::DirectCurrentCircuit => "直流电路",
            Self::AlternatingCurrentCircuit => "交流电路",
            Self::ElectronicCircuit => "电子电路",
            Self::Interest => "兴趣",
        }
    }

    /// Parses an exact tag string value.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tag| tag.as_str() == value)
    }

    /// Returns all tags in the Python enum's declared order.
    pub const fn all() -> &'static [Self] {
        &Self::ALL
    }

    const ALL: [Self; 22] = [
        Self::KnowledgeBase,
        Self::Featured,
        Self::PrimarySchool,
        Self::HighSchool,
        Self::MiddleSchool,
        Self::University,
        Self::JuniorCollege,
        Self::EntertainmentExperiment,
        Self::SmallWork,
        Self::TeachingExperiment,
        Self::NoRemix,
        Self::FeaturedApplication,
        Self::Bug,
        Self::Communication,
        Self::NovelArea,
        Self::Chat,
        Self::QuestionsAndAnswers,
        Self::LogicCircuit,
        Self::DirectCurrentCircuit,
        Self::AlternatingCurrentCircuit,
        Self::ElectronicCircuit,
        Self::Interest,
    ];
}

impl fmt::Display for Tag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::{PdtSwitchState, SwitchState, Tag, WireColor};

    #[test]
    fn wire_colors_match_and_round_trip_the_wire_values() {
        let expected = ["黑色导线", "蓝色导线", "红色导线", "绿色导线", "黄色导线"];
        assert_eq!(WireColor::all().len(), expected.len());
        for (color, value) in WireColor::all().iter().zip(expected) {
            assert_eq!(color.as_plsav_str(), value);
            assert_eq!(WireColor::from_plsav_str(value), Some(*color));
            assert_eq!(color.to_string(), value);
        }
        assert_eq!(WireColor::default(), WireColor::Blue);
        assert_eq!(WireColor::from_plsav_str("unknown"), None);
    }

    #[test]
    fn switch_states_round_trip_integer_values() {
        for (state, value) in [(SwitchState::Off, 0), (SwitchState::On, 1)] {
            assert_eq!(state.as_i64(), value);
            assert_eq!(SwitchState::from_i64(value), Some(state));
        }
        for (state, value) in [
            (PdtSwitchState::Off, 0),
            (PdtSwitchState::Left, 1),
            (PdtSwitchState::Right, 2),
        ] {
            assert_eq!(state.as_i64(), value);
            assert_eq!(PdtSwitchState::from_i64(value), Some(state));
        }
        assert_eq!(SwitchState::from_i64(-1), None);
        assert_eq!(PdtSwitchState::from_i64(3), None);
    }

    #[test]
    fn tags_match_and_round_trip_the_python_values() {
        let expected = [
            "知识库",
            "精选",
            "小学",
            "高中",
            "初中",
            "大学",
            "专科",
            "娱乐实验",
            "小作品",
            "教学实验",
            "禁止改编",
            "精选申请",
            "BUG",
            "交流",
            "小说专区",
            "聊天",
            "问与答",
            "逻辑电路",
            "直流电路",
            "交流电路",
            "电子电路",
            "兴趣",
        ];
        assert_eq!(Tag::all().len(), expected.len());
        for (tag, value) in Tag::all().iter().zip(expected) {
            assert_eq!(tag.as_str(), value);
            assert_eq!(Tag::from_str(value), Some(*tag));
            assert_eq!(tag.to_string(), value);
        }
        assert_eq!(Tag::from_str("未定义"), None);
    }
}
