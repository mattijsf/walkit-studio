// SPDX-License-Identifier: GPL-3.0-or-later

export type StudioMode = "stage" | "paint" | "code" | "debug";

export type StageBackdrop = "dots" | "checker" | "black" | "light" | "desktop";

export interface TemplateEntry {
  id: string;
  label: string;
}

export interface CompatNote {
  badge: string;
  note: string;
}

export interface FileEntry {
  path: string;
  size: number;
  kind: "xml" | "maki" | "config" | "text" | "image" | "cursor" | "binary";
  is_hi_dpi: boolean;
  hi_dpi_path: string | null;
  has_hi_dpi: boolean;
  zone_count: number;
  compat: CompatNote | null;
  overridden_by: string | null;
}

export interface ValidationIssue {
  severity: "error" | "warn" | "ok" | string;
  file: string;
  line: number | null;
  message: string;
}

export interface ContainerInfo {
  id: string;
  name: string;
  layouts: string[];
  active_layout: string | null;
  visible: boolean;
  is_main: boolean;
}

export interface WindowInfo {
  id: number;
  container: string;
  layout: string;
  x: number;
  y: number;
  width: number;
  height: number;
  is_main: boolean;
  layouts: string[];
}

export interface ProjectSummary {
  name: string;
  is_classic: boolean;
  export_filename: string;
  build_error: string | null;
  file_count: number;
  script_count: number;
  files: FileEntry[];
  validation: ValidationIssue[];
  containers: ContainerInfo[];
  windows: WindowInfo[];
  color_themes: string[];
  active_color_theme: string | null;
  unknown_objects: string[];
  can_undo_project: boolean;
  can_redo_project: boolean;
  undo_project_label: string | null;
  redo_project_label: string | null;
}

export interface ProjectUndoResult {
  label: string;
  summary: ProjectSummary;
}

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface TreeNode {
  obj_id: number;
  id: string;
  tag: string;
  class_name: string;
  rect: Rect;
  visible: boolean;
  alpha: number;
  ghost: boolean;
  is_classic_part: boolean;
  attrs: [string, string][];
  children: TreeNode[];
}

export interface SpriteZone {
  id: string;
  file: string;
  x: number;
  y: number;
  w: number;
  h: number;
  gamma_group: string | null;
  label: string;
  summary: string;
  compat: CompatNote | null;
}

export interface ImageInfo {
  path: string;
  width: number;
  height: number;
  is_hi_dpi: boolean;
  base_1x_path: string;
  hi_dpi_path: string | null;
  has_hi_dpi: boolean;
  region_section: string | null;
  is_genex: boolean;
  compat: CompatNote | null;
  zones: SpriteZone[];
}

export interface HitCandidate {
  obj_id: number;
  id: string;
  tag: string;
  class_name: string;
  rect: Rect;
  ghost: boolean;
  is_container: boolean;
  is_classic_part: boolean;
  classic_zone_label: string | null;
}

export interface ObjectInspection {
  window_id: number;
  node: TreeNode;
  bitmaps: SpriteZone[];
  scripts: string[];
  xml_file: string | null;
  xml_line: number | null;
  classic_sheet: string | null;
  classic_zone_id: string | null;
  classic_zone_label: string | null;
  classic_zone_desc: string | null;
  modern_doc_tag: string | null;
  modern_doc_summary: string | null;
  compat: CompatNote | null;
}

export interface SearchHit {
  path: string;
  line: number;
  snippet: string;
}

export interface ScriptBinding {
  var_index: number;
  bound_obj_id: number | null;
  bound_obj_xml_id: string | null;
  class_name: string;
  event_name: string;
  code_index: number;
}

export interface ScriptVar {
  index: number;
  type_name: string;
  value: string;
  gui_obj: number | null;
}

export interface ScriptInfo {
  script_index: number;
  id: string;
  group_obj_id: number | null;
  group_xml_id: string | null;
  disabled: boolean;
  instruction_count: number;
  bindings: ScriptBinding[];
  globals: ScriptVar[];
}

