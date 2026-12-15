// SPDX-License-Identifier: GPL-3.0-or-later

//! Headless pure-Rust studio engine powering `walkit-studio`.
//! Manages the active `SkinProject`, live `SkinRuntime`, software RGBA renderer,
//! project symbol context, MAKI compiler/disassembler, Classic/Modern inspection,
//! pixel-art sheet operations, Region Maker, 9-slice, Color Themes, and cursor decoding.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use serde::{Deserialize, Serialize};
use walkit::draw::{DrawCmd, Rect};
use walkit::host::{SkinSetup, WindowId};
use walkit::player::Status;
use walkit::runtime::inspect::{InspectContainer, InspectNode, InspectScript};
use walkit::SkinRuntime;

use crate::completions::{
    byte_idx_to_utf16, compute_maki_completions, compute_xml_completions, utf16_to_byte_idx,
    CodeLang,
};
use crate::context::{
    inspect_symbol_at_cursor, CursorInspectorInfo, MakiFileContext, ProjectContext,
};
use crate::cursor_decode::{decode_cursor_frame_rgba, decode_cursor_info};
use crate::docs_db::{db, raw_maki_docs_json, raw_skin_docs_json, CompatNote};
use crate::maki_compiler::disassemble_maki;
use crate::project::{
    base_1x_path, classic_region_section_for_file, classic_sheet_regions, classic_zone_doc,
    downsample_2x_to_1x, encode_image_for_path, enrich_classic_tree, find_tree_node,
    generate_region_section_from_rgba, genex_palette_slot_at, hi_dpi_path, hit_tree_candidates,
    is_container_node, is_cursor_path, is_hi_dpi_path, is_image_path, is_text_path, load_template,
    starter_content_for_path, upscale_1x_to_2x, GammaAssetEntry, SkinProject, ValidationIssue,
    CLASSIC_PART_BASE, TEMPLATES,
};
use crate::renderer::{
    render_window_image, ConsoleEntry, SharedPlayerState, StudioAssets, StudioHost, StudioPlayer,
};

// ---------------------------------------------------------------------------
// Serializable DTOs for the Web / React frontend

