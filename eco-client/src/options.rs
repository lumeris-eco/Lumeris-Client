//! The rows of the Game Settings window and what is set in them.
//!
//! From eco.exe: rows `0xb4a9d8`, `0xb4b770`, `0xb4bdd8` and `0xb4bf28`, reading `eco.ini` `0x87fa20`, its limits `0x87e530`,
//! writing it `0x8861c0`, setting a row `0x7f42a0`, the presets `0x7f2730`. A row holds the number of the text that shows,
//! which is not always the number in the file.

use crate::balloon::Shown;
use crate::field::Ranges;
use crate::hud::Chat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A heading or an empty line.
    Text,
    /// The number of its texts `GAME_SYS_TYPE_n_`, and how many there are.
    Choice(i32, i32),
    /// From 1 to this.
    Slider(i32),
    /// The button that puts the windows back.
    Reset,
    Resolution,
    /// TODO: only the skin that is always there, add the folders in `sprite/interface/ui` once someone has one.
    Skin,
}

/// How the file has it.
#[derive(Clone, Copy)]
enum Stored {
    Number,
    /// Anything but 0 is 1.
    Flag,
    /// 0 is 1, and the rest 0.
    Not,
    /// SHORT, NORMAL or LONG.
    Bubble,
    /// Bit 1 of a number that two rows share.
    Emblem,
    /// Its bits 2 and 8.
    Ring,
}

struct Key {
    section: &'static str,
    name: &'static str,
    stored: Stored,
    /// Without any file, and if only the key is missing.
    defaults: [i32; 2],
    /// Lowest, highest, and what stands for the rest.
    range: (i32, i32, i32),
}

pub struct Row {
    pub kind: Kind,
    /// Of the texts `GAME_SYS_` and `GAME_SYS_TIP_`.
    pub name: &'static str,
    pub tip: &'static str,
    key: Option<Key>,
}

const ANY: (i32, i32, i32) = (i32::MIN, i32::MAX, 0);

const fn head(name: &'static str, tip: &'static str) -> Row {
    Row {
        kind: Kind::Text,
        name,
        tip,
        key: None,
    }
}