export interface DrawCmdInfo {
  index: number;
  kind: string;
  summary: string;
  rect: Rect | null;
  src_rect: Rect | null;
  owner_obj_id: number | null;
  owner_label: string | null;
  bitmap_file: string | null;
  bitmap_file_2x: string | null;
  bitmap_id: string | null;
  alpha: number | null;
  smooth: boolean | null;
  gamma: string | null;
  color_hex: string | null;
  text: string | null;
  font_size: number | null;
  scroll: number | null;
  pixel_hash: number | null;
  clip_depth: number;
}

export interface ConsoleEntry {
  kind: string;
  message: string;
}

export interface PlayerState {
  status: "playing" | "paused" | "stopped";
  track_index: number;
  track_title: string;
  position_ms: number;
  length_ms: number;
  volume: number;
  pan: number;
  shuffle: boolean;
  repeat: boolean;
  eq_enabled: boolean;
  vis_enabled: boolean;
  tracks: string[];
}

export interface GammaGroup {
  id: string;
  red: number;
  green: number;
  blue: number;
  gray: boolean;
}

export interface GammaAssetEntry {
  tag: "bitmap" | "color" | string;
  id: string;
  file: string;
  line: number;
  asset_file: string;
  gamma_group: string;
}

export interface GammaSet {
  id: string;
  groups: GammaGroup[];
}

export interface DecodedCursorFrameInfo {
  width: number;
  height: number;
  hot_x: number;
  hot_y: number;
}

export interface DecodedCursorStep {
  frame_index: number;
  duration_ms: number;
}

export interface DecodedCursorInfo {
  path: string;
  byte_len: number;
  is_animated: boolean;
  frames: DecodedCursorFrameInfo[];
  steps: DecodedCursorStep[];
  classic_slot_file: string | null;
  classic_slot_window: string | null;
  classic_slot_desc: string | null;
}

export interface RegionGenResult {
  section: string;
  rect_count: number;
  body: string;
  applied: boolean;
}

export interface Slice9GenResult {
  xml: string;
}

export interface DocsClassicZone {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  title: string;
  where_used: string;
  summary: string;
  compat?: CompatNote;
}

export interface DocsClassicSheet {
  file: string;
  title: string;
  dimensions: string;
  window: string;
  required: boolean;
  doc_url: string;
  compat?: CompatNote;
  summary: string;
  tips: string[];
  palette_slots: string[];
  zones: DocsClassicZone[];
}

export interface DocsClassicCursor {
  file: string;
  window: string;
  kind: string;
  summary: string;
  compat?: CompatNote;
}

export interface DocsModernAttr {
  name: string;
  type: string;
  desc: string;
}

export interface DocsModernElement {
  tag: string;
  title: string;
  maki_class: string;
  category: string;
  doc_url: string;
  compat?: CompatNote;
  summary: string;
  attrs: DocsModernAttr[];
  example: string;
  tips: string[];
}

export interface DocsMakiMember {
  name: string;
  sig: string;
  arity: number;
  ret: string;
  is_event: boolean;
  desc: string;
}

export interface DocsMakiLanguage {
  id: string;
  title: string;
  kind: string;
  summary: string;
  syntax: string;
  example: string;
  items: { name: string; desc: string }[];
}

export interface DocsMakiClass {
  name: string;
  guid: string;
  parent: string | null;
  summary: string;
  example: string;
  methods: DocsMakiMember[];
  events: DocsMakiMember[];
}

export interface CombinedDocsDb {
  skin: {
    version: number;
    classic_sheets: DocsClassicSheet[];
    classic_cursors: DocsClassicCursor[];
    modern_elements: DocsModernElement[];
    global_gui_attrs: DocsModernAttr[];
    actions: { name: string; desc: string }[];
    text_displays: { name: string; desc: string }[];
    component_guids: { name: string; guid: string }[];
  };
  maki: {
    version: number;
    language?: DocsMakiLanguage[];
    classes: DocsMakiClass[];
  };
}

export interface LaunchOptions {
  template?: string;
  mode?: StudioMode;
  file?: string;
  skinUrl?: string;
  explicitName?: string;
  handoffKey?: string;
  resetSession: boolean;
}
