use serde::{Deserialize, Serialize};

/// Axis-aligned rectangle in original image pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn from_quad(quad: &Quad) -> Self {
        let min_x = quad.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let max_x = quad.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_y = quad.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let max_y = quad.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        Self {
            x: min_x,
            y: min_y,
            width: (max_x - min_x).max(0.0),
            height: (max_y - min_y).max(0.0),
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.width * 0.5
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.height * 0.5
    }

    pub fn area(&self) -> f32 {
        self.width.max(0.0) * self.height.max(0.0)
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn intersection_area(&self, other: &Rect) -> f32 {
        let ix = (self.right().min(other.right()) - self.x.max(other.x)).max(0.0);
        let iy = (self.bottom().min(other.bottom()) - self.y.max(other.y)).max(0.0);
        ix * iy
    }
}

/// Quadrilateral points ordered `[tl, tr, br, bl]` in original image pixel coordinates.
pub type Quad = [[f32; 2]; 4];

/// Per-character CTC output with probability and normalized horizontal extent `[0.0, 1.0]`
/// within the line crop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharSpan {
    pub ch: char,
    pub score: f32,
    pub left: f32,
    pub right: f32,
}

/// Records a word where restricted character decoding chose a different character
/// than unrestricted argmax.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharsetDiff {
    /// Byte range within `Line::text` (`[start_byte, end_byte)`).
    pub word_range: [usize; 2],
    pub chosen: String,
    pub unrestricted: String,
    pub chosen_prob: f32,
    pub unrestricted_prob: f32,
    pub is_close: bool,
}

/// One detected and recognized text line from a single screenshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    pub image_id: String,
    pub r#box: Rect,
    pub quad: Quad,
    pub det_score: f32,
    pub text: String,
    pub score: f32,
    pub char_scores: Vec<f32>,
    pub char_spans: Vec<CharSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unrestricted_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub charset_alternatives: Vec<CharsetDiff>,
    pub cut_off: bool,
    #[serde(default)]
    pub behind_chrome: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageStatus {
    Ready,
    Reading,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageEntry {
    pub id: String,
    pub path: String,
    pub order: usize,
    pub width: u32,
    pub height: u32,
    /// Automatic crop suggestion removing phone chrome.
    pub suggested_crop: Option<Rect>,
    /// User-adjusted crop (always wins over `suggested_crop`).
    pub manual_crop: Option<Rect>,
    /// Effective active crop (`manual_crop.or(suggested_crop)`).
    pub page_rect: Option<Rect>,
    pub occlusions: Vec<Rect>,
    pub dark_mode: bool,
    pub status: ImageStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Title,
    Subtitle,
    Heading,
    Paragraph,
    Bullet,
    Picture,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceRef {
    pub image_id: String,
    pub r#box: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub highlight: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub id: String,
    pub kind: BlockKind,
    pub level: u8,
    pub runs: Vec<Run>,
    pub source_refs: Vec<SourceRef>,
    pub alternatives: Vec<String>,
    pub edited_by_user: bool,
    #[serde(default)]
    pub cut_off: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    Unsure,
    CutOff,
    PossibleGap,
    CheckLayout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueState {
    Open,
    Accepted,
    Fixed,
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub id: String,
    pub block_id: String,
    pub range: [usize; 2],
    pub kind: IssueKind,
    pub reason: String,
    pub suggestions: Vec<String>,
    pub state: IssueState,
}

/// Records a seam between two adjacent screenshots during joining (reversible).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoinSeam {
    pub id: String,
    pub left_image_id: String,
    pub right_image_id: String,
    pub overlap_blocks: usize,
    pub kept_both: bool,
    pub has_gap: bool,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSettings {
    pub keep_original_text_colors: bool,
    pub keep_arrow_bullets: bool,
    pub use_directml: bool,
    pub language: String,
    pub restrict_charset: bool,
    pub allowed_chars: Option<String>,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            keep_original_text_colors: false,
            keep_arrow_bullets: false,
            use_directml: false,
            language: "sl-SI".to_string(),
            restrict_charset: true,
            allowed_chars: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub settings: ProjectSettings,
    pub images: Vec<ImageEntry>,
    pub blocks: Vec<Block>,
    pub issues: Vec<Issue>,
    #[serde(default)]
    pub joins: Vec<JoinSeam>,
}