const fn row(
    kind: Kind,
    [name, tip]: [&'static str; 2],
    [section, key]: [&'static str; 2],
    stored: Stored,
    defaults: [i32; 2],
    range: (i32, i32, i32),
) -> Row {
    let key = Some(Key {
        section,
        name: key,
        stored,
        defaults,
        range,
    });
    Row {
        kind,
        name,
        tip,
        key,
    }
}

/// Screen, controls, audio and Twitter.
#[rustfmt::skip]
pub const TABS: [&[Row]; 4] = [
    &[
        head("RENDER_TAG0", ""),
        row(Kind::Choice(2, 2), ["RENDER1_0", "D_0_0"], ["Env", "FullScreenOn"], Stored::Flag, [0, 0], ANY),
        Row { kind: Kind::Resolution, ..head("RENDER1_1", "D_0_1") },
        row(Kind::Slider(255), ["RENDER1_2", "D_0_2"], ["Render", "InactiveWinAlpha"], Stored::Number, [255, 0], (1, 255, 192)),
        row(Kind::Slider(255), ["RENDER1_3", "D_0_3"], ["Render", "ActiveWinAlpha"], Stored::Number, [255, 0], (1, 255, 255)),
        row(Kind::Choice(3, 3), ["RENDER1_4", "D_0_4"], ["Render", "ShadowType"], Stored::Number, [2, 0], (0, 2, 0)),
        row(Kind::Slider(50), ["RENDER1_5", "D_0_5"], ["Render", "RenderRangeShadow"], Stored::Number, [30, 0], (1, 50, 30)),
        row(Kind::Slider(255), ["RENDER1_6", "D_0_6"], ["Render", "RenderRangeMapObj"], Stored::Number, [120, 0], (1, 255, 120)),
        row(Kind::Slider(255), ["RENDER1_7", "D_0_7"], ["Render", "RenderRangeChara"], Stored::Number, [120, 0], (1, 255, 120)),
        row(Kind::Choice(9, 3), ["RENDER1_8", "D_0_8"], ["Render", "RenderLevel"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Slider(255), ["RENDER1_9", "D_0_9"], ["Render", "MiniMapAlpha"], Stored::Number, [0, 0], (1, 255, 255)),
        row(Kind::Choice(4, 2), ["RENDER1_10", "D_0_10"], ["Render", "OutlineType"], Stored::Not, [1, 0], (0, 1, 0)),
        row(Kind::Choice(10, 3), ["RENDER1_11", "D_0_11"], ["Render", "AntiAlias"], Stored::Number, [0, 0], (0, 2, 0)),
        Row { kind: Kind::Skin, ..head("RENDER1_12", "D_0_12") },
        row(Kind::Choice(20, 3), ["RENDER3_1", "D_2_1"], ["Render", "LogFontSize"], Stored::Number, [0, 0], (0, 2, 1)),
        head("", ""),
        head("RENDER_TAG1", ""),
        row(Kind::Choice(4, 2), ["RENDER2_0", "D_1_0"], ["Render", "Balloon"], Stored::Number, [0, 0], (0, 1, 1)),
        row(Kind::Choice(11, 3), ["RENDER2_1", "D_1_1"], ["Render", "BalloonDispTime"], Stored::Bubble, [1, 1], ANY),
        row(Kind::Choice(4, 2), ["RENDER2_2", "D_1_2"], ["Render", "ToolTip"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(8, 3), ["RENDER2_3", "D_1_3"], ["Render", "NameType"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(13, 3), ["RENDER2_4", "D_1_4"], ["Render", "HPBarType"], Stored::Number, [0, 1], (0, 2, 0)),
        row(Kind::Choice(31, 3), ["RENDER2_13", "D_1_13"], ["Render", "MobHPBarType"], Stored::Number, [0, 2], (0, 2, 0)),
        row(Kind::Choice(15, 2), ["RENDER2_9", "D_1_9"], ["Render", "MyHPBar"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(15, 2), ["RENDER2_10", "D_1_10"], ["Render", "MyMPBar"], Stored::Number, [1, 0], (0, 1, 0)),
        row(Kind::Choice(15, 2), ["RENDER2_11", "D_1_11"], ["Render", "MySpBar"], Stored::Number, [1, 0], (0, 1, 0)),
        row(Kind::Choice(15, 2), ["RENDER4_1", "D_3_1"], ["Render", "MyEpBar"], Stored::Number, [1, 0], (0, 1, 0)),
        row(Kind::Choice(18, 2), ["RENDER2_12", "D_1_12"], ["Render", "BarPos"], Stored::Number, [0, 1], (0, 1, 0)),
        row(Kind::Choice(8, 3), ["RENDER2_5", "D_1_5"], ["Render", "GolemShopComment"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(8, 3), ["RENDER2_6", "D_1_6"], ["Render", "SignBoardComment"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(27, 3), ["RENDER2_7", "D_1_7"], ["Render", "ObjSignBoardComment"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(8, 3), ["RENDER2_8", "D_1_8"], ["Render", "PlayerBazzer"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(19, 4), ["RENDER3_0", "D_2_0"], ["Render", "GlmRenderType"], Stored::Number, [0, 0], (0, 3, 0)),
        row(Kind::Choice(4, 2), ["RENDER3_2", "D_2_2"], ["Render", "Emblem"], Stored::Emblem, [8, 0], ANY),
        row(Kind::Choice(21, 3), ["RENDER3_4", "D_2_4"], ["Render", "GrpName"], Stored::Number, [0, 0], ANY),
        row(Kind::Choice(22, 3), ["RENDER3_3", "D_2_3"], ["Render", "Emblem"], Stored::Ring, [8, 0], ANY),
        row(Kind::Choice(30, 3), ["RENDER3_13", "D_2_13"], ["Render", "CharaTitle"], Stored::Number, [0, 0], ANY),
        head("", ""),
        head("RENDER_TAG3", ""),
        row(Kind::Choice(30, 3), ["RENDER4_12", "D_3_12"], ["Render", "PartnerTalkBlow"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(30, 3), ["RENDER4_13", "D_3_13"], ["Render", "PartnerTalkLog"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(30, 3), ["RENDER4_16", "D_3_16"], ["Render", "PartnerTrance"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(15, 2), ["RENDER4_17", "D_3_17"], ["Render", "PartnerTranceExp"], Stored::Number, [0, 0], (0, 1, 0)),
        head("", ""),
        head("RENDER_TAG2", ""),
        row(Kind::Choice(26, 3), ["RENDER3_6", "D_2_6"], ["Env", "limit_fps_type"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(4, 2), ["RENDER3_7", "D_2_7"], ["Snd", "mipmap"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["RENDER3_8", "D_2_8"], ["Env", "SoftWareCursor"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(15, 2), ["RENDER3_9", "D_2_9"], ["Render", "GardenRopeDisp"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["RENDER3_10", "D_2_10"], ["Render", "ScrQuake"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["RENDER3_11", "D_2_11"], ["Render", "WeaponEverVisible"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["RENDER4_7", "D_3_7"], ["Render", "SimpleModel"], Stored::Number, [1, 1], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["RENDER3_12", "D_2_12"], ["Render", "TryBtn"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["RENDER4_0", "D_3_0"], ["Render", "ScrBump"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["RENDER4_2", "D_3_2"], ["Render", "EventNavi"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["RENDER4_3", "D_3_3"], ["Render", "NpcGrp"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["RENDER4_4", "D_3_4"], ["Render", "TalkWndFrame"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["RENDER4_6", "D_3_6"], ["Render", "SimpleAiDraw"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["RENDER4_11", "D_3_11"], ["Render", "LoadingModel"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["RENDER4_15", "D_3_15"], ["Render", "BGLoading"], Stored::Number, [1, 1], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["RENDER4_18", "D_3_18"], ["Render", "EmotionPreview"], Stored::Number, [0, 0], (0, 1, 0)),
    ],
    &[
        head("CONTROL_TAG0", ""),
        row(Kind::Choice(5, 3), ["CTRL_0", "O_0_0"], ["Ctrl", "TargetLock"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(6, 2), ["CTRL_1", "O_0_1"], ["Ctrl", "CameraType"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(12, 2), ["CTRL_2", "O_0_2"], ["Ctrl", "CameraResetType"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(14, 2), ["CTRL2_4", "O_1_4"], ["Ctrl", "CamToChrFront"], Stored::Flag, [0, 1], ANY),
        row(Kind::Choice(4, 2), ["CTRL_11", "O_0_11"], ["Ctrl", "PastCameraMode"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["CTRL_14", "O_0_14"], ["Ctrl", "EditCopy"], Stored::Not, [1, 0], ANY),
        row(Kind::Choice(4, 2), ["CTRL_15", "O_0_15"], ["Ctrl", "EditCut"], Stored::Not, [1, 0], ANY),
        head("", ""),
        head("CONTROL_TAG1", ""),
        row(Kind::Choice(4, 2), ["CTRL_3", "O_0_3"], ["Ctrl", "WhisperWndOn"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["CTRL_4", "O_0_4"], ["Ctrl", "WinSnap"], Stored::Not, [0, 0], ANY),
        Row { kind: Kind::Reset, ..head("CTRL_7", "O_0_7") },
        row(Kind::Choice(23, 2), ["CTRL_8", "O_0_8"], ["Render", "ChrInfoOpPos"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(24, 2), ["CTRL_9", "O_0_9"], ["Render", "ChrInfoOpType"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(4, 2), ["CTRL2_0", "O_1_0"], ["Ctrl", "PartyMemberInfoWnd"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["CTRL2_1", "O_1_1"], ["Ctrl", "ChatroomWndAuto"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["CTRL2_2", "O_1_2"], ["Ctrl", "ContinueWnd"], Stored::Number, [0, 0], (0, 1, 0)),
        head("", ""),
        head("CONTROL_TAG2", ""),
        row(Kind::Choice(4, 2), ["CTRL_5", "O_0_5"], ["Ctrl", "AutoMoveOff"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(16, 3), ["CTRL_6", "O_0_6"], ["Ctrl", "MouseSnapType"], Stored::Number, [0, 0], (0, 2, 0)),
        row(Kind::Choice(4, 2), ["CTRL_10", "O_0_10"], ["Ctrl", "HybridType"], Stored::Number, [1, 1], (0, 1, 1)),
        row(Kind::Choice(4, 2), ["CTRL_12", "O_0_12"], ["Ctrl", "ItemThrow"], Stored::Flag, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["CTRL_16", "O_0_16"], ["Ctrl", "TransInfo"], Stored::Number, [0, 0], (0, i32::MAX, 0)),
        head("", ""),
        head("CONTROL_TAG3", ""),
        row(Kind::Choice(4, 2), ["CTRL2_3", "O_1_3"], ["Ctrl", "JobChatLogEnable"], Stored::Flag, [1, 1], ANY),
        row(Kind::Choice(4, 2), ["CTRL_13", "O_0_13"], ["Render", "AAATalk"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(29, 2), ["CTRL_17", "O_0_17"], ["Render", "AAATalkAlwaysNew"], Stored::Number, [0, 0], (0, 1, 0)),
        row(Kind::Choice(29, 2), ["CTRL_18", "O_0_18"], ["Render", "AAATalkAutoPop"], Stored::Number, [0, 0], (0, 1, 0)),
    ],
    &[
        row(Kind::Choice(4, 2), ["SND_0", "S_0_0"], ["Snd", "SEOn"], Stored::Not, [1, 0], ANY),
        row(Kind::Slider(100), ["SND_2", "S_0_2"], ["Snd", "SEVol"], Stored::Number, [50, 50], (0, 100, 70)),
        row(Kind::Choice(4, 2), ["SND_1", "S_0_1"], ["Snd", "BGMOn"], Stored::Not, [1, 0], ANY),
        row(Kind::Slider(100), ["SND_3", "S_0_3"], ["Snd", "BGMVol"], Stored::Number, [50, 50], (0, 100, 70)),
        row(Kind::Choice(4, 2), ["SND_4", "S_0_4"], ["Snd", "VCOn"], Stored::Not, [1, 1], ANY),
        row(Kind::Slider(100), ["SND_5", "S_0_5"], ["Snd", "VCVol"], Stored::Number, [100, 100], (0, 100, 100)),
    ],
    &[
        row(Kind::Choice(4, 2), ["SNS_0", "SNS_0_0"], ["SNS", "SNS"], Stored::Number, [0, 0], ANY),
        row(Kind::Choice(4, 2), ["SNS_1", "SNS_0_1"], ["SNS", "SNSWarning"], Stored::Number, [0, 0], ANY),
        head("SNS_2", "SNS_0_2"),
        row(Kind::Choice(15, 2), ["SNS_3", "SNS_0_3"], ["SNS", "SNSHideMy"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(15, 2), ["SNS_4", "SNS_0_4"], ["SNS", "SNSHideChat"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(15, 2), ["SNS_5", "SNS_0_5"], ["SNS", "SNSHideRoten"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(15, 2), ["SNS_6", "SNS_0_6"], ["SNS", "SNSHideGShop"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(15, 2), ["SNS_7", "SNS_0_7"], ["SNS", "SNSHideKanban"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(15, 2), ["SNS_8", "SNS_0_8"], ["SNS", "SNSHideRing"], Stored::Not, [0, 0], ANY),
        row(Kind::Choice(15, 2), ["SNS_9", "SNS_0_9"], ["SNS", "SNSHideWindow"], Stored::Not, [0, 0], ANY),
    ],];

/// A tab and a row in it.
pub type Place = (usize, usize);
const FULL_SCREEN: Place = (0, 1);
pub const RESOLUTION: Place = (0, 2);
const INACTIVE_ALPHA: Place = (0, 3);
const ACTIVE_ALPHA: Place = (0, 4);
const SHADOW: Place = (0, 5);
const SHADOW_RANGE: Place = (0, 6);
const OBJECT_RANGE: Place = (0, 7);
const CHARACTER_RANGE: Place = (0, 8);
const MINI_MAP_ALPHA: Place = (0, 10);
const OUTLINE: Place = (0, 11);
const ANTI_ALIAS: Place = (0, 12);
const LOG_FONT: Place = (0, 14);
const BUBBLE: Place = (0, 17);
const BUBBLE_TIME: Place = (0, 18);
const TIPS: Place = (0, 19);
const TRY_BUTTON: Place = (0, 52);
const SHOPS: Place = (0, 31);
const SIGNS: Place = (0, 29);
const FPS_LIMIT: Place = (0, 45);
const MIPMAP: Place = (0, 46);
const STILL: Place = (0, 49);
const LOADING_MODEL: Place = (0, 58);
const CONFIRM_DROP: Place = (1, 23);
const WHISPERS: Place = (1, 10);
const PARTY_INFO: Place = (1, 15);
const SOUND: Place = (2, 0);
pub const SOUND_VOLUME: Place = (2, 1);
const MUSIC: Place = (2, 2);
pub const MUSIC_VOLUME: Place = (2, 3);
const VOICE: Place = (2, 4);
pub const VOICE_VOLUME: Place = (2, 5);

/// Rows of the first tab, and what Low, Medium and High put there.
pub const PRESETS: [(usize, [i32; 3]); 13] = [
    (5, [0, 1, 2]),
    (6, [1, 20, 50]),
    (7, [13, 120, 255]),
    (8, [13, 120, 255]),
    (9, [1, 0, 0]),
    (11, [1, 0, 0]),
    (12, [0, 1, 2]),
    (28, [1, 1, 0]),
    (29, [1, 1, 0]),
    (30, [1, 1, 0]),
    (31, [1, 1, 0]),
    (32, [1, 0, 0]),
    (53, [1, 0, 0]),
];

pub type Values = [Vec<i32>; TABS.len()];

const BUBBLE_TIMES: [&str; 3] = ["SHORT", "NORMAL", "LONG"];

/// Like `_wtol`: what comes after the digits does not count, and 0 if there are none.
fn number(text: &str) -> i32 {
    let text = text.trim_start();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let end = digits.find(|c: char| !c.is_ascii_digit());
    let n = digits[..end.unwrap_or(digits.len())].parse().unwrap_or(0);
    if text.starts_with('-') { -n } else { n }
}

impl Key {
    /// The row's number for what is in the file.
    fn read(&self, text: Option<String>, fresh: bool) -> i32 {
        let number = match (text, self.stored) {
            (Some(text), Stored::Bubble) => {
                let time = BUBBLE_TIMES.iter().position(|t| *t == text);
                return time.unwrap_or(1) as i32;
            }
            (Some(text), _) => number(&text),
            (None, _) => self.defaults[usize::from(!fresh)],
        };
        let (low, high, other) = self.range;
        let number = if (low..=high).contains(&number) {
            number
        } else {
            other
        };
        match self.stored {
            Stored::Number | Stored::Bubble => number,
            Stored::Flag => i32::from(number != 0),
            Stored::Not => i32::from(number == 0),
            Stored::Emblem => number & 1,
            Stored::Ring if number & 2 == 0 => 0,
            Stored::Ring if number & 8 != 0 => 1,
            Stored::Ring => 2,
        }
    }
}

pub struct Options {
    pub rows: Values,
    /// Size of the picture in a window, and on the full screen. Whether the screen has them is checked at the start.
    pub window: (u32, u32),
    pub full: (u32, u32),
    /// Changed in the chat itself.
    pub chat: Chat,
}

impl Options {
    /// `get` finds the text of a key in a section. `fresh`: there is no `eco.ini`, so its other defaults count.
    pub fn read(get: impl Fn(&str, &str) -> Option<String>, fresh: bool) -> Self {
        let read = |row: &Row| {
            let key = row.key.as_ref();
            key.map_or(0, |k| k.read(get(k.section, k.name), fresh))
        };
        let pixels =
            |section, key, default| get(section, key).map_or(default, |n| number(&n).max(0) as u32);
        let small = |key, count| {
            Some(pixels("Env", key, 0) as usize)
                .filter(|n| *n < count)
                .unwrap_or(0)
        };
        Self {
            rows: TABS.map(|rows| rows.iter().map(read).collect()),
            window: (
                pixels("Windowed", "WinX", 1024),
                pixels("Windowed", "WinY", 768),
            ),
            full: (
                pixels("FullScreen", "FullX", 1024),
                pixels("FullScreen", "FullY", 768),
            ),
            chat: Chat {
                channels: pixels("Env", "LogWinType", 511),
                mode: small("ChatMode", 8),
                // The sixth is for those who may hear all (`0x755d10`).
                job: small("JobChatMode", 5),
            },
        }
    }

    /// Section, key and text of everything.
    pub fn write(&self) -> Vec<(&'static str, &'static str, String)> {
        let mut out = vec![
            ("Windowed", "WinX", self.window.0.to_string()),
            ("Windowed", "WinY", self.window.1.to_string()),
            ("FullScreen", "FullX", self.full.0.to_string()),
            ("FullScreen", "FullY", self.full.1.to_string()),
            ("FullScreen", "FullBPP", "32".to_owned()),
            ("Env", "LogWinType", self.chat.channels.to_string()),
            ("Env", "ChatMode", self.chat.mode.to_string()),
            ("Env", "JobChatMode", self.chat.job.to_string()),
        ];
        let rows = TABS.iter().zip(&self.rows);
        let mut emblem = 0;
        for (row, &value) in rows.flat_map(|(rows, values)| rows.iter().zip(values)) {
            let Some(key) = &row.key else {
                continue;
            };
            let text = match key.stored {
                Stored::Number | Stored::Flag => value.to_string(),
                Stored::Not => i32::from(value == 0).to_string(),
                Stored::Bubble => BUBBLE_TIMES[value.clamp(0, 2) as usize].to_owned(),
                Stored::Emblem => {
                    emblem = value;
                    continue;
                }
                Stored::Ring => {
                    let ring = [8, 2 | 8, 2][value.clamp(0, 2) as usize];
                    (emblem | ring).to_string()
                }
            };
            out.push((key.section, key.name, text));
        }
        out
    }

    /// A setting by its name in the file.
    pub fn named(&self, name: &str) -> i32 {
        let named = |row: &Row| row.key.as_ref().is_some_and(|k| k.name == name);
        let mut tabs = TABS.iter().zip(&self.rows);
        let found = tabs.find_map(|(rows, values)| values.get(rows.iter().position(named)?));
        found.copied().unwrap_or(0)
    }

    /// Whether Ctrl+C copies, and Ctrl+X cuts.
    pub fn edits(&self) -> [bool; 2] {
        ["EditCopy", "EditCut"].map(|name| self.named(name) == 0)
    }

    pub fn get(&self, (tab, row): Place) -> i32 {
        self.rows[tab][row]
    }

    /// Sets a row that was changed. True if the screen has to be set up anew. The resolution is not set here.
    pub fn set(&mut self, place: Place, value: i32) -> bool {
        // The time only counts, and is only kept, while the bubbles show.
        if place != BUBBLE_TIME || self.get(BUBBLE) == 0 {
            self.rows[place.0][place.1] = value;
        }
        [FULL_SCREEN, ANTI_ALIAS, MIPMAP].contains(&place)
    }

    pub fn full_screen(&self) -> bool {
        self.get(FULL_SCREEN) != 0
    }

    /// How solid the frames of windows are: the active one, and the others.
    pub fn alphas(&self) -> [u8; 2] {
        [ACTIVE_ALPHA, INACTIVE_ALPHA].map(|place| self.get(place) as u8)
    }

    /// 0 none, 1 round, 2 the shape of the character.
    pub fn shadow(&self) -> i32 {
        self.get(SHADOW)
    }

    /// How far things are seen in a map.
    pub fn ranges(&self) -> Ranges {
        Ranges {
            objects: self.get(OBJECT_RANGE) as f32 * 100.0,
            characters: self.get(CHARACTER_RANGE),
            shadows: self.get(SHADOW_RANGE),
            shakes: self.get(STILL) != 1,
        }
    }

    pub fn outlines(&self) -> bool {
        self.get(OUTLINE) == 0
    }

    /// 0 none, 1 some, 2 the best.
    pub fn anti_alias(&self) -> i32 {
        self.get(ANTI_ALIAS)
    }

    /// Size of the letters in the chat: 0 usual, 1 larger, 2 smaller.
    pub fn log_font(&self) -> i32 {
        self.get(LOG_FONT)
    }

    /// 1 to 255.
    pub fn mini_map_alpha(&self) -> i32 {
        self.get(MINI_MAP_ALPHA)
    }

    /// Balloons, signs and shops over heads (`0x90450e0`, `0x90450bc`, `0x90451cc`, `0x90452e8`).
    pub fn over_heads(&self) -> Shown {
        Shown {
            speech: self.get(BUBBLE) == 0,
            letter: [0.15, 0.3, 0.5][self.get(BUBBLE_TIME).clamp(0, 2) as usize],
            signs: self.get(SIGNS),
            shops: self.get(SHOPS),
            whispers: self.get(WHISPERS) == 0,
            party: self.get(PARTY_INFO) == 0,
        }
    }

    pub fn tips(&self) -> bool {
        self.get(TIPS) == 0
    }

    /// Whether it is asked before an item is dropped.
    pub fn confirm_drop(&self) -> bool {
        self.get(CONFIRM_DROP) == 0
    }

    /// Whether shops show who can wear what (`0x7f42a0`).
    pub fn try_button(&self) -> bool {
        self.get(TRY_BUTTON) == 0
    }

    /// Whether the loading screen has a figure (`0x757905`).
    pub fn loading_model(&self) -> bool {
        self.get(LOADING_MODEL) != 1
    }

    /// Whether sound effects can start.
    pub fn sound(&self) -> bool {
        self.get(SOUND) == 0
    }

    pub fn music(&self) -> bool {
        self.get(MUSIC) == 0
    }

    pub fn voice(&self) -> bool {
        self.get(VOICE) == 0
    }

    /// Seconds that a frame takes at least (`0xab3e50`).
    pub fn frame_time(&self) -> f32 {
        [0.0, 1.0 / 30.0, 1.0 / 60.0][self.get(FPS_LIMIT).clamp(0, 2) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn defaults_are_those_of_the_client() {
        let name = |(tab, row): Place| TABS[tab][row].key.as_ref().unwrap().name;
        assert_eq!(
            [LOADING_MODEL, OUTLINE].map(name),
            ["LoadingModel", "OutlineType"]
        );
        let rows = TABS.map(<[Row]>::len);
        assert_eq!(rows, [61, 31, 6, 10]);
        // Without a file, and with one that says nothing.
        let fresh = Options::read(|_, _| None, true);
        assert_eq!((fresh.shadow(), fresh.outlines()), (2, true));
        assert_eq!(fresh.alphas(), [255, 255]);
        assert_eq!(fresh.rows[2], [0, 50, 0, 50, 0, 100]);
        let empty = Options::read(|_, _| None, false);
        assert_eq!((empty.shadow(), empty.outlines()), (0, false));
        assert_eq!(empty.alphas(), [255, 192]);
        assert_eq!(empty.rows[0][21..23], [1, 2]);
    }

    #[test]
    fn numbers_end_where_the_digits_do() {
        let texts = ["2 ;x", "-3", "x", "", "+7", "99999999999"];
        assert_eq!(texts.map(number), [2, -3, 0, 0, 7, 0]);
    }

    #[test]
    fn everything_comes_back_from_the_file() {
        let mut options = Options::read(|_, _| None, true);
        for (tab, rows) in TABS.iter().enumerate() {
            for (i, row) in rows.iter().enumerate() {
                options.rows[tab][i] = match row.kind {
                    Kind::Choice(_, count) => count - 1,
                    Kind::Slider(max) => max - 1,
                    _ => 0,
                };
            }
        }
        options.window = (1280, 800);
        options.chat = Chat {
            channels: 64,
            mode: 6,
            job: 4,
        };
        let written = options.write();
        let count = written.len();
        let file: HashMap<_, _> = written.into_iter().map(|(s, k, v)| ((s, k), v)).collect();
        assert_eq!(file.len(), count, "a key twice");
        assert_eq!(file[&("Render", "Emblem")], "3");
        assert_eq!(file[&("Render", "BalloonDispTime")], "LONG");
        assert_eq!(file[&("Render", "OutlineType")], "0");
        let find = |s: &str, k: &str| {
            let found = file.iter().find(|((s2, k2), _)| (*s2, *k2) == (s, k));
            found.map(|(_, v)| v.clone())
        };
        let again = Options::read(find, false);
        assert_eq!(again.rows, options.rows);
        assert_eq!(again.window, (1280, 800));
        assert_eq!(again.chat, options.chat);
    }
}
