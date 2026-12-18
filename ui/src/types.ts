export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type ImageStatus = "ready" | "reading" | "done" | "failed";

export interface ImageEntry {
  id: string;
  path: string;
  order: number;
  width: number;
  height: number;
  suggested_crop: Rect | null;
  manual_crop: Rect | null;
  page_rect: Rect | null;
  occlusions: Rect[];
  dark_mode: boolean;
  status: ImageStatus;
}

export type BlockKind = "title" | "subtitle" | "heading" | "paragraph" | "bullet" | "picture";

export interface SourceRef {
  image_id: string;
  box: Rect;
}

export interface Run {
  text: string;
  bold: boolean;
  italic: boolean;
  highlight: string | null;
  color: string | null;
}

export interface CharSpan {
  ch: string;
  score: number;
  left: number;
  right: number;
}

export interface OcrLine {
  id: string;
  image_id: string;
  box: Rect;
  text: string;
  score: number;
  char_spans: CharSpan[];
  cut_off: boolean;
}

export interface StructuredPageSnapshot {
  image_id: string;
  line_count: number;
  lines: OcrLine[];
  blocks: Block[];
  issues: Issue[];
}

export interface ParsedImageOutput {
  entry: ImageEntry;
  diagram_rects: Rect[];
  ocr_ms: number;
  page: StructuredPageSnapshot;
}

export interface Block {
  id: string;
  kind: BlockKind;
  level: number;
  runs: Run[];
  source_refs: SourceRef[];
  alternatives: string[];
  edited_by_user: boolean;
  cut_off: boolean;
}

export type IssueKind = "unsure" | "cut_off" | "possible_gap" | "check_layout";
export type IssueState = "open" | "accepted" | "fixed" | "ignored";

export interface Issue {
  id: string;
  block_id: string;
  range: [number, number];
  kind: IssueKind;
  reason: string;
  suggestions: string[];
  state: IssueState;
}

export interface JoinSeam {
  id: string;
  left_image_id: string;
  right_image_id: string;
  overlap_blocks: number;
  kept_both: boolean;
  has_gap: boolean;
  confidence: number;
}

export interface DuplicatePair {
  keep_index: number;
  duplicate_index: number;
  reason: string;
}

export interface OrderSuggestion {
  suggested_indices: number[];
  current_score: number;
  suggested_score: number;
  improved: boolean;
}

export interface AppSettings {
  theme_mode: "system" | "light" | "dark";
  ui_language: "system" | "sl" | "en";
  keep_original_text_colors: boolean;
  keep_arrow_bullets: boolean;
  use_directml: boolean;
  ocr_model?: "small" | "medium";
  restrict_charset: boolean;
  allowed_chars: string;
  last_save_dir: string | null;
}

export interface Project {
  id: string;
  name: string;
  settings: {
    keep_original_text_colors: boolean;
    keep_arrow_bullets: boolean;
    use_directml: boolean;
    language: string;
    restrict_charset: boolean;
    allowed_chars: string | null;
  };
  images: ImageEntry[];
  blocks: Block[];
  issues: Issue[];
  joins: JoinSeam[];
}

export interface AppSnapshot {
  project: Project;
  pages?: Record<string, ParsedImageOutput>;
  duplicates: DuplicatePair[];
  order_suggestion: OrderSuggestion | null;
  auto_reordered_notice: boolean;
  ocr_progress: {
    running: boolean;
    current: number;
    total: number;
    current_image_id: string | null;
  };
  can_undo: boolean;
  can_redo: boolean;
  settings: AppSettings;
  custom_words: string[];
  ignored_words: string[];
  active_step: "add" | "check" | "save";
  last_saved_docx: string | null;
  default_documents_dir: string;
  restored_session: boolean;
  ort_available: boolean;
  medium_model_available?: boolean;
  active_ocr_provider?: string;
  last_error?: string | null;
  previous_crash_report?: string | null;
}