#[derive(Debug, Clone, Serialize)]
pub struct TemplateDto {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileEntryDto {
    pub path: String,
    pub size: usize,
    pub kind: String, // "xml" | "maki" | "config" | "text" | "image" | "cursor" | "binary"
    pub is_hi_dpi: bool,
    pub hi_dpi_path: Option<String>,
    pub has_hi_dpi: bool,
    pub zone_count: usize,
    pub compat: Option<CompatNote>,
    pub overridden_by: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValidationIssueDto {
    pub severity: String,
    pub file: String,
    pub line: Option<usize>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContainerDto {
    pub id: String,
    pub name: String,
    pub layouts: Vec<String>,
    pub active_layout: Option<String>,
    pub visible: bool,
    pub is_main: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowDto {
    pub id: usize,
    pub container: String,
    pub layout: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_main: bool,
    pub layouts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummaryDto {
    pub name: String,
    pub is_classic: bool,
    pub export_filename: String,
    pub build_error: Option<String>,
    pub file_count: usize,
    pub script_count: usize,
    pub files: Vec<FileEntryDto>,
    pub validation: Vec<ValidationIssueDto>,
    pub containers: Vec<ContainerDto>,
    pub windows: Vec<WindowDto>,
    pub color_themes: Vec<String>,
    pub active_color_theme: Option<String>,
    pub unknown_objects: Vec<String>,
    pub can_undo_project: bool,
    pub can_redo_project: bool,
    pub undo_project_label: Option<String>,
    pub redo_project_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectUndoResultDto {
    pub label: String,
    pub summary: ProjectSummaryDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct RectDto {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl From<Rect> for RectDto {
    fn from(r: Rect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            width: r.width,
            height: r.height,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeNodeDto {
    pub obj_id: usize,
    pub id: String,
    pub tag: String,
    pub class_name: String,
    pub rect: RectDto,
    pub visible: bool,
    pub alpha: i32,
    pub ghost: bool,
    pub is_classic_part: bool,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<TreeNodeDto>,
}

impl From<&InspectNode> for TreeNodeDto {
    fn from(n: &InspectNode) -> Self {
        Self {
            obj_id: n.obj_id,
            id: n.id.clone(),
            tag: n.tag.clone(),
            class_name: n.class_name.clone(),
            rect: n.rect.into(),
            visible: n.visible,
            alpha: n.alpha,
            ghost: n.ghost,
            is_classic_part: n.obj_id >= CLASSIC_PART_BASE,
            attrs: n.attrs.clone(),
            children: n.children.iter().map(Self::from).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SpriteZoneDto {
    pub id: String,
    pub file: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub gamma_group: Option<String>,
    pub label: String,
    pub summary: String,
    pub compat: Option<CompatNote>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImageInfoDto {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub is_hi_dpi: bool,
    pub base_1x_path: String,
    pub hi_dpi_path: Option<String>,
    pub has_hi_dpi: bool,
    pub region_section: Option<String>,
    pub is_genex: bool,
    pub compat: Option<CompatNote>,
    pub zones: Vec<SpriteZoneDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HitCandidateDto {
    pub obj_id: usize,
    pub id: String,
    pub tag: String,
    pub class_name: String,
    pub rect: RectDto,
    pub ghost: bool,
    pub is_container: bool,
    pub is_classic_part: bool,
    pub classic_zone_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ObjectInspectionDto {
    pub window_id: usize,
    pub node: TreeNodeDto,
    pub bitmaps: Vec<SpriteZoneDto>,
    pub scripts: Vec<String>,
    pub xml_file: Option<String>,
    pub xml_line: Option<usize>,
    pub classic_sheet: Option<String>,
    pub classic_zone_id: Option<String>,
    pub classic_zone_label: Option<String>,
    pub classic_zone_desc: Option<String>,
    pub modern_doc_tag: Option<String>,
    pub modern_doc_summary: Option<String>,
    pub compat: Option<CompatNote>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHitDto {
    pub path: String,
    pub line: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScriptBindingDto {
    pub var_index: usize,
    pub bound_obj_id: Option<usize>,
    pub bound_obj_xml_id: Option<String>,
    pub class_name: String,
    pub event_name: String,
    pub code_index: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScriptVarDto {
    pub index: usize,
    pub type_name: String,
    pub value: String,
    pub gui_obj: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScriptDto {
    pub script_index: usize,
    pub id: String,
    pub group_obj_id: Option<usize>,
    pub group_xml_id: Option<String>,
    pub disabled: bool,
    pub instruction_count: usize,
    pub bindings: Vec<ScriptBindingDto>,
    pub globals: Vec<ScriptVarDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DrawCmdDto {
    pub index: usize,
    pub kind: String,
    pub summary: String,
    pub rect: Option<RectDto>,
    pub src_rect: Option<RectDto>,
    pub owner_obj_id: Option<usize>,
    pub owner_label: Option<String>,
    pub bitmap_file: Option<String>,
    pub bitmap_file_2x: Option<String>,
    pub bitmap_id: Option<String>,
    pub alpha: Option<i32>,
    pub smooth: Option<bool>,
    pub gamma: Option<String>,
    pub color_hex: Option<String>,
    pub text: Option<String>,
    pub font_size: Option<i32>,
    pub scroll: Option<i32>,
    pub pixel_hash: Option<u32>,
    pub clip_depth: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsoleEntryDto {
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerStateDto {
    pub status: String,
    pub track_index: usize,
    pub track_title: String,
    pub position_ms: f64,
    pub length_ms: i32,
    pub volume: i32,
    pub pan: i32,
    pub shuffle: bool,
    pub repeat: bool,
    pub eq_enabled: bool,
    pub vis_enabled: bool,
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GammaGroupDto {
    pub id: String,
    pub red: i32,
    pub green: i32,
    pub blue: i32,
    pub gray: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GammaSetDto {
    pub id: String,
    pub groups: Vec<GammaGroupDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegionGenDto {
    pub section: String,
    pub rect_count: usize,
    pub body: String,
    pub applied: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Slice9GenDto {
    pub xml: String,
}

// ---------------------------------------------------------------------------
// StudioCore

struct ProjectHistoryEntry {
    label: String,
    files: std::collections::BTreeMap<String, Vec<u8>>,
    edited_sources: std::collections::BTreeSet<String>,
    active_color_theme: Option<String>,
}

pub struct StudioCore {
    pub project: SkinProject,
    pub project_ctx: ProjectContext,
    project_ctx_dirty: bool,
    runtime: Option<SkinRuntime>,
    assets: Option<Rc<RefCell<StudioAssets>>>,
    player_state: Rc<RefCell<SharedPlayerState>>,
    logs: Rc<RefCell<Vec<ConsoleEntry>>>,
    clock_ms: Rc<Cell<i64>>,
    elapsed_ms: i64,
    pointer_seq: i32,
    build_error: Option<String>,
    validation_cache: Vec<ValidationIssue>,
    containers_cache: Vec<InspectContainer>,
    windows_cache: Vec<WindowDto>,
    unknown_objects_cache: Vec<String>,
    scripts_cache: Vec<InspectScript>,
    tree_cache: HashMap<WindowId, InspectNode>,
    live_dirty: bool,
    project_undo: Vec<ProjectHistoryEntry>,
    project_redo: Vec<ProjectHistoryEntry>,
    gamma_preview_saved_theme: Option<Option<String>>,
}

impl Default for StudioCore {
    fn default() -> Self {
        Self::new()
    }
}

impl StudioCore {
    pub fn new() -> Self {
        let project = load_template("starter_2x");
        let mut core = Self {
            project,
            project_ctx: ProjectContext::default(),
            project_ctx_dirty: true,
            runtime: None,
            assets: None,
            player_state: Rc::new(RefCell::new(SharedPlayerState::default())),
            logs: Rc::new(RefCell::new(Vec::new())),
            clock_ms: Rc::new(Cell::new(0)),
            elapsed_ms: 0,
            pointer_seq: 1,
            build_error: None,
            validation_cache: Vec::new(),
            containers_cache: Vec::new(),
            windows_cache: Vec::new(),
            unknown_objects_cache: Vec::new(),
            scripts_cache: Vec::new(),
            tree_cache: HashMap::new(),
            live_dirty: true,
            project_undo: Vec::new(),
            project_redo: Vec::new(),
            gamma_preview_saved_theme: None,
        };
        core.rebuild();
        core
    }

    pub fn templates() -> Vec<TemplateDto> {
        TEMPLATES
            .iter()
            .map(|t| TemplateDto {
                id: t.id.to_string(),
                label: t.label.to_string(),
            })
            .collect()
    }

    fn push_log(&self, kind: &'static str, msg: impl Into<String>) {
        let mut logs = self.logs.borrow_mut();
        logs.push(ConsoleEntry {
            kind,
            message: msg.into(),
        });
        if logs.len() > 300 {
            logs.drain(0..60);
        }
    }

    fn ensure_project_ctx(&mut self) {
        if self.project_ctx_dirty {
            self.project_ctx = ProjectContext::build(&self.project, None, None);
            self.project_ctx_dirty = false;
        }
    }

    fn snapshot_project_state(&self, label: impl Into<String>) -> ProjectHistoryEntry {
        ProjectHistoryEntry {
            label: label.into(),
            files: self.project.files.clone(),
            edited_sources: self.project.edited_sources.clone(),
            active_color_theme: self
                .runtime
                .as_ref()
                .and_then(|rt| rt.color_theme().map(str::to_string)),
        }
    }

    fn push_project_undo_entry(&mut self, entry: ProjectHistoryEntry) {
        self.project_undo.push(entry);
        if self.project_undo.len() > 40 {
            self.project_undo.remove(0);
        }
        self.project_redo.clear();
    }

    fn push_project_undo(&mut self, label: impl Into<String>) {
        let entry = self.snapshot_project_state(label);
        self.push_project_undo_entry(entry);
    }

    fn clear_project_history(&mut self) {
        self.project_undo.clear();
        self.project_redo.clear();
    }

    pub fn undo_project(&mut self) -> Result<ProjectUndoResultDto, String> {
        let Some(entry) = self.project_undo.pop() else {
            return Err("Nothing to undo.".into());
        };
        let label = entry.label.clone();
        let current = self.snapshot_project_state(label.clone());
        self.project_redo.push(current);
        self.project.files = entry.files;
        self.project.edited_sources = entry.edited_sources;
        self.project_ctx_dirty = true;
        let mut summary = self.rebuild();
        if let Some(theme) = entry.active_color_theme.as_deref() {
            summary = self.select_color_theme(theme);
        }
        Ok(ProjectUndoResultDto { label, summary })
    }

    pub fn redo_project(&mut self) -> Result<ProjectUndoResultDto, String> {
        let Some(entry) = self.project_redo.pop() else {
            return Err("Nothing to redo.".into());
        };
        let label = entry.label.clone();
        let current = self.snapshot_project_state(label.clone());
        self.project_undo.push(current);
        self.project.files = entry.files;
        self.project.edited_sources = entry.edited_sources;
        self.project_ctx_dirty = true;
        let mut summary = self.rebuild();
        if let Some(theme) = entry.active_color_theme.as_deref() {
            summary = self.select_color_theme(theme);
        }
        Ok(ProjectUndoResultDto { label, summary })
    }

    pub fn load_template(&mut self, id: &str) -> ProjectSummaryDto {
        self.project = load_template(id);
        self.clear_project_history();
        self.project_ctx_dirty = true;
        self.rebuild()
    }

    pub fn load_archive(&mut self, name: &str, bytes: &[u8]) -> Result<ProjectSummaryDto, String> {
        let proj = SkinProject::import_wal(name, bytes)?;
        self.project = proj;
        self.clear_project_history();
        self.project_ctx_dirty = true;
        Ok(self.rebuild())
    }

    pub fn set_project_name(&mut self, name: &str) {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            self.project.name = trimmed.to_string();
        }
    }

    pub fn export_archive(&self) -> Result<Vec<u8>, String> {
        self.project.export_wal()
    }

    pub fn export_session_zip(&self) -> Result<Vec<u8>, String> {
        self.project.export_session_zip()
    }

    pub fn rebuild(&mut self) -> ProjectSummaryDto {
        self.build_error = None;
        self.gamma_preview_saved_theme = None;
        self.validation_cache = self.project.validate();
        self.project_ctx_dirty = true;
        self.ensure_project_ctx();

        let (mem_files, _compiled) = match self.project.build_runtime_files() {
            Ok(v) => v,
            Err(err) => {
                self.build_error = Some(err.clone());
                self.push_log("err", err);
                return self.summary();
            }
        };

        let host_files = mem_files.clone();
        let assets = Rc::new(RefCell::new(StudioAssets::new(Box::new(host_files))));
        let host = StudioHost {
            assets: Rc::clone(&assets),
            logs: Rc::clone(&self.logs),
        };
        let player = StudioPlayer {
            state: Rc::clone(&self.player_state),
            logs: Rc::clone(&self.logs),
        };

        let clock = Rc::clone(&self.clock_ms);
        clock.set(self.elapsed_ms);
        let mut rt = SkinRuntime::new(
            Box::new(mem_files),
            Box::new(host),
            Box::new(player),
            SkinSetup {
                skin_name: self.project.name.clone(),
                ..SkinSetup::default()
            },
            Rc::new(move || clock.get()),
        );
        let mut pres = rt.presentation();
        pres.viewport = (900, 700);
        pres.free_windows = true;
        rt.set_presentation(&pres);
        rt.load();
        rt.set_app_active(true);
        rt.open_window("eq");
        rt.open_window("equalizer");
        if self.project.is_classic() {
            rt.open_window("pledit");
        }
        let _ = rt.tick();

        self.containers_cache = rt.inspect_containers();
        self.scripts_cache = rt.inspect_scripts();
        self.unknown_objects_cache = rt
            .unknown_objects()
            .iter()
            .map(|u| format!("<{}> (id={}, container={})", u.tag, u.id, u.container))
            .collect();
        self.assets = Some(assets);
        self.runtime = Some(rt);
        self.refresh_trees();
        self.live_dirty = true;

        let kind_badge = if self.project.is_classic() {
            "Classic .wsz"
        } else {
            "Modern .wal"
        };
        self.push_log(
            "studio",
            format!(
                "Loaded {} [{kind_badge}] ({} files, {} scripts)",
                self.project.name,
                self.project.files.len(),
                self.scripts_cache.len()
            ),
        );
        self.summary()
    }

    fn refresh_trees(&mut self) {
        self.tree_cache.clear();
        self.windows_cache.clear();
        let Some(rt) = self.runtime.as_mut() else {
            return;
        };
        let main_idx = Self::main_container_index(&self.containers_cache);
        let main_cid = main_idx
            .and_then(|i| self.containers_cache.get(i).map(|c| c.id.clone()))
            .unwrap_or_default();

        let ids = rt.window_ids();
        let mut next_classic_id = CLASSIC_PART_BASE;
        for wid in ids {
            let info = rt.window_info(wid);
            let rect = rt.window_rect(wid);
            let layouts = self
                .containers_cache
                .iter()
                .find(|c| c.id.eq_ignore_ascii_case(&info.container))
                .map(|c| c.layouts.clone())
                .unwrap_or_default();
            let is_main = !main_cid.is_empty() && main_cid.eq_ignore_ascii_case(&info.container);
            self.windows_cache.push(WindowDto {
                id: wid.0 as usize,
                container: info.container,
                layout: info.layout,
                x: rect.left,
                y: rect.top,
                width: rect.width,
                height: rect.height,
                is_main,
                layouts,
            });
            if let Some(mut tree) = rt.inspect_window_tree(wid) {
                enrich_classic_tree(&mut tree, rect.width, rect.height, &mut next_classic_id);
                self.tree_cache.insert(wid, tree);
            }
        }
    }

    fn main_container_index(containers: &[InspectContainer]) -> Option<usize> {
        containers
            .iter()
            .position(|c| c.id.eq_ignore_ascii_case("main"))
            .or(if containers.is_empty() { None } else { Some(0) })
    }

    pub fn summary(&self) -> ProjectSummaryDto {
        let main_idx = Self::main_container_index(&self.containers_cache);
        let containers = self
            .containers_cache
            .iter()
            .enumerate()
            .map(|(i, c)| ContainerDto {
                id: c.id.clone(),
                name: c.name.clone(),
                layouts: c.layouts.clone(),
                active_layout: c.active_layout.clone(),
                visible: c.visible,
                is_main: Some(i) == main_idx,
            })
            .collect::<Vec<_>>();

        let modern_bitmap_counts: HashMap<String, usize> = if !self.project.is_classic() {
            let mut counts: HashMap<String, usize> = HashMap::new();
            if let Some(rt) = self.runtime.as_ref() {
                for b in rt.inspect_bitmaps() {
                    let norm = b.file.replace('\\', "/").to_ascii_lowercase();
                    *counts.entry(norm).or_insert(0) += 1;
                }
            }
            counts
        } else {
            HashMap::new()
        };

        let files = self
            .project
            .files
            .iter()
            .map(|(path, bytes)| {
                let lc = path.to_ascii_lowercase();
                let kind = if lc.ends_with(".xml") {
                    "xml"
                } else if lc.ends_with(".m") || lc.ends_with(".mi") || lc.ends_with(".maki") {
                    "maki"
                } else if lc.ends_with("viscolor.txt")
                    || lc.ends_with("pledit.txt")
                    || lc.ends_with("region.txt")
                    || lc.ends_with(".ini")
                    || lc.ends_with(".cfg")
                {
                    "config"
                } else if is_text_path(path) {
                    "text"
                } else if is_image_path(path) {
                    "image"
                } else if is_cursor_path(path) {
                    "cursor"
                } else {
                    "binary"
                };
                let is_2x = is_hi_dpi_path(path);
                let hi = if is_image_path(path) && !is_2x {
                    hi_dpi_path(path)
                } else {
                    None
                };
                let has_2x = hi
                    .as_deref()
                    .is_some_and(|p| self.project.files.contains_key(p));
                let base_name = path.rsplit('/').next().unwrap_or(path);
                let zone_count = if kind == "image" && !is_2x {
                    if self.project.is_classic() {
                        db().sheet(base_name).map_or(0, |s| s.zones.len())
                    } else {
                        let norm = path.replace('\\', "/").to_ascii_lowercase();
                        let base_lc = base_name.to_ascii_lowercase();
                        modern_bitmap_counts.get(&norm).copied().unwrap_or_else(|| {
                            modern_bitmap_counts
                                .iter()
                                .filter(|(k, _)| {
                                    k.ends_with(&format!("/{base_lc}")) || **k == base_lc
                                })
                                .map(|(_, v)| *v)
                                .sum()
                        })
                    }
                } else {
                    0
                };
                let compat = if self.project.is_classic() {
                    db().sheet(base_name)
                        .and_then(|s| s.compat.clone())
                        .or_else(|| {
                            db().classic_cursor(base_name)
                                .and_then(|c| c.compat.clone())
                        })
                } else {
                    None
                };
                let overridden_by = if lc.ends_with(".maki") {
                    let m_lc = format!("{}.m", &lc[..lc.len() - 5]);
                    if self.project.edited_sources.contains(&m_lc) {
                        self.project
                            .files
                            .keys()
                            .find(|k| k.to_ascii_lowercase() == m_lc)
                            .cloned()
                    } else {
                        None
                    }
                } else {
                    None
                };
                FileEntryDto {
                    path: path.clone(),
                    size: bytes.len(),
                    kind: kind.to_string(),
                    is_hi_dpi: is_2x,
                    hi_dpi_path: hi,
                    has_hi_dpi: has_2x,
                    zone_count,
                    compat,
                    overridden_by,
                }
            })
            .collect::<Vec<_>>();

        let validation = self
            .validation_cache
            .iter()
            .map(|v| ValidationIssueDto {
                severity: v.severity.to_string(),
                file: v.file.clone(),
                line: v.line,
                message: v.message.clone(),
            })
            .collect();

        let (color_themes, active_color_theme) = match self.runtime.as_ref() {
            Some(rt) => (
                rt.color_themes().to_vec(),
                rt.color_theme().map(str::to_string),
            ),
            None => (Vec::new(), None),
        };
        let unknown_objects = self.unknown_objects_cache.clone();

        ProjectSummaryDto {
            name: self.project.name.clone(),
            is_classic: self.project.is_classic(),
            export_filename: self.project.export_filename(),
            build_error: self.build_error.clone(),
            file_count: self.project.files.len(),
            script_count: self.scripts_cache.len(),
            files,
            validation,
            containers,
            windows: self.windows(),
            color_themes,
            active_color_theme,
            unknown_objects,
            can_undo_project: !self.project_undo.is_empty(),
            can_redo_project: !self.project_redo.is_empty(),
            undo_project_label: self.project_undo.last().map(|e| e.label.clone()),
            redo_project_label: self.project_redo.last().map(|e| e.label.clone()),
        }
    }

    pub fn windows(&self) -> Vec<WindowDto> {
        self.windows_cache.clone()
    }

    // -----------------------------------------------------------------------
    // File System Operations

    pub fn read_text(&self, path: &str) -> Option<String> {
        let bytes = self.project.files.get(path)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    pub fn write_text(&mut self, path: &str, text: &str, rebuild: bool) -> ProjectSummaryDto {
        let new_bytes = text.as_bytes();
        let changed = self.project.files.get(path).map(Vec::as_slice) != Some(new_bytes);
        self.project
            .files
            .insert(path.to_string(), new_bytes.to_vec());
        if changed {
            self.project.mark_source_edited(path);
        }
        self.project_ctx_dirty = true;
        if rebuild {
            self.rebuild()
        } else {
            self.summary()
        }
    }

    pub fn create_file(&mut self, path: &str) -> Result<ProjectSummaryDto, String> {
        let clean = path.trim().trim_start_matches('/');
        if clean.is_empty() {
            return Err("File path cannot be empty.".into());
        }
        if self.project.files.contains_key(clean) {
            return Err(format!("File '{clean}' already exists."));
        }
        self.push_project_undo(format!("Create {clean}"));
        let starter = starter_content_for_path(clean);
        self.project.files.insert(clean.to_string(), starter);
        self.project.mark_source_edited(clean);
        self.project_ctx_dirty = true;
        Ok(self.rebuild())
    }

    pub fn write_bytes(&mut self, path: &str, bytes: &[u8], rebuild: bool) -> ProjectSummaryDto {
        let clean = path.trim().trim_start_matches('/').to_string();
        self.push_project_undo(format!("Import {clean}"));
        self.project.files.insert(clean, bytes.to_vec());
        self.project_ctx_dirty = true;
        if rebuild {
            self.rebuild()
        } else {
            self.summary()
        }
    }

    pub fn rename_file(
        &mut self,
        old_path: &str,
        new_path: &str,
    ) -> Result<ProjectSummaryDto, String> {
        let snap = self.snapshot_project_state(format!("Rename {old_path} -> {new_path}"));
        self.project.rename_file(old_path, new_path)?;
        if self
            .project
            .edited_sources
            .remove(&old_path.to_ascii_lowercase())
        {
            self.project.mark_source_edited(new_path);
        }
        self.push_project_undo_entry(snap);
        self.project_ctx_dirty = true;
        Ok(self.rebuild())
    }

    pub fn delete_file(&mut self, path: &str, include_hi_dpi: bool) -> ProjectSummaryDto {
        let snap = self.snapshot_project_state(format!("Delete {path}"));
        if self.project.delete_file(path, include_hi_dpi) {
            self.project
                .edited_sources
                .remove(&path.to_ascii_lowercase());
            self.push_project_undo_entry(snap);
        }
        self.project_ctx_dirty = true;
        self.rebuild()
    }

    pub fn remove_hi_dpi(&mut self, base_1x: &str) -> ProjectSummaryDto {
        let snap = self.snapshot_project_state(format!("Remove @2x for {base_1x}"));
        if self.project.remove_hi_dpi(base_1x).is_some() {
            self.push_project_undo_entry(snap);
        }
        self.project_ctx_dirty = true;
        self.rebuild()
    }

    pub fn search_text(&self, needle: &str) -> Vec<SearchHitDto> {
        self.project
            .search_text(needle)
            .into_iter()
            .map(|(path, line, snippet)| SearchHitDto {
                path,
                line,
                snippet,
            })
            .collect()
    }

    pub fn find_xml_id(&self, xml_id: &str) -> Option<(String, usize)> {
        self.project.find_xml_id(xml_id)
    }

    // -----------------------------------------------------------------------
    // Image / Sprite Sheet Operations

    fn find_file_bytes_ci(&self, path: &str) -> Option<(String, &[u8])> {
        if let Some(b) = self.project.files.get(path) {
            return Some((path.to_string(), b.as_slice()));
        }
        self.project
            .files
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(path))
            .map(|(k, v)| (k.clone(), v.as_slice()))
    }

    pub fn sheet_zones(&self, path: &str, img_w: u32, img_h: u32) -> Vec<SpriteZoneDto> {
        let base_path = base_1x_path(path).unwrap_or_else(|| path.to_string());
        let base_name = base_path
            .rsplit('/')
            .next()
            .unwrap_or(&base_path)
            .to_ascii_lowercase();
        let mut zones = Vec::new();

        if self.project.is_classic() {
            if let Some(sheet) = db().sheet(&base_name) {
                for z in &sheet.zones {
                    zones.push(SpriteZoneDto {
                        id: z.id.clone(),
                        file: sheet.file.clone(),
                        x: z.x,
                        y: z.y,
                        w: z.w,
                        h: z.h,
                        gamma_group: None,
                        label: z.title.clone(),
                        summary: z.summary.clone(),
                        compat: z.compat.clone().or_else(|| sheet.compat.clone()),
                    });
                }
            }
        } else if let Some(rt) = self.runtime.as_ref() {
            let norm_target = base_path.replace('\\', "/").to_ascii_lowercase();
            for b in rt.inspect_bitmaps() {
                let norm_f = b.file.replace('\\', "/").to_ascii_lowercase();
                if norm_f == norm_target
                    || norm_f.ends_with(&format!("/{base_name}"))
                    || norm_f == base_name
                {
                    let w = b.w.unwrap_or_else(|| (img_w as i32 - b.x).max(1));
                    let h = b.h.unwrap_or_else(|| (img_h as i32 - b.y).max(1));
                    zones.push(SpriteZoneDto {
                        id: b.id.to_string(),
                        file: b.file.to_string(),
                        x: b.x,
                        y: b.y,
                        w,
                        h,
                        gamma_group: b.gamma_group.as_ref().map(|g| g.to_string()),
                        label: b.id.to_string(),
                        summary: b.gamma_group.as_deref().map_or_else(
                            || "Modern bitmap region".into(),
                            |g| format!("Gamma group: {g}"),
                        ),
                        compat: None,
                    });
                }
            }
        }
        zones
    }

    pub fn decode_image_rgba(&self, path: &str) -> Result<(ImageInfoDto, Vec<u8>), String> {
        let (actual_path, bytes) = self
            .find_file_bytes_ci(path)
            .ok_or_else(|| format!("Image '{path}' not found in project."))?;
        let dyn_img = image::load_from_memory(bytes)
            .map_err(|e| format!("Failed to decode image '{actual_path}': {e}"))?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();

        let is_2x = is_hi_dpi_path(&actual_path);
        let base_1x = base_1x_path(&actual_path).unwrap_or_else(|| actual_path.clone());
        let hi_path = hi_dpi_path(&base_1x);
        let has_2x = hi_path
            .as_deref()
            .is_some_and(|p| self.project.files.contains_key(p));

        let zones_w = if is_2x { (w / 2).max(1) } else { w };
        let zones_h = if is_2x { (h / 2).max(1) } else { h };
        let zones = self.sheet_zones(&base_1x, zones_w, zones_h);
        let base_file_lc = base_1x
            .rsplit('/')
            .next()
            .unwrap_or(&base_1x)
            .to_ascii_lowercase();
        let region_section = if self.project.is_classic() {
            classic_region_section_for_file(&base_file_lc).map(|(s, ..)| s.to_string())
        } else {
            None
        };

        let compat = if self.project.is_classic() {
            db().sheet(&base_file_lc).and_then(|s| s.compat.clone())
        } else {
            None
        };

        let info = ImageInfoDto {
            path: actual_path,
            width: w,
            height: h,
            is_hi_dpi: is_2x,
            base_1x_path: base_1x,
            hi_dpi_path: hi_path,
            has_hi_dpi: has_2x,
            region_section,
            is_genex: base_file_lc == "genex.bmp",
            compat,
            zones,
        };
        Ok((info, rgba.into_raw()))
    }

    pub fn commit_image_rgba(
        &mut self,
        path: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
        live_preview_only: bool,
    ) -> Result<(), String> {
        let expected = (width as usize) * (height as usize) * 4;
        if rgba.len() != expected {
            return Err(format!(
                "Invalid RGBA buffer length: got {}, expected {expected}",
                rgba.len()
            ));
        }

        // Instant hot-swap into live StudioAssets for zero-lag 60fps painting
        if let Some(assets_rc) = self.assets.as_ref() {
            assets_rc
                .borrow_mut()
                .set_picture_rgba(path, width as i32, height as i32, rgba);
        }
        self.live_dirty = true;

        if !live_preview_only {
            let encoded = encode_image_for_path(path, width, height, rgba)?;
            self.project.files.insert(path.to_string(), encoded);
            self.validation_cache = self.project.validate();
        }
        Ok(())
    }

    pub fn generate_2x_from_1x(&mut self, base_1x: &str) -> Result<ProjectSummaryDto, String> {
        let hi_path = hi_dpi_path(base_1x)
            .ok_or_else(|| format!("Cannot derive @2x path for '{base_1x}'."))?;
        let (info, rgba1) = self.decode_image_rgba(base_1x)?;
        let (w2, h2, rgba2) = upscale_1x_to_2x(info.width, info.height, &rgba1);
        let encoded = encode_image_for_path(&hi_path, w2, h2, &rgba2)?;
        self.push_project_undo(format!("Create @2x for {base_1x}"));
        self.project.files.insert(hi_path, encoded);
        self.project_ctx_dirty = true;
        Ok(self.rebuild())
    }

    pub fn sync_1x_from_2x(&mut self, base_1x: &str) -> Result<ProjectSummaryDto, String> {
        let hi_path = hi_dpi_path(base_1x)
            .ok_or_else(|| format!("Cannot derive @2x path for '{base_1x}'."))?;
        let (info, rgba2) = self.decode_image_rgba(&hi_path)?;
        let (w1, h1, rgba1) = downsample_2x_to_1x(info.width, info.height, &rgba2);
        let encoded = encode_image_for_path(base_1x, w1, h1, &rgba1)?;
        self.push_project_undo(format!("Sync 1x from @2x for {base_1x}"));
        self.project.files.insert(base_1x.to_string(), encoded);
        self.project_ctx_dirty = true;
        Ok(self.rebuild())
    }

    pub fn genex_slot_at(x: i32, y: i32) -> Option<(usize, String)> {
        genex_palette_slot_at(x, y).map(|(i, s)| (i, s.to_string()))
    }

    pub fn generate_region_from_rgba(
        &mut self,
        path: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
        key_r: u8,
        key_g: u8,
        key_b: u8,
        tolerance: u8,
        apply_to_project: bool,
    ) -> Result<RegionGenDto, String> {
        let base_name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
        let Some((section, ox, oy, rw, rh)) = classic_region_section_for_file(&base_name) else {
            return Err(format!(
                "'{base_name}' does not map to a Classic region.txt window section (use main.bmp, eqmain.bmp, titlebar.bmp, or eq_ex.bmp)."
            ));
        };
        let (rect_count, body) = generate_region_section_from_rgba(
            rgba,
            width,
            height,
            (ox, oy, rw, rh),
            [key_r, key_g, key_b],
            tolerance,
        );
        if apply_to_project {
            self.push_project_undo(format!("Update region.txt ({section})"));
            let opt = if body.trim().is_empty() {
                None
            } else {
                Some(body.as_str())
            };
            self.project.upsert_region_txt(section, opt);
            self.rebuild();
        }
        Ok(RegionGenDto {
            section: section.to_string(),
            rect_count,
            body,
            applied: apply_to_project,
        })
    }

    pub fn generate_9slice(
        &mut self,
        bitmap_file: &str,
        id_prefix: &str,
        w_1x: i32,
        h_1x: i32,
        border: i32,
    ) -> Result<Slice9GenDto, String> {
        let snap = self.snapshot_project_state(format!("Generate 9-slice '{id_prefix}'"));
        let xml = self
            .project
            .generate_9slice_xml(bitmap_file, id_prefix, w_1x, h_1x, border)?;
        self.push_project_undo_entry(snap);
        self.rebuild();
        Ok(Slice9GenDto { xml })
    }

    pub fn upsert_bitmap_xml(
        &mut self,
        id: &str,
        file: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> Result<ProjectSummaryDto, String> {
        let snap = self.snapshot_project_state(format!("Declare bitmap '{id}'"));
        self.project.upsert_bitmap_xml(id, file, x, y, w, h)?;
        self.push_project_undo_entry(snap);
        Ok(self.rebuild())
    }

    // -----------------------------------------------------------------------
    // Cursor Decoding & Slot Management

    pub fn decode_cursor_info(
        &self,
        path: &str,
    ) -> Result<crate::cursor_decode::DecodedCursorInfo, String> {
        let (actual, bytes) = self
            .find_file_bytes_ci(path)
            .ok_or_else(|| format!("Cursor file '{path}' not found."))?;
        decode_cursor_info(&actual, bytes)
    }

    pub fn decode_cursor_frame_rgba(&self, path: &str, frame_index: usize) -> Option<Vec<u8>> {
        let (_, bytes) = self.find_file_bytes_ci(path)?;
        decode_cursor_frame_rgba(bytes, frame_index)
    }

    pub fn assign_cursor_slot(
        &mut self,
        source_path: &str,
        target_slot: &str,
    ) -> Result<ProjectSummaryDto, String> {
        let bytes = self
            .find_file_bytes_ci(source_path)
            .map(|(_, b)| b.to_vec())
            .ok_or_else(|| format!("Cursor file '{source_path}' not found."))?;
        self.push_project_undo(format!("Assign cursor {target_slot}"));
        self.project.files.insert(target_slot.to_string(), bytes);
        Ok(self.rebuild())
    }

    // -----------------------------------------------------------------------
    // Live Runtime Tick, Rendering & Interaction

    pub fn tick(&mut self, dt_ms: f64) -> bool {
        let clamped_dt = dt_ms.clamp(0.0, 100.0);
        self.elapsed_ms = self.elapsed_ms.saturating_add(clamped_dt as i64);
        self.player_state.borrow_mut().step(clamped_dt / 1000.0);
        self.clock_ms.set(self.elapsed_ms);

        let Some(rt) = self.runtime.as_mut() else {
            return false;
        };
        let ticked = rt.tick();
        if ticked || self.live_dirty {
            self.containers_cache = rt.inspect_containers();
            self.refresh_trees();
            self.live_dirty = false;
            return true;
        }
        false
    }

    pub fn render_window_rgba(
        &mut self,
        window_id: usize,
        scale: i32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        self.render_window_rgba_up_to(window_id, scale, None)
    }

    pub fn render_window_rgba_up_to(
        &mut self,
        window_id: usize,
        scale: i32,
        max_cmds: Option<usize>,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let wid = WindowId(window_id as u32);
        let effective_scale = if self.project.is_classic() {
            1
        } else {
            scale.clamp(1, 2)
        };
        let rt = self.runtime.as_mut()?;
        let assets_rc = self.assets.as_ref()?;
        let rect = rt.window_rect(wid);
        let (cmds, _) = rt.inspect_window_draw_owned(wid);
        let slice = match max_cmds {
            Some(n) => &cmds[..n.min(cmds.len())],
            None => &cmds[..],
        };
        let img = {
            let mut assets = assets_rc.borrow_mut();
            render_window_image(&mut assets, rect, slice, effective_scale)
        };
        Some((img.width, img.height, img.rgba))
    }

    fn window_to_screen_xy(&mut self, window_id: usize, x: i32, y: i32) -> Option<(i32, i32)> {
        let rt = self.runtime.as_mut()?;
        let r = rt.window_rect(WindowId(window_id as u32));
        Some((r.left + x, r.top + y))
    }

    pub fn pointer_down(&mut self, window_id: usize, x: i32, y: i32) -> bool {
        let Some((sx, sy)) = self.window_to_screen_xy(window_id, x, y) else {
            return false;
        };
        self.pointer_seq = self.pointer_seq.wrapping_add(1);
        let seq = self.pointer_seq;
        if let Some(rt) = self.runtime.as_mut() {
            rt.pointer_down(sx, sy, seq);
            let _ = rt.tick();
            self.containers_cache = rt.inspect_containers();
            self.refresh_trees();
            self.live_dirty = true;
            return true;
        }
        false
    }

    pub fn pointer_move(&mut self, window_id: usize, x: i32, y: i32) -> bool {
        let Some((sx, sy)) = self.window_to_screen_xy(window_id, x, y) else {
            return false;
        };
        if let Some(rt) = self.runtime.as_mut() {
            rt.pointer_move(sx, sy);
            let _ = rt.tick();
            self.live_dirty = true;
            return true;
        }
        false
    }

    pub fn pointer_up(&mut self, window_id: usize, x: i32, y: i32) -> bool {
        let Some((sx, sy)) = self.window_to_screen_xy(window_id, x, y) else {
            return false;
        };
        if let Some(rt) = self.runtime.as_mut() {
            rt.pointer_up(sx, sy);
            let _ = rt.tick();
            self.containers_cache = rt.inspect_containers();
            self.refresh_trees();
            self.live_dirty = true;
            return true;
        }
        false
    }

    pub fn pointer_hover(&mut self, window_id: usize, x: i32, y: i32) -> bool {
        let Some((sx, sy)) = self.window_to_screen_xy(window_id, x, y) else {
            return false;
        };
        if let Some(rt) = self.runtime.as_mut() {
            rt.pointer_hover(sx, sy);
            let _ = rt.tick();
            self.live_dirty = true;
            return true;
        }
        false
    }

    pub fn double_tap(&mut self, window_id: usize, x: i32, y: i32) -> bool {
        let Some((sx, sy)) = self.window_to_screen_xy(window_id, x, y) else {
            return false;
        };
        self.pointer_seq = self.pointer_seq.wrapping_add(1);
        let seq = self.pointer_seq;
        if let Some(rt) = self.runtime.as_mut() {
            rt.double_tap(sx, sy, seq);
            let _ = rt.tick();
            self.containers_cache = rt.inspect_containers();
            self.refresh_trees();
            self.live_dirty = true;
            return true;
        }
        false
    }

    pub fn open_window(&mut self, container_id: &str) -> ProjectSummaryDto {
        if let Some(rt) = self.runtime.as_mut() {
            rt.open_window(container_id);
            let _ = rt.tick();
            self.containers_cache = rt.inspect_containers();
            self.refresh_trees();
            self.live_dirty = true;
        }
        self.summary()
    }

    pub fn close_window(&mut self, container_id: &str) -> ProjectSummaryDto {
        if let Some(rt) = self.runtime.as_mut() {
            rt.close_window(container_id);
            let _ = rt.tick();
            self.containers_cache = rt.inspect_containers();
            self.refresh_trees();
            self.live_dirty = true;
        }
        self.summary()
    }

    pub fn set_window_layout(&mut self, window_id: usize, layout_id: &str) -> ProjectSummaryDto {
        if let Some(rt) = self.runtime.as_mut() {
            rt.set_window_layout(WindowId(window_id as u32), layout_id);
            let _ = rt.tick();
            self.containers_cache = rt.inspect_containers();
            self.refresh_trees();
            self.live_dirty = true;
        }
        self.summary()
    }

    pub fn select_color_theme(&mut self, theme_name: &str) -> ProjectSummaryDto {
        if let Some(rt) = self.runtime.as_mut() {
            rt.select_color_theme(theme_name);
            let _ = rt.tick();
            self.live_dirty = true;
        }
        self.summary()
    }

    pub fn set_app_active(&mut self, active: bool) {
        if let Some(rt) = self.runtime.as_mut() {
            rt.set_app_active(active);
            let _ = rt.tick();
            self.live_dirty = true;
        }
    }

    // -----------------------------------------------------------------------
    // Player State Simulator

    pub fn player_state(&self) -> PlayerStateDto {
        let st = self.player_state.borrow();
        let cur = st.current_track();
        let status = match st.status {
            Status::Playing => "playing",
            Status::Paused => "paused",
            Status::Stopped => "stopped",
        };
        PlayerStateDto {
            status: status.to_string(),
            track_index: st.track_index,
            track_title: cur.title.clone(),
            position_ms: st.position_ms,
            length_ms: cur.length_ms,
            volume: st.volume,
            pan: st.pan,
            shuffle: st.shuffle,
            repeat: st.repeat,
            eq_enabled: st.eq_enabled,
            vis_enabled: st.vis_enabled,
            tracks: st.tracks.iter().map(|t| t.title.clone()).collect(),
        }
    }

    pub fn update_player_state(
        &mut self,
        status: Option<&str>,
        volume: Option<i32>,
        pan: Option<i32>,
        shuffle: Option<bool>,
        repeat: Option<bool>,
        eq_enabled: Option<bool>,
        track_index: Option<usize>,
        position_ms: Option<f64>,
        track_title: Option<&str>,
    ) -> PlayerStateDto {
        {
            let mut st = self.player_state.borrow_mut();
            if let Some(s) = status {
                st.status = match s {
                    "playing" => Status::Playing,
                    "paused" => Status::Paused,
                    _ => Status::Stopped,
                };
            }
            if let Some(v) = volume {
                st.volume = v.clamp(0, 255);
            }
            if let Some(p) = pan {
                st.pan = p.clamp(-127, 127);
            }
            if let Some(sh) = shuffle {
                st.shuffle = sh;
            }
            if let Some(rp) = repeat {
                st.repeat = rp;
            }
            if let Some(eq) = eq_enabled {
                st.eq_enabled = eq;
            }
            if let Some(idx) = track_index {
                if !st.tracks.is_empty() {
                    st.track_index = idx % st.tracks.len();
                    st.position_ms = 0.0;
                }
            }
            if let Some(pos) = position_ms {
                st.position_ms = pos.max(0.0);
            }
            if let Some(title) = track_title {
                let idx = st.track_index.min(st.tracks.len().saturating_sub(1));
                if let Some(t) = st.tracks.get_mut(idx) {
                    t.title = title.to_string();
                }
            }
        }
        self.live_dirty = true;
        self.player_state()
    }

    // -----------------------------------------------------------------------
    // Hierarchy, Hit Testing & Live Element Inspector

    pub fn window_tree(&self, window_id: usize) -> Option<TreeNodeDto> {
        self.tree_cache
            .get(&WindowId(window_id as u32))
            .map(TreeNodeDto::from)
    }

    fn refresh_modern_window_tree(&mut self, wid: WindowId) {
        if self.project.is_classic() {
            return;
        }
        if let Some(tree) = self
            .runtime
            .as_mut()
            .and_then(|rt| rt.inspect_window_tree(wid))
        {
            self.tree_cache.insert(wid, tree);
        }
    }

    pub fn hit_test_all(&mut self, window_id: usize, x: i32, y: i32) -> Vec<HitCandidateDto> {
        let wid = WindowId(window_id as u32);
        self.refresh_modern_window_tree(wid);
        let Some(tree) = self.tree_cache.get(&wid) else {
            return Vec::new();
        };
        hit_tree_candidates(tree, x, y)
            .into_iter()
            .map(|node| {
                let is_classic_part = node.obj_id >= CLASSIC_PART_BASE;
                let classic_zone_label = if is_classic_part {
                    let sheet = node
                        .attrs
                        .iter()
                        .find(|(k, _)| k == "sheet")
                        .map(|(_, v)| v.as_str());
                    let zone = node
                        .attrs
                        .iter()
                        .find(|(k, _)| k == "zone")
                        .map(|(_, v)| v.as_str());
                    match (sheet, zone) {
                        (Some(sh), Some(zid)) => db()
                            .sheet(sh)
                            .and_then(|s| s.zones.iter().find(|z| z.id.eq_ignore_ascii_case(zid)))
                            .map(|z| z.title.clone())
                            .or_else(|| Some(classic_zone_doc(sh, zid).0.to_string())),
                        _ => None,
                    }
                } else {
                    None
                };
                HitCandidateDto {
                    obj_id: node.obj_id,
                    id: node.id.clone(),
                    tag: node.tag.clone(),
                    class_name: node.class_name.clone(),
                    rect: node.rect.into(),
                    ghost: node.ghost,
                    is_container: is_container_node(node),
                    is_classic_part,
                    classic_zone_label,
                }
            })
            .collect()
    }

    pub fn hit_test(&mut self, window_id: usize, x: i32, y: i32) -> Option<ObjectInspectionDto> {
        let first = self.hit_test_all(window_id, x, y).into_iter().next()?;
        self.inspect_object(window_id, first.obj_id)
    }

    pub fn inspect_object(&self, window_id: usize, obj_id: usize) -> Option<ObjectInspectionDto> {
        let wid = WindowId(window_id as u32);
        let node = self
            .tree_cache
            .get(&wid)
            .and_then(|tree| find_tree_node(tree, obj_id))
            .cloned()
            .or_else(|| {
                self.runtime
                    .as_ref()
                    .and_then(|rt| rt.inspect_object(obj_id))
            })?;

        let dto_node = TreeNodeDto::from(&node);

        let mut classic_sheet = None;
        let mut classic_zone_id = None;
        let mut classic_zone_label = None;
        let mut classic_zone_desc = None;
        let mut bitmaps = Vec::new();

        if obj_id >= CLASSIC_PART_BASE {
            let sheet = node
                .attrs
                .iter()
                .find(|(k, _)| k == "sheet")
                .map(|(_, v)| v.clone());
            let zone_id = node
                .attrs
                .iter()
                .find(|(k, _)| k == "zone")
                .map(|(_, v)| v.clone());
            if let (Some(sh), Some(zid)) = (sheet.as_deref(), zone_id.as_deref()) {
                let sheet_doc = db().sheet(sh);
                let zone_doc =
                    sheet_doc.and_then(|s| s.zones.iter().find(|z| z.id.eq_ignore_ascii_case(zid)));
                let (lbl, desc) = if let Some(zd) = zone_doc {
                    (zd.title.as_str(), zd.summary.as_str())
                } else {
                    classic_zone_doc(sh, zid)
                };
                classic_zone_label = Some(lbl.to_string());
                classic_zone_desc = Some(desc.to_string());
                for b in classic_sheet_regions() {
                    if b.file.eq_ignore_ascii_case(sh) && b.id.eq_ignore_ascii_case(zid) {
                        bitmaps.push(SpriteZoneDto {
                            id: b.id.to_string(),
                            file: b.file.to_string(),
                            x: b.x,
                            y: b.y,
                            w: b.w.unwrap_or(0),
                            h: b.h.unwrap_or(0),
                            gamma_group: None,
                            label: lbl.to_string(),
                            summary: desc.to_string(),
                            compat: zone_doc
                                .and_then(|z| z.compat.clone())
                                .or_else(|| sheet_doc.and_then(|s| s.compat.clone())),
                        });
                    }
                }
            }
            classic_sheet = sheet;
            classic_zone_id = zone_id;
        } else if let Some(rt) = self.runtime.as_ref() {
            let all_bitmaps = rt.inspect_bitmaps();
            for (k, v) in &node.attrs {
                let klc = k.to_ascii_lowercase();
                if matches!(
                    klc.as_str(),
                    "image"
                        | "downimage"
                        | "hoverimage"
                        | "activeimage"
                        | "disabledimage"
                        | "thumb"
                        | "downthumb"
                        | "hoverthumb"
                        | "background"
                        | "barleft"
                        | "barmiddle"
                        | "barright"
                        | "left"
                        | "middle"
                        | "right"
                ) {
                    if let Some(b) = all_bitmaps.iter().find(|bm| bm.id.eq_ignore_ascii_case(v)) {
                        bitmaps.push(SpriteZoneDto {
                            id: b.id.to_string(),
                            file: b.file.to_string(),
                            x: b.x,
                            y: b.y,
                            w: b.w.unwrap_or(0),
                            h: b.h.unwrap_or(0),
                            gamma_group: b.gamma_group.as_deref().map(str::to_string),
                            label: format!("{k} = {v}"),
                            summary: format!("{} ({}, {})", b.file, b.x, b.y),
                            compat: None,
                        });
                    }
                }
            }
        }

        let scripts = self
            .scripts_cache
            .iter()
            .filter(|s| {
                s.group_obj_id == Some(obj_id)
                    || s.bindings.iter().any(|b| b.bound_obj_id == Some(obj_id))
                    || s.globals.iter().any(|g| g.gui_obj == Some(obj_id))
            })
            .map(|s| s.id.clone())
            .collect();

        let (xml_file, xml_line) = if !node.id.is_empty() && obj_id < CLASSIC_PART_BASE {
            match self.project.find_xml_id(&node.id) {
                Some((f, l)) => (Some(f), Some(l)),
                None => (None, None),
            }
        } else {
            (None, None)
        };

        let modern_doc = db().modern_element(&node.tag);
        let modern_doc_tag = modern_doc.map(|d| d.tag.clone());
        let modern_doc_summary = modern_doc.map(|d| d.summary.clone());
        let compat = if let Some(sh) = classic_sheet.as_deref() {
            let sdoc = db().sheet(sh);
            let zdoc = classic_zone_id.as_deref().and_then(|zid| {
                sdoc.and_then(|s| s.zones.iter().find(|z| z.id.eq_ignore_ascii_case(zid)))
            });
            zdoc.and_then(|z| z.compat.clone())
                .or_else(|| sdoc.and_then(|s| s.compat.clone()))
        } else {
            modern_doc.and_then(|d| d.compat.clone())
        };

        Some(ObjectInspectionDto {
            window_id,
            node: dto_node,
            bitmaps,
            scripts,
            xml_file,
            xml_line,
            classic_sheet,
            classic_zone_id,
            classic_zone_label,
            classic_zone_desc,
            modern_doc_tag,
            modern_doc_summary,
            compat,
        })
    }

    pub fn inspect_set_param(&mut self, obj_id: usize, key: &str, value: &str) -> bool {
        if obj_id >= CLASSIC_PART_BASE {
            return false;
        }
        let Some(rt) = self.runtime.as_mut() else {
            return false;
        };
        let ok = rt.inspect_set_param(obj_id, key, value);
        if ok {
            let _ = rt.tick();
            self.refresh_trees();
            self.live_dirty = true;
        }
        ok
    }

    // -----------------------------------------------------------------------
    // Color Themes (<gammaset>)

    pub fn list_gamma_sets(&self) -> Vec<GammaSetDto> {
        self.project
            .list_gamma_sets()
            .into_iter()
            .map(|(id, groups)| GammaSetDto {
                id,
                groups: groups
                    .into_iter()
                    .map(|(gid, red, green, blue, gray)| GammaGroupDto {
                        id: gid,
                        red,
                        green,
                        blue,
                        gray,
                    })
                    .collect(),
            })
            .collect()
    }

    pub fn upsert_gamma_set(
        &mut self,
        theme_id: &str,
        groups: &[GammaGroupDto],
    ) -> Result<ProjectSummaryDto, String> {
        let tuples = groups
            .iter()
            .map(|g| (g.id.clone(), g.red, g.green, g.blue, g.gray))
            .collect::<Vec<_>>();
        let snap = self.snapshot_project_state(format!("Save theme '{theme_id}'"));
        self.project.upsert_gamma_set(theme_id, &tuples)?;
        self.push_project_undo_entry(snap);
        self.gamma_preview_saved_theme = None;
        let summary = self.rebuild();
        // Activate the saved theme immediately so the user sees it live!
        Ok(self
            .select_color_theme(theme_id)
            .into_with_fallback(summary))
    }

    /// Rebuilds the live runtime temporarily with unsaved `<gammaset>` values, reusing
    /// decoded `StudioAssets` pictures and fonts for fast real-time slider preview.
    pub fn preview_gamma_set(&mut self, groups: &[GammaGroupDto]) -> Result<(), String> {
        if self.project.is_classic() {
            return Ok(());
        }
        if self.gamma_preview_saved_theme.is_none() {
            let prev = self
                .runtime
                .as_ref()
                .and_then(|rt| rt.color_theme().map(str::to_string));
            self.gamma_preview_saved_theme = Some(prev);
        }
        let open_layouts: Vec<(String, Option<String>)> = self
            .runtime
            .as_ref()
            .map(|rt| {
                rt.inspect_containers()
                    .into_iter()
                    .filter(|c| c.visible)
                    .map(|c| (c.id, c.active_layout))
                    .collect()
            })
            .unwrap_or_default();

        let tuples = groups
            .iter()
            .map(|g| (g.id.clone(), g.red, g.green, g.blue, g.gray))
            .collect::<Vec<_>>();
        let mut tmp = self.project.clone();
        tmp.upsert_gamma_set("__studio_live_preview__", &tuples)?;
        let (mem_files, _compiled) = tmp.build_runtime_files()?;
        let host_files = mem_files.clone();

        let assets = if let Some(existing) = self.assets.as_ref() {
            existing.borrow_mut().set_files(Box::new(host_files));
            Rc::clone(existing)
        } else {
            Rc::new(RefCell::new(StudioAssets::new(Box::new(host_files))))
        };
        let host = StudioHost {
            assets: Rc::clone(&assets),
            logs: Rc::clone(&self.logs),
        };
        let player = StudioPlayer {
            state: Rc::clone(&self.player_state),
            logs: Rc::clone(&self.logs),
        };
        let clock = Rc::clone(&self.clock_ms);
        clock.set(self.elapsed_ms);
        let mut rt = SkinRuntime::new(
            Box::new(mem_files),
            Box::new(host),
            Box::new(player),
            SkinSetup {
                skin_name: self.project.name.clone(),
                ..SkinSetup::default()
            },
            Rc::new(move || clock.get()),
        );
        let mut pres = rt.presentation();
        pres.viewport = (900, 700);
        pres.free_windows = true;
        rt.set_presentation(&pres);
        rt.load();
        rt.set_app_active(true);
        for (cid, layout_opt) in &open_layouts {
            rt.open_window(cid);
            if let Some(layout) = layout_opt.as_deref() {
                let target = rt.window_ids().into_iter().find_map(|wid| {
                    let info = rt.window_info(wid);
                    if info.container.eq_ignore_ascii_case(cid) {
                        Some((wid, info.layout))
                    } else {
                        None
                    }
                });
                if let Some((wid, cur_layout)) = target {
                    if !layout.is_empty() && !cur_layout.eq_ignore_ascii_case(layout) {
                        rt.set_window_layout(wid, layout);
                    }
                }
            }
        }
        rt.select_color_theme("__studio_live_preview__");
        let _ = rt.tick();

        self.assets = Some(assets);
        self.runtime = Some(rt);
        self.refresh_trees();
        self.live_dirty = true;
        Ok(())
    }

    /// Cancels an active unsaved gamma preview and restores the committed project theme.
    pub fn clear_gamma_preview(&mut self) -> ProjectSummaryDto {
        if let Some(prev_theme) = self.gamma_preview_saved_theme.take() {
            let summary = self.rebuild();
            if let Some(theme) = prev_theme.as_deref() {
                return self.select_color_theme(theme).into_with_fallback(summary);
            }
            return summary;
        }
        self.summary()
    }

    /// Counts how many `<bitmap>` and `<color>` definitions reference each `gammagroup` id.
    pub fn gamma_group_usage(&self) -> std::collections::BTreeMap<String, usize> {
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        if let Some(rt) = self.runtime.as_ref() {
            for b in rt.inspect_bitmaps() {
                if let Some(g) = b.gamma_group.as_deref() {
                    if !g.is_empty() {
                        *counts.entry(g.to_string()).or_insert(0) += 1;
                    }
                }
            }
        }
        for (path, bytes) in &self.project.files {
            if !path.to_ascii_lowercase().ends_with(".xml") {
                continue;
            }
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            for line in text.lines() {
                let lc = line.to_ascii_lowercase();
                if lc.contains("<color ") && lc.contains("gammagroup=") {
                    if let Some(pos) = lc.find("gammagroup=\"") {
                        let rest = &line[pos + "gammagroup=\"".len()..];
                        if let Some(end) = rest.find('"') {
                            let g = rest[..end].trim();
                            if !g.is_empty() {
                                *counts.entry(g.to_string()).or_insert(0) += 1;
                            }
                        }
                    }
                }
            }
        }
        counts
    }

    /// Lists every `<bitmap>` and `<color>` across XML files with file, line, and `gammagroup`.
    pub fn list_gamma_assets(&self) -> Vec<GammaAssetEntry> {
        self.project.list_gamma_assets()
    }

    /// Assigns (or clears when `group_id` is empty) `gammagroup` on a single `<bitmap>`/`<color>`.
    pub fn set_element_gamma_group(
        &mut self,
        xml_file: &str,
        line: usize,
        group_id: &str,
    ) -> Result<ProjectSummaryDto, String> {
        let label = if group_id.trim().is_empty() {
            format!("Remove gammagroup at {xml_file}:{line}")
        } else {
            format!(
                "Assign gammagroup '{}' at {xml_file}:{line}",
                group_id.trim()
            )
        };
        let snap = self.snapshot_project_state(label);
        let changed = self
            .project
            .set_element_gamma_group(xml_file, line, group_id)?;
        if changed {
            self.push_project_undo_entry(snap);
            self.project_ctx_dirty = true;
            return Ok(self.rebuild());
        }
        Ok(self.summary())
    }

    /// Assigns `gammagroup="<group_id>"` to all untagged `<bitmap>` tags in project XML.
    pub fn assign_default_gamma_group(&mut self, group_id: &str) -> (usize, ProjectSummaryDto) {
        let snap = self.snapshot_project_state(format!("Tag bitmaps with gammagroup '{group_id}'"));
        let count = self.project.assign_default_gamma_group(group_id);
        if count > 0 {
            self.push_project_undo_entry(snap);
            self.project_ctx_dirty = true;
            return (count, self.rebuild());
        }
        (0, self.summary())
    }

    // -----------------------------------------------------------------------
    // CodeMirror 6 Autocomplete & Hover

    pub fn complete_code(
        &mut self,
        path: &str,
        text: &str,
        cursor_utf16: usize,
        explicit: bool,
    ) -> String {
        #[derive(Serialize)]
        struct CmItem {
            label: String,
            apply: String,
            kind: String,
            desc: String,
            #[serde(rename = "cursorBack")]
            cursor_back: usize,
        }
        #[derive(Serialize)]
        struct CmResp {
            from: usize,
            to: usize,
            items: Vec<CmItem>,
        }

        let lang = CodeLang::from_path(path);
        if lang == CodeLang::Plain {
            return "{\"from\":0,\"to\":0,\"items\":[]}".into();
        }
        self.ensure_project_ctx();

        let cursor_byte = utf16_to_byte_idx(text, cursor_utf16);
        let (items, replace_byte) = match lang {
            CodeLang::Xml => {
                compute_xml_completions(text, cursor_byte, explicit, &self.project_ctx)
            }
            CodeLang::Maki => {
                let mctx = MakiFileContext::parse(text, &self.project_ctx);
                compute_maki_completions(text, cursor_byte, explicit, &self.project_ctx, &mctx)
            }
            CodeLang::Plain => (Vec::new(), cursor_byte),
        };

        let resp = CmResp {
            from: byte_idx_to_utf16(text, replace_byte),
            to: cursor_utf16,
            items: items
                .into_iter()
                .map(|it| CmItem {
                    label: it.label,
                    apply: it.insert,
                    kind: it.kind,
                    desc: it.desc,
                    cursor_back: it.cursor_back,
                })
                .collect(),
        };
        serde_json::to_string(&resp).unwrap_or_else(|_| "{\"from\":0,\"to\":0,\"items\":[]}".into())
    }

    pub fn hover_code(&mut self, path: &str, text: &str, cursor_utf16: usize) -> String {
        #[derive(Serialize)]
        struct CmHover {
            title: String,
            badge: String,
            summary: String,
            extra: String,
            #[serde(rename = "docKind")]
            doc_kind: String,
            #[serde(rename = "docTarget")]
            doc_target: String,
            #[serde(rename = "jumpFile")]
            jump_file: String,
            #[serde(rename = "jumpLine")]
            jump_line: usize,
        }

        let lang = CodeLang::from_path(path);
        if lang == CodeLang::Plain {
            return "null".into();
        }
        self.ensure_project_ctx();
        let cursor_byte = utf16_to_byte_idx(text, cursor_utf16);
        let mctx = if lang == CodeLang::Maki {
            MakiFileContext::parse(text, &self.project_ctx)
        } else {
            MakiFileContext::default()
        };
        let Some(info) = inspect_symbol_at_cursor(
            lang == CodeLang::Xml,
            lang == CodeLang::Maki,
            text,
            cursor_byte,
            &self.project_ctx,
            &mctx,
        ) else {
            return "null".into();
        };

        let hover = match info {
            CursorInspectorInfo::XmlElement {
                tag,
                title,
                maki_class,
                summary,
                attr_hint,
            } => {
                let extra = attr_hint
                    .map(|(an, at, ad)| format!("{an} ({at}): {ad}"))
                    .unwrap_or_default();
                CmHover {
                    title: format!("<{tag}> - {title}"),
                    badge: maki_class,
                    summary,
                    extra,
                    doc_kind: "xml".into(),
                    doc_target: tag,
                    jump_file: String::new(),
                    jump_line: 0,
                }
            }
            CursorInspectorInfo::MakiClass {
                name,
                parent,
                summary,
            } => CmHover {
                title: name.clone(),
                badge: parent.map_or_else(|| "MAKI Class".into(), |p| format!("extends {p}")),
                summary,
                extra: String::new(),
                doc_kind: "maki".into(),
                doc_target: name,
                jump_file: String::new(),
                jump_line: 0,
            },
            CursorInspectorInfo::MakiMember {
                class_name,
                sig,
                ret,
                is_event,
                desc,
            } => CmHover {
                title: format!("{class_name}.{sig}"),
                badge: if is_event {
                    "event".into()
                } else {
                    format!("-> {ret}")
                },
                summary: desc,
                extra: String::new(),
                doc_kind: "maki".into(),
                doc_target: class_name,
                jump_file: String::new(),
                jump_line: 0,
            },
            CursorInspectorInfo::XmlObjectRef {
                id,
                tag,
                maki_class,
                source_file,
                line,
            } => CmHover {
                title: format!("\"{id}\" -> <{tag}>"),
                badge: maki_class,
                summary: format!("XML element defined in {source_file}:{line}"),
                extra: String::new(),
                doc_kind: String::new(),
                doc_target: String::new(),
                jump_file: source_file,
                jump_line: line,
            },
            CursorInspectorInfo::MakiLanguage {
                id,
                title,
                kind,
                summary,
                extra,
            } => CmHover {
                title,
                badge: kind,
                summary,
                extra: extra.unwrap_or_default(),
                doc_kind: "maki".into(),
                doc_target: id,
                jump_file: String::new(),
                jump_line: 0,
            },
            CursorInspectorInfo::MakiFunction { sig, line, .. } => CmHover {
                title: sig,
                badge: "Function".into(),
                summary: format!("Script-declared function on line {line}"),
                extra: String::new(),
                doc_kind: String::new(),
                doc_target: String::new(),
                jump_file: path.to_string(),
                jump_line: line,
            },
        };
        serde_json::to_string(&hover).unwrap_or_else(|_| "null".into())
    }

    /// Resolves a Cmd/Ctrl+Click navigable reference at `cursor_utf16` (file path, bitmap/color/font/object id, or doc symbol).
    pub fn resolve_code_ref(&mut self, path: &str, text: &str, cursor_utf16: usize) -> String {
        #[derive(Serialize)]
        struct CodeRef {
            from: usize,
            to: usize,
            kind: String, // "file" | "xml_def" | "doc"
            label: String,
            #[serde(rename = "targetFile")]
            target_file: String,
            #[serde(rename = "targetLine")]
            target_line: usize,
            #[serde(rename = "docKind")]
            doc_kind: String,
            #[serde(rename = "docTarget")]
            doc_target: String,
        }

        let lang = CodeLang::from_path(path);
        if lang == CodeLang::Plain {
            return "null".into();
        }
        self.ensure_project_ctx();
        let cursor_byte = utf16_to_byte_idx(text, cursor_utf16).min(text.len());
        let bytes = text.as_bytes();

        // 1. Check if cursor is inside a quoted string `"..."` (works for both XML attrs & MAKI findObject)
        let mut q_start = None;
        let mut i = cursor_byte;
        while i > 0 {
            i -= 1;
            let b = bytes[i];
            if b == b'"' {
                q_start = Some(i);
                break;
            }
            if b == b'\n' || b == b'<' || b == b'>' {
                break;
            }
        }
        if let Some(qs) = q_start {
            let mut qe = cursor_byte;
            while qe < bytes.len() && bytes[qe] != b'"' && bytes[qe] != b'\n' && bytes[qe] != b'>' {
                qe += 1;
            }
            if qe < bytes.len() && bytes[qe] == b'"' && qe > qs + 1 {
                let inner = &text[qs + 1..qe];
                let from_u16 = byte_idx_to_utf16(text, qs + 1);
                let to_u16 = byte_idx_to_utf16(text, qe);

                if lang == CodeLang::Xml {
                    let before_q = text[..qs].trim_end();
                    let attr_name = before_q.strip_suffix('=').map(|s| {
                        let t = s.trim_end();
                        let astart = t
                            .rfind(|c: char| {
                                !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':'))
                            })
                            .map_or(0, |p| p + 1);
                        t[astart..].to_ascii_lowercase()
                    });

                    if let Some(attr) = attr_name {
                        // File path reference (`file="img/play.png"`, `file="scripts/eq.maki"`, `file="xml/..."`)
                        if attr == "file" {
                            let norm = inner.replace('\\', "/");
                            let resolved = self
                                .project
                                .files
                                .keys()
                                .find(|k| k.eq_ignore_ascii_case(&norm))
                                .or_else(|| {
                                    // If referencing compiled `.maki`, prefer its `.m` source if present
                                    norm.strip_suffix(".maki").and_then(|stem| {
                                        let m = format!("{stem}.m");
                                        self.project
                                            .files
                                            .keys()
                                            .find(|k| k.eq_ignore_ascii_case(&m))
                                    })
                                })
                                .or_else(|| {
                                    let base = norm.rsplit('/').next().unwrap_or(&norm);
                                    self.project.files.keys().find(|k| {
                                        k.rsplit('/')
                                            .next()
                                            .is_some_and(|b| b.eq_ignore_ascii_case(base))
                                    })
                                })
                                .cloned();
                            if let Some(target_file) = resolved {
                                return serde_json::to_string(&CodeRef {
                                    from: from_u16,
                                    to: to_u16,
                                    kind: "file".into(),
                                    label: format!("Open {target_file}"),
                                    target_file,
                                    target_line: 0,
                                    doc_kind: String::new(),
                                    doc_target: String::new(),
                                })
                                .unwrap_or_else(|_| "null".into());
                            }
                        }

                        // Bitmap ID reference (`image="play"`, `downimage="play.down"`, `thumb="..."`)
                        if matches!(
                            attr.as_str(),
                            "image"
                                | "hoverimage"
                                | "downimage"
                                | "activeimage"
                                | "disabledimage"
                                | "thumb"
                                | "hoverthumb"
                                | "downthumb"
                                | "background"
                                | "topleft"
                                | "top"
                                | "topright"
                                | "left"
                                | "middle"
                                | "right"
                                | "bottomleft"
                                | "bottom"
                                | "bottomright"
                                | "bitmap"
                                | "normal"
                                | "hover"
                                | "down"
                        ) {
                            if let Some(bm) = self
                                .project_ctx
                                .bitmaps
                                .iter()
                                .find(|b| b.id.eq_ignore_ascii_case(inner))
                            {
                                return serde_json::to_string(&CodeRef {
                                    from: from_u16,
                                    to: to_u16,
                                    kind: "xml_def".into(),
                                    label: format!(
                                        "Go to <bitmap id=\"{}\"> ({}:{})",
                                        bm.id, bm.source_file, bm.line
                                    ),
                                    target_file: bm.source_file.clone(),
                                    target_line: bm.line,
                                    doc_kind: String::new(),
                                    doc_target: String::new(),
                                })
                                .unwrap_or_else(|_| "null".into());
                            }
                        }

                        // Color ID reference
                        if attr.contains("color") {
                            if let Some(col) = self
                                .project_ctx
                                .colors
                                .iter()
                                .find(|c| c.id.eq_ignore_ascii_case(inner))
                            {
                                return serde_json::to_string(&CodeRef {
                                    from: from_u16,
                                    to: to_u16,
                                    kind: "xml_def".into(),
                                    label: format!(
                                        "Go to <color id=\"{}\"> ({}:{})",
                                        col.id, col.source_file, col.line
                                    ),
                                    target_file: col.source_file.clone(),
                                    target_line: col.line,
                                    doc_kind: String::new(),
                                    doc_target: String::new(),
                                })
                                .unwrap_or_else(|_| "null".into());
                            }
                        }

                        // Font ID reference
                        if attr == "font" {
                            if let Some(fnt) = self
                                .project_ctx
                                .fonts
                                .iter()
                                .find(|f| f.id.eq_ignore_ascii_case(inner))
                            {
                                return serde_json::to_string(&CodeRef {
                                    from: from_u16,
                                    to: to_u16,
                                    kind: "xml_def".into(),
                                    label: format!(
                                        "Go to font \"{}\" ({}:{})",
                                        fnt.id, fnt.source_file, fnt.line
                                    ),
                                    target_file: fnt.source_file.clone(),
                                    target_line: fnt.line,
                                    doc_kind: String::new(),
                                    doc_target: String::new(),
                                })
                                .unwrap_or_else(|_| "null".into());
                            }
                        }

                        // Object / groupdef / target id reference
                        if matches!(attr.as_str(), "id" | "target" | "param") {
                            if let Some(obj) = self.project_ctx.objects.iter().find(|o| {
                                o.id.eq_ignore_ascii_case(inner)
                                    && (o.source_file != path
                                        || o.tag.eq_ignore_ascii_case("groupdef"))
                            }) {
                                return serde_json::to_string(&CodeRef {
                                    from: from_u16,
                                    to: to_u16,
                                    kind: "xml_def".into(),
                                    label: format!(
                                        "Go to <{} id=\"{}\"> ({}:{})",
                                        obj.tag, obj.id, obj.source_file, obj.line
                                    ),
                                    target_file: obj.source_file.clone(),
                                    target_line: obj.line,
                                    doc_kind: String::new(),
                                    doc_target: String::new(),
                                })
                                .unwrap_or_else(|_| "null".into());
                            }
                        }
                    }
                } else if lang == CodeLang::Maki {
                    // MAKI `#include "path"` -> project file or MAKI #include docs
                    let line_start = text[..qs].rfind('\n').map_or(0, |p| p + 1);
                    let line_before = text[line_start..qs].trim();
                    if line_before.eq_ignore_ascii_case("#include") {
                        let norm = inner.replace('\\', "/");
                        if let Some(target_file) = self
                            .project
                            .files
                            .keys()
                            .find(|k| k.eq_ignore_ascii_case(&norm))
                            .cloned()
                        {
                            return serde_json::to_string(&CodeRef {
                                from: from_u16,
                                to: to_u16,
                                kind: "file".into(),
                                label: format!("Open {target_file}"),
                                target_file,
                                target_line: 0,
                                doc_kind: String::new(),
                                doc_target: String::new(),
                            })
                            .unwrap_or_else(|_| "null".into());
                        }
                        return serde_json::to_string(&CodeRef {
                            from: from_u16,
                            to: to_u16,
                            kind: "doc".into(),
                            label: format!("Open #include ({inner}) docs"),
                            target_file: String::new(),
                            target_line: 0,
                            doc_kind: "maki".into(),
                            doc_target: "#include".into(),
                        })
                        .unwrap_or_else(|_| "null".into());
                    }

                    // MAKI findObject("id") / getContainer("id") / getLayout("id") / newGroup("id") -> XML definition
                    if let Some(obj) = self
                        .project_ctx
                        .objects
                        .iter()
                        .chain(self.project_ctx.layouts.iter())
                        .chain(self.project_ctx.containers.iter())
                        .chain(self.project_ctx.groupdefs.iter())
                        .find(|o| o.id.eq_ignore_ascii_case(inner))
                    {
                        return serde_json::to_string(&CodeRef {
                            from: from_u16,
                            to: to_u16,
                            kind: "xml_def".into(),
                            label: format!(
                                "Go to <{} id=\"{}\"> ({}:{})",
                                obj.tag, obj.id, obj.source_file, obj.line
                            ),
                            target_file: obj.source_file.clone(),
                            target_line: obj.line,
                            doc_kind: String::new(),
                            doc_target: String::new(),
                        })
                        .unwrap_or_else(|_| "null".into());
                    }
                    if let Some(bm) = self
                        .project_ctx
                        .bitmaps
                        .iter()
                        .find(|b| b.id.eq_ignore_ascii_case(inner))
                    {
                        return serde_json::to_string(&CodeRef {
                            from: from_u16,
                            to: to_u16,
                            kind: "xml_def".into(),
                            label: format!(
                                "Go to <bitmap id=\"{}\"> ({}:{})",
                                bm.id, bm.source_file, bm.line
                            ),
                            target_file: bm.source_file.clone(),
                            target_line: bm.line,
                            doc_kind: String::new(),
                            doc_target: String::new(),
                        })
                        .unwrap_or_else(|_| "null".into());
                    }
                }
            }
        }

        // 2. Fallback: XML <tag> or MAKI Class/Method -> open Docs
        let mctx = if lang == CodeLang::Maki {
            MakiFileContext::parse(text, &self.project_ctx)
        } else {
            MakiFileContext::default()
        };
        if let Some(info) = inspect_symbol_at_cursor(
            lang == CodeLang::Xml,
            lang == CodeLang::Maki,
            text,
            cursor_byte,
            &self.project_ctx,
            &mctx,
        ) {
            // Find word bounds around cursor for clean underline
            let mut ws = cursor_byte;
            while ws > 0
                && (bytes[ws - 1].is_ascii_alphanumeric()
                    || matches!(bytes[ws - 1], b'_' | b'-' | b':'))
            {
                ws -= 1;
            }
            let mut we = cursor_byte;
            while we < bytes.len()
                && (bytes[we].is_ascii_alphanumeric() || matches!(bytes[we], b'_' | b'-' | b':'))
            {
                we += 1;
            }
            let from_u16 = byte_idx_to_utf16(text, ws);
            let to_u16 = byte_idx_to_utf16(text, we);
            if to_u16 > from_u16 {
                match info {
                    CursorInspectorInfo::XmlElement { tag, .. } => {
                        return serde_json::to_string(&CodeRef {
                            from: from_u16,
                            to: to_u16,
                            kind: "doc".into(),
                            label: format!("Open <{tag}> docs"),
                            target_file: String::new(),
                            target_line: 0,
                            doc_kind: "xml".into(),
                            doc_target: tag,
                        })
                        .unwrap_or_else(|_| "null".into());
                    }
                    CursorInspectorInfo::MakiClass { name, .. }
                    | CursorInspectorInfo::MakiMember {
                        class_name: name, ..
                    } => {
                        return serde_json::to_string(&CodeRef {
                            from: from_u16,
                            to: to_u16,
                            kind: "doc".into(),
                            label: format!("Open MAKI {name} docs"),
                            target_file: String::new(),
                            target_line: 0,
                            doc_kind: "maki".into(),
                            doc_target: name,
                        })
                        .unwrap_or_else(|_| "null".into());
                    }
                    CursorInspectorInfo::XmlObjectRef {
                        id,
                        source_file,
                        line,
                        ..
                    } => {
                        return serde_json::to_string(&CodeRef {
                            from: from_u16,
                            to: to_u16,
                            kind: "xml_def".into(),
                            label: format!("Go to \"{id}\" ({source_file}:{line})"),
                            target_file: source_file,
                            target_line: line,
                            doc_kind: String::new(),
                            doc_target: String::new(),
                        })
                        .unwrap_or_else(|_| "null".into());
                    }
                    CursorInspectorInfo::MakiLanguage { id, .. } => {
                        let link_from = if ws > 0 && bytes[ws - 1] == b'#' {
                            byte_idx_to_utf16(text, ws - 1)
                        } else {
                            from_u16
                        };
                        return serde_json::to_string(&CodeRef {
                            from: link_from,
                            to: to_u16,
                            kind: "doc".into(),
                            label: format!("Open MAKI {id} docs"),
                            target_file: String::new(),
                            target_line: 0,
                            doc_kind: "maki".into(),
                            doc_target: id,
                        })
                        .unwrap_or_else(|_| "null".into());
                    }
                    CursorInspectorInfo::MakiFunction { name, line, .. } => {
                        return serde_json::to_string(&CodeRef {
                            from: from_u16,
                            to: to_u16,
                            kind: "xml_def".into(),
                            label: format!("Go to Function {name} (line {line})"),
                            target_file: path.to_string(),
                            target_line: line,
                            doc_kind: String::new(),
                            doc_target: String::new(),
                        })
                        .unwrap_or_else(|_| "null".into());
                    }
                }
            }
        }
        "null".into()
    }

    // -----------------------------------------------------------------------
    // Debug: Scripts, Disassembly, Draw List & Console

    pub fn scripts(&self) -> Vec<ScriptDto> {
        self.scripts_cache
            .iter()
            .map(|s| ScriptDto {
                script_index: s.script_index,
                id: s.id.clone(),
                group_obj_id: s.group_obj_id,
                group_xml_id: s.group_xml_id.clone(),
                disabled: s.disabled,
                instruction_count: s.program.code.len(),
                bindings: s
                    .bindings
                    .iter()
                    .map(|b| ScriptBindingDto {
                        var_index: b.var_index,
                        bound_obj_id: b.bound_obj_id,
                        bound_obj_xml_id: b.bound_obj_xml_id.clone(),
                        class_name: b.class_name.clone(),
                        event_name: b.event_name.clone(),
                        code_index: b.code_index,
                    })
                    .collect(),
                globals: s
                    .globals
                    .iter()
                    .map(|g| ScriptVarDto {
                        index: g.index,
                        type_name: g.type_name.clone(),
                        value: g.value.clone(),
                        gui_obj: g.gui_obj,
                    })
                    .collect(),
            })
            .collect()
    }

    pub fn disassemble_script(&self, path: &str) -> String {
        if let Some((_, bytes)) = self.find_file_bytes_ci(path) {
            if path.to_ascii_lowercase().ends_with(".m") {
                let src = String::from_utf8_lossy(bytes);
                return match crate::maki_compiler::compile_maki(&src) {
                    Ok(compiled) => disassemble_maki(&compiled, path),
                    Err(err) => format!("// Compile error:\n// {err}"),
                };
            }
            return disassemble_maki(bytes, path);
        }
        // Try matching a `.maki` script compiled from `.m` source in project
        if let Some(stem) = path.strip_suffix(".maki") {
            let m_path = format!("{stem}.m");
            if let Some((_, bytes)) = self.find_file_bytes_ci(&m_path) {
                let src = String::from_utf8_lossy(bytes);
                return match crate::maki_compiler::compile_maki(&src) {
                    Ok(compiled) => disassemble_maki(&compiled, path),
                    Err(err) => format!("// Compile error:\n// {err}"),
                };
            }
        }
        format!("// Script '{path}' not found in project.")
    }

    pub fn decompile_script(&self, path: &str) -> String {
        if let Some((_, bytes)) = self.find_file_bytes_ci(path) {
            if path.to_ascii_lowercase().ends_with(".m") {
                return String::from_utf8_lossy(bytes).into_owned();
            }
            return match crate::maki_decompiler::decompile_maki(bytes, path) {
                Ok(src) => src,
                Err(err) => format!(
                    "// Decompile error: {err}\n\n{}",
                    disassemble_maki(bytes, path)
                ),
            };
        }
        format!("// Script '{path}' not found in project.")
    }

    /// Decompiles a compiled `.maki` file into a sibling editable `.m` source file.
    pub fn extract_maki_source(
        &mut self,
        maki_path: &str,
    ) -> Result<(String, ProjectSummaryDto), String> {
        let Some((actual_path, bytes)) = self.find_file_bytes_ci(maki_path) else {
            return Err(format!("Script '{maki_path}' not found in project."));
        };
        let target = if let Some(dot) = actual_path.rfind('.') {
            format!("{}.m", &actual_path[..dot])
        } else {
            format!("{actual_path}.m")
        };
        if self.project.files.contains_key(&target) {
            return Ok((target, self.summary()));
        }
        let decompiled = crate::maki_decompiler::decompile_maki(bytes, &actual_path)?;
        self.push_project_undo(format!("Extract {target} from {actual_path}"));
        self.project
            .files
            .insert(target.clone(), decompiled.into_bytes());
        self.project_ctx_dirty = true;
        Ok((target, self.rebuild()))
    }

    pub fn draw_list(&mut self, window_id: usize) -> Vec<DrawCmdDto> {
        let wid = WindowId(window_id as u32);
        let Some(rt) = self.runtime.as_mut() else {
            return Vec::new();
        };
        let (cmds, owners) = rt.inspect_window_draw_owned(wid);
        let mut depth: usize = 0;
        let mut out = Vec::with_capacity(cmds.len());

        for (index, cmd) in cmds.iter().enumerate() {
            let owner_obj_id = owners.get(index).copied().flatten();
            let owner_label = owner_obj_id.and_then(|oid| {
                self.tree_cache
                    .get(&wid)
                    .and_then(|tree| find_tree_node(tree, oid))
                    .map(|n| {
                        if n.id.is_empty() {
                            format!("<{}>", n.tag)
                        } else {
                            format!("<{} id=\"{}\">", n.tag, n.id)
                        }
                    })
                    .or_else(|| {
                        rt.inspect_object(oid).map(|n| {
                            if n.id.is_empty() {
                                format!("<{}>", n.tag)
                            } else {
                                format!("<{} id=\"{}\">", n.tag, n.id)
                            }
                        })
                    })
            });

            if matches!(cmd, DrawCmd::Unclip | DrawCmd::WindowEnd) {
                depth = depth.saturating_sub(1);
            }
            let cur_depth = depth;

            let dto = match cmd {
                DrawCmd::Image {
                    bitmap,
                    dst,
                    alpha,
                    gamma,
                    smooth,
                } => {
                    let gamma_str = gamma.filter(|g| !g.is_identity()).map(|g| {
                        if g.gray != 0 {
                            format!("R:{} G:{} B:{} (gray)", g.r, g.g, g.b)
                        } else {
                            format!("R:{} G:{} B:{}", g.r, g.g, g.b)
                        }
                    });
                    let src_rect = Some(RectDto {
                        left: bitmap.x,
                        top: bitmap.y,
                        width: bitmap.w.unwrap_or(dst.width),
                        height: bitmap.h.unwrap_or(dst.height),
                    });
                    DrawCmdDto {
                        index,
                        kind: "Image".into(),
                        summary: format!(
                            "{} ({}) -> {}x{} @({},{}) a={alpha}",
                            bitmap.id, bitmap.file, dst.width, dst.height, dst.left, dst.top
                        ),
                        rect: Some((*dst).into()),
                        src_rect,
                        owner_obj_id,
                        owner_label,
                        bitmap_file: Some(bitmap.file.to_string()),
                        bitmap_file_2x: bitmap.file_2x.as_ref().map(|s| s.to_string()),
                        bitmap_id: Some(bitmap.id.to_string()),
                        alpha: Some(*alpha),
                        smooth: Some(*smooth),
                        gamma: gamma_str,
                        color_hex: None,
                        text: None,
                        font_size: None,
                        scroll: None,
                        pixel_hash: None,
                        clip_depth: cur_depth,
                    }
                }
                DrawCmd::Fill { rect, color, alpha } => {
                    let hex = format!("#{:06X}", color.0 & 0x00ff_ffff);
                    DrawCmdDto {
                        index,
                        kind: "Fill".into(),
                        summary: format!(
                            "{hex} {}x{} @({},{}) a={alpha}",
                            rect.width, rect.height, rect.left, rect.top
                        ),
                        rect: Some((*rect).into()),
                        src_rect: None,
                        owner_obj_id,
                        owner_label,
                        bitmap_file: None,
                        bitmap_file_2x: None,
                        bitmap_id: None,
                        alpha: Some(*alpha),
                        smooth: None,
                        gamma: None,
                        color_hex: Some(hex),
                        text: None,
                        font_size: None,
                        scroll: None,
                        pixel_hash: None,
                        clip_depth: cur_depth,
                    }
                }
                DrawCmd::Text(t) => {
                    let hex = format!("#{:06X}", t.color.0 & 0x00ff_ffff);
                    DrawCmdDto {
                        index,
                        kind: "Text".into(),
                        summary: format!(
                            "\"{}\" {}px {hex}{}",
                            t.text,
                            t.size,
                            if t.scroll != 0 {
                                format!(" scroll={}", t.scroll)
                            } else {
                                String::new()
                            }
                        ),
                        rect: Some(t.rect.into()),
                        src_rect: None,
                        owner_obj_id,
                        owner_label,
                        bitmap_file: None,
                        bitmap_file_2x: None,
                        bitmap_id: None,
                        alpha: Some(t.alpha),
                        smooth: Some(t.smooth),
                        gamma: None,
                        color_hex: Some(hex),
                        text: Some(t.text.clone()),
                        font_size: Some(t.size),
                        scroll: Some(t.scroll),
                        pixel_hash: None,
                        clip_depth: cur_depth,
                    }
                }
                DrawCmd::BitmapText(t) => DrawCmdDto {
                    index,
                    kind: "BitmapText".into(),
                    summary: format!(
                        "\"{}\"{}",
                        t.text,
                        if t.scroll != 0 {
                            format!(" scroll={}", t.scroll)
                        } else {
                            String::new()
                        }
                    ),
                    rect: Some(t.rect.into()),
                    src_rect: None,
                    owner_obj_id,
                    owner_label,
                    bitmap_file: None,
                    bitmap_file_2x: None,
                    bitmap_id: None,
                    alpha: Some(t.alpha),
                    smooth: None,
                    gamma: None,
                    color_hex: None,
                    text: Some(t.text.clone()),
                    font_size: None,
                    scroll: Some(t.scroll),
                    pixel_hash: None,
                    clip_depth: cur_depth,
                },
                DrawCmd::Pixels {
                    rect,
                    w,
                    h,
                    argb,
                    alpha,
                    ..
                } => {
                    let mut hash: u32 = 2_166_136_261;
                    let step = (argb.len() / 256).max(1);
                    for &px in argb.iter().step_by(step) {
                        hash ^= px;
                        hash = hash.wrapping_mul(16_777_619);
                    }
                    DrawCmdDto {
                        index,
                        kind: "Pixels".into(),
                        summary: format!(
                            "{w}x{h} -> {}x{} @({},{}) #{:08X}",
                            rect.width, rect.height, rect.left, rect.top, hash
                        ),
                        rect: Some((*rect).into()),
                        src_rect: Some(RectDto {
                            left: 0,
                            top: 0,
                            width: *w,
                            height: *h,
                        }),
                        owner_obj_id,
                        owner_label,
                        bitmap_file: None,
                        bitmap_file_2x: None,
                        bitmap_id: None,
                        alpha: Some(*alpha),
                        smooth: None,
                        gamma: None,
                        color_hex: None,
                        text: None,
                        font_size: None,
                        scroll: None,
                        pixel_hash: Some(hash),
                        clip_depth: cur_depth,
                    }
                }
                DrawCmd::Clip(rect) => DrawCmdDto {
                    index,
                    kind: "Clip".into(),
                    summary: format!(
                        "{}x{} @({},{})",
                        rect.width, rect.height, rect.left, rect.top
                    ),
                    rect: Some((*rect).into()),
                    src_rect: None,
                    owner_obj_id,
                    owner_label,
                    bitmap_file: None,
                    bitmap_file_2x: None,
                    bitmap_id: None,
                    alpha: None,
                    smooth: None,
                    gamma: None,
                    color_hex: None,
                    text: None,
                    font_size: None,
                    scroll: None,
                    pixel_hash: None,
                    clip_depth: cur_depth,
                },
                DrawCmd::Unclip => DrawCmdDto {
                    index,
                    kind: "Unclip".into(),
                    summary: "Pop clip rect".into(),
                    rect: None,
                    src_rect: None,
                    owner_obj_id,
                    owner_label,
                    bitmap_file: None,
                    bitmap_file_2x: None,
                    bitmap_id: None,
                    alpha: None,
                    smooth: None,
                    gamma: None,
                    color_hex: None,
                    text: None,
                    font_size: None,
                    scroll: None,
                    pixel_hash: None,
                    clip_depth: cur_depth,
                },
                DrawCmd::WindowStart(_) => DrawCmdDto {
                    index,
                    kind: "WindowStart".into(),
                    summary: "Begin shaped window region mask".into(),
                    rect: None,
                    src_rect: None,
                    owner_obj_id,
                    owner_label,
                    bitmap_file: None,
                    bitmap_file_2x: None,
                    bitmap_id: None,
                    alpha: None,
                    smooth: None,
                    gamma: None,
                    color_hex: None,
                    text: None,
                    font_size: None,
                    scroll: None,
                    pixel_hash: None,
                    clip_depth: cur_depth,
                },
                DrawCmd::WindowEnd => DrawCmdDto {
                    index,
                    kind: "WindowEnd".into(),
                    summary: "End shaped window region mask".into(),
                    rect: None,
                    src_rect: None,
                    owner_obj_id,
                    owner_label,
                    bitmap_file: None,
                    bitmap_file_2x: None,
                    bitmap_id: None,
                    alpha: None,
                    smooth: None,
                    gamma: None,
                    color_hex: None,
                    text: None,
                    font_size: None,
                    scroll: None,
                    pixel_hash: None,
                    clip_depth: cur_depth,
                },
            };

            if matches!(cmd, DrawCmd::Clip(_) | DrawCmd::WindowStart(_)) {
                depth += 1;
            }
            out.push(dto);
        }
        out
    }

    pub fn console_logs(&self) -> Vec<ConsoleEntryDto> {
        self.logs
            .borrow()
            .iter()
            .map(|e| ConsoleEntryDto {
                kind: e.kind.to_string(),
                message: e.message.clone(),
            })
            .collect()
    }

    pub fn clear_console_logs(&self) {
        self.logs.borrow_mut().clear();
    }

    // -----------------------------------------------------------------------
    // Schema Docs Export

    pub fn docs_json() -> String {
        format!(
            "{{\"skin\":{},\"maki\":{}}}",
            raw_skin_docs_json(),
            raw_maki_docs_json()
        )
    }
}

trait FallbackSummary {
    fn into_with_fallback(self, _fallback: ProjectSummaryDto) -> ProjectSummaryDto;
}

impl FallbackSummary for ProjectSummaryDto {
    fn into_with_fallback(self, _fallback: ProjectSummaryDto) -> ProjectSummaryDto {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_classic_and_modern_templates_and_renders() {
        let mut core = StudioCore::new();
        let s1 = core.load_template("walkit_classic");
        assert!(s1.is_classic);
        assert!(!s1.windows.is_empty());
        let wid = s1.windows[0].id;
        let (w, h, rgba) = core.render_window_rgba(wid, 1).expect("render classic");
        assert_eq!(w, 275);
        assert_eq!(h, 116);
        assert_eq!(rgba.len(), (w * h * 4) as usize);

        let s2 = core.load_template("walkit_modern");
        assert!(!s2.is_classic);
        assert!(!s2.windows.is_empty());
        let wid2 = s2.windows[0].id;
        let (w2, h2, rgba2) = core.render_window_rgba(wid2, 2).expect("render modern 2x");
        assert!(w2 > 0 && h2 > 0);
        assert_eq!(rgba2.len(), (w2 * h2 * 4) as usize);
    }

    #[test]
    fn autocomplete_and_hover_work_without_egui() {
        let mut core = StudioCore::new();
        core.load_template("starter_2x");
        let comp = core.complete_code("skin.xml", "<bu", 3, true);
        assert!(comp.contains("button"));
        let hov = core.hover_code("skin.xml", "<button id=\"play\" />", 3);
        assert!(hov.contains("button"));
    }

    #[test]
    fn image_decode_commit_and_2x_sync_work() {
        let mut core = StudioCore::new();
        core.load_template("walkit_classic");
        let (info, rgba) = core
            .decode_image_rgba("cbuttons.bmp")
            .expect("decode cbuttons");
        assert!(info.width > 0 && info.height > 0);
        assert!(!info.zones.is_empty());
        core.commit_image_rgba("cbuttons.bmp", info.width, info.height, &rgba, true)
            .expect("live commit");
        core.commit_image_rgba("cbuttons.bmp", info.width, info.height, &rgba, false)
            .expect("full commit");
    }

    #[test]
    fn validator_clean_on_templates_and_catches_broken_references() {
        let mut core = StudioCore::new();
        for tpl in [
            "starter_2x",
            "walkit_modern",
            "drawer_maki",
            "minimal",
            "blank_modern",
            "walkit_classic",
            "blank_classic",
        ] {
            let summary = core.load_template(tpl);
            let problems: Vec<_> = summary
                .validation
                .iter()
                .filter(|i| i.severity != "ok")
                .map(|i| format!("[{}] {}:{:?} {}", i.severity, i.file, i.line, i.message))
                .collect();
            assert!(
                problems.is_empty(),
                "Expected template '{tpl}' to validate cleanly, got: {:?}",
                problems
            );
        }

        // Now load walkit_modern and deliberately break file, bitmap id, unclosed quote, and MAKI ref
        core.load_template("walkit_modern");
        let xml = core.read_text("skin.xml").expect("skin.xml");
        let broken_xml = xml
            .replacen("img/play.png", "img/does-not-exist.png", 1)
            .replacen("image=\"play\"", "image=\"play_renamed\"", 1)
            .replacen(
                "<elements>",
                "<elements>\n    <bitmap id=\"broken file=\"img/eq.png\" />",
                1,
            );
        let summary = core.write_text("skin.xml", &broken_xml, true);

        assert!(
            summary.validation.iter().any(|i| i.severity == "error"
                && i.message.contains("does-not-exist.png")
                && i.line.is_some()),
            "Expected missing file error, got: {:?}",
            summary
                .validation
                .iter()
                .map(|i| &i.message)
                .collect::<Vec<_>>()
        );
        assert!(
            summary.validation.iter().any(|i| i.severity == "warn"
                && i.message.contains("play_renamed")
                && i.line.is_some()),
            "Expected unknown bitmap id warning, got: {:?}",
            summary
                .validation
                .iter()
                .map(|i| &i.message)
                .collect::<Vec<_>>()
        );
        assert!(
            summary.validation.iter().any(|i| i.severity == "error"
                && i.message.contains("Unclosed quote")
                && i.line.is_some()),
            "Expected unclosed quote error, got: {:?}",
            summary
                .validation
                .iter()
                .map(|i| &i.message)
                .collect::<Vec<_>>()
        );

        // Also test MAKI findObject broken reference on drawer_maki
        core.load_template("drawer_maki");
        let maki_path = core
            .summary()
            .files
            .into_iter()
            .find(|f| f.path.ends_with(".m"))
            .expect("drawer_maki .m file")
            .path;
        let maki_src = core.read_text(&maki_path).expect("read .m");
        let broken_maki = format!("{maki_src}\n// test\nfindObject(\"missing_widget_id\");\n");
        let summary = core.write_text(&maki_path, &broken_maki, true);
        assert!(
            summary.validation.iter().any(|i| i.severity == "warn"
                && i.message.contains("missing_widget_id")
                && i.line.is_some()),
            "Expected unknown MAKI id warning, got: {:?}",
            summary
                .validation
                .iter()
                .map(|i| &i.message)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn project_undo_redo_restores_deleted_and_renamed_sprites() {
        let mut core = StudioCore::new();
        let initial = core.load_template("starter_2x");
        assert!(!initial.can_undo_project);
        assert!(!initial.can_redo_project);

        let target = "images/play.png";
        assert!(initial.files.iter().any(|f| f.path == target));

        // 1. Delete sprite + @2x, then undo and verify both are back
        let after_del = core.delete_file(target, true);
        assert!(!after_del.files.iter().any(|f| f.path == target));
        assert!(after_del.can_undo_project);
        let undone_del = core.undo_project().expect("undo delete");
        assert!(undone_del.label.contains("Delete"));
        assert!(undone_del.summary.files.iter().any(|f| f.path == target));
        assert!(
            undone_del
                .summary
                .files
                .iter()
                .find(|f| f.path == target)
                .expect("restored play.png")
                .has_hi_dpi
        );
        assert!(undone_del.summary.can_redo_project);

        // Redo delete, then undo again
        let redone_del = core.redo_project().expect("redo delete");
        assert!(!redone_del.summary.files.iter().any(|f| f.path == target));
        let undone_again = core.undo_project().expect("undo delete again");
        assert!(undone_again.summary.files.iter().any(|f| f.path == target));

        // 2. Rename sprite, then undo and verify original name + @2x are restored
        let renamed = "images/play-custom.png";
        let after_ren = core.rename_file(target, renamed).expect("rename");
        assert!(after_ren.files.iter().any(|f| f.path == renamed));
        assert!(!after_ren.files.iter().any(|f| f.path == target));
        let undone_ren = core.undo_project().expect("undo rename");
        assert!(undone_ren.label.contains("Rename"));
        assert!(undone_ren.summary.files.iter().any(|f| f.path == target));
        assert!(!undone_ren.summary.files.iter().any(|f| f.path == renamed));
    }

    #[test]
    fn live_gamma_preview_tints_pixels_and_reverts_cleanly() {
        let mut core = StudioCore::new();
        let summary = core.load_template("blank_modern");
        let wid = summary.windows[0].id;
        let orig_xml = core.read_text("skin.xml").expect("skin.xml");
        let (_, _, base_rgba) = core.render_window_rgba(wid, 1).expect("base render");

        let usage = core.gamma_group_usage();
        assert!(usage.get("Background").copied().unwrap_or(0) > 0);

        core.preview_gamma_set(&[GammaGroupDto {
            id: "Background".into(),
            red: 3200,
            green: -2400,
            blue: -2400,
            gray: false,
        }])
        .expect("live preview");
        // Live preview must not mutate committed project files
        assert_eq!(
            core.read_text("skin.xml").as_deref(),
            Some(orig_xml.as_str())
        );

        let wid_after = core.windows()[0].id;
        let (_, _, tinted_rgba) = core
            .render_window_rgba(wid_after, 1)
            .expect("tinted render");
        assert_ne!(
            base_rgba, tinted_rgba,
            "Expected live gamma preview to visibly tint rendered pixels"
        );

        let restored = core.clear_gamma_preview();
        let wid_restored = restored.windows[0].id;
        let (_, _, restored_rgba) = core
            .render_window_rgba(wid_restored, 1)
            .expect("restored render");
        assert_eq!(base_rgba, restored_rgba);
    }

    #[test]
    fn shipped_uncompilable_m_keeps_maki_while_edited_m_overrides_preview_and_export() {
        let mut core = StudioCore::new();
        core.load_template("walkit_modern");

        // 1. Add an uncompilable shipped `.m` next to shipped `scripts/eq.maki` (not user-edited)
        let orig_maki = core
            .project
            .files
            .get("scripts/eq.maki")
            .expect("shipped eq.maki")
            .clone();
        core.project.files.insert(
            "scripts/eq.m".into(),
            b"class UncompilableMcExeOnlySyntax { @@@ }".to_vec(),
        );
        let summary = core.rebuild();
        assert!(
            summary.build_error.is_none(),
            "Shipped unedited .m with companion .maki must not break loading: {:?}",
            summary.build_error
        );
        let exported = core.export_archive().expect("export with shipped .maki");
        assert!(!exported.is_empty());

        // 2. Now extract and edit `scripts/eq.m` -> BOTH preview and export must use compiled `.m`!
        core.load_template("walkit_modern");
        let (m_path, _) = core
            .extract_maki_source("scripts/eq.maki")
            .expect("extract eq.m");
        assert_eq!(m_path, "scripts/eq.m");
        let extracted = core.read_text(&m_path).expect("read extracted");
        // Modify constant `127` -> `100` so compiled bytecode differs from shipped `orig_maki`
        let edited = extracted.replace("func_1(127);", "func_1(100);");
        assert_ne!(edited, extracted);
        let summary2 = core.write_text(&m_path, &edited, true);
        assert!(
            summary2.build_error.is_none(),
            "Edited decompiled .m should compile cleanly: {:?}",
            summary2.build_error
        );

        let (mem, compiled) = core
            .project
            .build_runtime_files()
            .expect("build runtime files");
        let compiled_bin = compiled
            .get("scripts/eq.maki")
            .expect("edited .m must be compiled");
        assert_ne!(
            compiled_bin.as_slice(),
            orig_maki.as_slice(),
            "Compiled bytecode must differ from shipped .maki"
        );
        let runtime_bytes = walkit::files::SkinFiles::read(&mem, "scripts/eq.maki")
            .expect("runtime must have scripts/eq.maki");
        assert_eq!(
            &*runtime_bytes,
            compiled_bin.as_slice(),
            "Preview runtime must run newly compiled .maki, not stale shipped .maki"
        );

        // Exported archive must contain the exact same newly compiled bytecode
        let wal_bytes = core.export_archive().expect("export edited .wal");
        let reimported = SkinProject::import_wal("out.wal", &wal_bytes).expect("reimport");
        assert_eq!(
            reimported.files.get("scripts/eq.maki").map(Vec::as_slice),
            Some(compiled_bin.as_slice()),
            "Exported .wal must match live preview bytecode"
        );
    }

    #[test]
    fn overlapping_hit_ranking_prefers_smallest_interactive_zone() {
        let make_node = |obj_id: usize,
                         id: &str,
                         tag: &str,
                         rect: Rect,
                         ghost: bool,
                         alpha: i32,
                         children: Vec<InspectNode>| InspectNode {
            obj_id,
            id: id.into(),
            tag: tag.into(),
            class_name: tag.into(),
            rect,
            visible: true,
            alpha,
            ghost,
            attrs: Vec::new(),
            children,
        };

        // Simulates Winamp Modern: a small Play button rendered before a large full-bar overlay
        // (`player.bar.rightbottom`, both non-ghost and ghost variants) and an invisible hover glow.
        let play_btn = make_node(
            10,
            "Play",
            "button",
            Rect::new(40, 110, 28, 28),
            false,
            255,
            Vec::new(),
        );
        let pause_btn = make_node(
            11,
            "Pause",
            "button",
            Rect::new(64, 110, 28, 28),
            false,
            255,
            Vec::new(),
        );
        let large_overlay = make_node(
            12,
            "player.bar.rightbottom",
            "layer",
            Rect::new(0, 35, 354, 126),
            false,
            255,
            Vec::new(),
        );
        let ghost_glow = make_node(
            13,
            "play.glow",
            "layer",
            Rect::new(42, 112, 24, 24),
            true,
            255,
            Vec::new(),
        );
        let invisible_layer = make_node(
            14,
            "hidden.layer",
            "layer",
            Rect::new(44, 114, 16, 16),
            false,
            0,
            Vec::new(),
        );
        let root = make_node(
            1,
            "normal",
            "layout",
            Rect::new(0, 0, 354, 172),
            false,
            255,
            vec![
                play_btn,
                pause_btn,
                large_overlay,
                ghost_glow,
                invisible_layer,
            ],
        );

        // Click inside Play button (50, 120): Play beats huge overlay, ghost glow, and layout.
        // Invisible alpha=0 layer is excluded.
        let hits = hit_tree_candidates(&root, 50, 120);
        let ids: Vec<&str> = hits.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["Play", "player.bar.rightbottom", "play.glow", "normal"]
        );

        // Click in the 4px overlap between Play (40..68) and Pause (64..92) at x=65 (closer to Play's center 54 vs Pause's center 78)
        let overlap_left = hit_tree_candidates(&root, 65, 120);
        assert_eq!(overlap_left[0].id, "Play");
        assert_eq!(overlap_left[1].id, "Pause");

        // At x=67 (closer to Pause's center 78 vs Play's center 54), Pause wins
        let overlap_right = hit_tree_candidates(&root, 67, 120);
        assert_eq!(overlap_right[0].id, "Pause");
        assert_eq!(overlap_right[1].id, "Play");
    }

    #[test]
    fn classic_hit_test_all_returns_button_before_background() {
        let mut core = StudioCore::new();
        core.load_template("walkit_classic");
        let main_win = core
            .windows()
            .into_iter()
            .find(|w| w.is_main)
            .expect("classic main window");
        // Classic Play button sits around (45, 96) inside MAIN.BMP (275x116)
        let hits = core.hit_test_all(main_win.id, 45, 96);
        assert!(
            hits.len() >= 2,
            "Expected overlapping button + background hits, got {hits:?}"
        );
        let first_area = hits[0].rect.width * hits[0].rect.height;
        let last_area = hits.last().unwrap().rect.width * hits.last().unwrap().rect.height;
        assert!(
            first_area < last_area,
            "Smallest zone should come before larger background/layout: {hits:?}"
        );
        let top_insp = core
            .hit_test(main_win.id, 45, 96)
            .expect("hit_test should return top candidate");
        assert_eq!(top_insp.node.obj_id, hits[0].obj_id);
    }

    #[test]
    fn drawer_template_only_contains_its_own_button_sprites() {
        let mut core = StudioCore::new();
        core.load_template("starter_2x");
        let drawer = core.load_template("drawer_maki");
        let base_images: Vec<&str> = drawer
            .files
            .iter()
            .filter(|f| f.kind == "image" && !f.is_hi_dpi)
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(
            base_images,
            vec![
                "images/btn-down.png",
                "images/btn-hover.png",
                "images/btn-normal.png",
            ],
            "drawer_maki should not include unused starter sprites"
        );
        assert!(drawer.build_error.is_none());
    }

    #[test]
    fn maki_ref_resolution_and_syntax_completions_work() {
        let mut core = StudioCore::new();
        core.load_template("walkit_modern");

        // 1. Cmd+Click on "eq.max" inside decompiled `scripts/eq.maki` resolves to `<button id="eq.max">` in `skin.xml`
        let decompiled = core.decompile_script("scripts/eq.maki");
        let idx = decompiled
            .find("\"eq.max\"")
            .expect("eq.max in decompiled script")
            + 2;
        let ref_json = core.resolve_code_ref("scripts/eq.maki", &decompiled, idx);
        let parsed: serde_json::Value = serde_json::from_str(&ref_json).expect("valid json");
        assert_eq!(parsed["kind"], "xml_def");
        assert_eq!(parsed["targetFile"], "skin.xml");
        assert!(parsed["targetLine"].as_u64().unwrap_or(0) > 0);

        // 2. `#include "` autocompletes `lib/std.mi`
        let inc_src = "#include \"";
        let inc_json = core.complete_code("scripts/eq.m", inc_src, inc_src.len(), false);
        let inc_val: serde_json::Value = serde_json::from_str(&inc_json).expect("inc json");
        let inc_labels: Vec<&str> = inc_val["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["label"].as_str())
            .collect();
        assert!(
            inc_labels.contains(&"lib/std.mi"),
            "Expected lib/std.mi in #include completions, got {inc_labels:?}"
        );

        // 3. Typing `Glo` autocompletes `Global`
        let glo_src = "Glo";
        let glo_json = core.complete_code("scripts/eq.m", glo_src, glo_src.len(), false);
        let glo_val: serde_json::Value = serde_json::from_str(&glo_json).expect("glo json");
        let glo_labels: Vec<&str> = glo_val["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["label"].as_str())
            .collect();
        assert_eq!(glo_labels.first().copied(), Some("Global"));

        // 4. Typing `fu` inside a script with `Function func_1(Int i_2);` ranks `func_1` and `Function` first
        let fn_src = "Function func_1(Int i_2);\neq_max.onLeftClick() {\n  fu";
        let fn_json = core.complete_code("scripts/eq.m", fn_src, fn_src.len(), false);
        let fn_val: serde_json::Value = serde_json::from_str(&fn_json).expect("fn json");
        let fn_labels: Vec<&str> = fn_val["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["label"].as_str())
            .collect();
        assert_eq!(fn_labels.first().copied(), Some("func_1(Int i_2)"));
        assert!(fn_labels.contains(&"Function"));
    }

    #[test]
    fn list_and_assign_element_gamma_group_works() {
        let mut core = StudioCore::new();
        core.load_template("blank_modern");
        let assets = core.list_gamma_assets();
        let bg = assets
            .iter()
            .find(|a| a.tag == "bitmap" && a.id == "player.bg")
            .expect("player.bg bitmap");
        assert_eq!(bg.gamma_group, "Background");

        // Reassign player.bg -> Display
        let summary = core
            .set_element_gamma_group(&bg.file, bg.line, "Display")
            .expect("reassign gammagroup");
        assert!(summary.build_error.is_none());
        let updated = core.list_gamma_assets();
        let bg2 = updated
            .iter()
            .find(|a| a.tag == "bitmap" && a.id == "player.bg")
            .unwrap();
        assert_eq!(bg2.gamma_group, "Display");

        // Clear gammagroup -> unassigned
        core.set_element_gamma_group(&bg.file, bg.line, "")
            .expect("clear gammagroup");
        let cleared = core.list_gamma_assets();
        let bg3 = cleared
            .iter()
            .find(|a| a.tag == "bitmap" && a.id == "player.bg")
            .unwrap();
        assert_eq!(bg3.gamma_group, "");
    }
}
