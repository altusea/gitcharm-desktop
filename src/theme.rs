//! JetBrains New-UI-inspired dark palette.

pub const BG_APP: u32 = 0x1E1F22;
pub const BG_PANEL: u32 = 0x25272B;
pub const BG_PANEL_ALT: u32 = 0x2B2D30;
pub const BG_INPUT: u32 = 0x1E1F22;
pub const BG_HEADER: u32 = 0x2B2D30;
pub const BG_HOVER: u32 = 0x35373B;
pub const BG_SELECTED: u32 = 0x2E436E;
pub const BG_SELECTED_SOFT: u32 = 0x263553;
pub const BORDER: u32 = 0x393B40;
pub const BORDER_SOFT: u32 = 0x303236;
pub const TEXT: u32 = 0xDFE1E5;
pub const TEXT_MUTED: u32 = 0x9DA0A8;
pub const TEXT_DIM: u32 = 0x6F737A;
pub const ACCENT: u32 = 0x3574F0;
pub const ACCENT_SOFT: u32 = 0x2B4C87;
pub const GREEN: u32 = 0x6AAB73;
pub const GREEN_BG: u32 = 0x253B2A;
pub const GREEN_DIM: u32 = 0x4E7753;
pub const RED: u32 = 0xE06C75;
pub const RED_BG: u32 = 0x3D2628;
pub const YELLOW: u32 = 0xD6AE6C;
pub const YELLOW_BG: u32 = 0x3E3524;
pub const BLUE: u32 = 0x548AF7;
pub const BLUE_BG: u32 = 0x1F3255;
pub const PURPLE: u32 = 0xB07CE8;
pub const CYAN: u32 = 0x3FB4C6;
pub const ORANGE: u32 = 0xE08A4F;
pub const DIFF_ADD_BG: u32 = 0x24382A;
pub const DIFF_ADD_GUTTER: u32 = 0x2B4331;
pub const DIFF_DEL_BG: u32 = 0x3D2629;
pub const DIFF_DEL_GUTTER: u32 = 0x4A2E30;
pub const DIFF_HUNK_BG: u32 = 0x24324D;
pub const DIFF_CONTEXT_NO: u32 = 0x5C616B;

// Reader / syntax-highlighting palette (JetBrains New UI dark).
pub const SYN_KEYWORD: u32 = 0xCF8E6D;
pub const SYN_STRING: u32 = 0x6AAB73;
pub const SYN_COMMENT: u32 = 0x7A7E85;
pub const SYN_NUMBER: u32 = 0x2AACB8;
pub const SYN_FUNCTION: u32 = 0x56A8F5;
pub const SYN_TYPE: u32 = 0x3FB4C6;
pub const SYN_CONSTANT: u32 = 0xC77DBB;
pub const SYN_VARIABLE: u32 = 0xCF8E6D;
pub const SYN_PROPERTY: u32 = 0x9876AA;
pub const SYN_TAG: u32 = 0xE8BF6A;
pub const SYN_ATTRIBUTE: u32 = 0xD6AE6C;
pub const SYN_OPERATOR: u32 = 0xB4B8BF;
pub const SYN_PUNCTUATION: u32 = 0x9DA0A8;
pub const SYN_HEADING: u32 = 0x56A8F5;
pub const SYN_LINK: u32 = 0x3FB4C6;
pub const SYN_EMPHASIS: u32 = 0xDFE1E5;
pub const SYN_MARKER: u32 = 0xE08A4F;
pub const SYN_CODE: u32 = 0x6AAB73;

pub const LANE_COLORS: [u32; 7] = [
    0x548AF7, 0xE08A4F, 0x3FB4C6, 0xB07CE8, 0x6AAB73, 0xD6AE6C, 0xE06C75,
];

pub fn lane_color(i: usize) -> u32 {
    LANE_COLORS[i % LANE_COLORS.len()]
}
