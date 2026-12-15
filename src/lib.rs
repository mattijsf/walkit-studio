// SPDX-License-Identifier: GPL-3.0-or-later

//! `walkit-studio`: pure-Rust and WebAssembly core engine for inspecting, painting (`1x` and `@2x`),
//! scripting, debugging, and exporting Winamp Classic (`.wsz`) and Modern (`.wal`) skins.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::module_name_repetitions,
    clippy::needless_pass_by_value,
    clippy::struct_excessive_bools,
    clippy::too_many_lines
)]

pub mod completions;
pub mod context;
pub mod cursor_decode;
pub mod docs_db;
pub mod engine;
pub mod maki_compiler;
pub mod maki_decompiler;
pub mod project;
pub mod renderer;

pub use crate::engine::StudioCore;

#[cfg(target_arch = "wasm32")]
mod wasm_bridge {
    use wasm_bindgen::prelude::*;

    use crate::engine::{GammaGroupDto, StudioCore};

    fn to_json<T: serde::Serialize>(val: &T) -> String {
        serde_json::to_string(val).unwrap_or_else(|_| "null".into())
    }

    fn err_js(msg: String) -> JsValue {
        JsValue::from_str(&msg)
    }

    /// Stateful WebAssembly bridge to [`StudioCore`] consumed by the React `walkit-studio` frontend.
    #[wasm_bindgen]
    pub struct StudioEngine {
        core: StudioCore,
    }

    #[wasm_bindgen]
    impl StudioEngine {
        #[wasm_bindgen(constructor)]
        pub fn new() -> Self {
            Self {
                core: StudioCore::new(),
            }
        }

        pub fn templates_json() -> String {
            to_json(&StudioCore::templates())
        }

        pub fn docs_json() -> String {
            StudioCore::docs_json()
        }

        pub fn genex_slot_json(x: i32, y: i32) -> String {
            match StudioCore::genex_slot_at(x, y) {
                Some((index, name)) => {
                    to_json(&serde_json::json!({ "index": index, "name": name }))
                }
                None => "null".into(),
            }
        }

        pub fn summary_json(&self) -> String {
            to_json(&self.core.summary())
        }

        pub fn load_template(&mut self, id: &str) -> String {
            to_json(&self.core.load_template(id))
        }

        pub fn load_archive(&mut self, name: &str, bytes: &[u8]) -> Result<String, JsValue> {
            self.core
                .load_archive(name, bytes)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        pub fn set_project_name(&mut self, name: &str) {
            self.core.set_project_name(name);
        }

        pub fn export_archive(&self) -> Result<Vec<u8>, JsValue> {
            self.core.export_archive().map_err(err_js)
        }

        pub fn export_session_zip(&self) -> Result<Vec<u8>, JsValue> {
            self.core.export_session_zip().map_err(err_js)
        }

        pub fn rebuild(&mut self) -> String {
            to_json(&self.core.rebuild())
        }

        // File System
        pub fn read_text(&self, path: &str) -> Option<String> {
            self.core.read_text(path)
        }

        pub fn write_text(&mut self, path: &str, text: &str, rebuild: bool) -> String {
            to_json(&self.core.write_text(path, text, rebuild))
        }

        pub fn create_file(&mut self, path: &str) -> Result<String, JsValue> {
            self.core
                .create_file(path)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        pub fn write_bytes(&mut self, path: &str, bytes: &[u8], rebuild: bool) -> String {
            to_json(&self.core.write_bytes(path, bytes, rebuild))
        }

        pub fn rename_file(&mut self, old_path: &str, new_path: &str) -> Result<String, JsValue> {
            self.core
                .rename_file(old_path, new_path)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        pub fn delete_file(&mut self, path: &str, include_hi_dpi: bool) -> String {
            to_json(&self.core.delete_file(path, include_hi_dpi))
        }

        pub fn remove_hi_dpi(&mut self, base_1x: &str) -> String {
            to_json(&self.core.remove_hi_dpi(base_1x))
        }

        pub fn undo_project(&mut self) -> Result<String, JsValue> {
            self.core
                .undo_project()
                .map(|r| to_json(&r))
                .map_err(err_js)
        }

        pub fn redo_project(&mut self) -> Result<String, JsValue> {
            self.core
                .redo_project()
                .map(|r| to_json(&r))
                .map_err(err_js)
        }

        pub fn search_text_json(&self, needle: &str) -> String {
            to_json(&self.core.search_text(needle))
        }

        pub fn find_xml_id_json(&self, xml_id: &str) -> String {
            match self.core.find_xml_id(xml_id) {
                Some((path, line)) => to_json(&serde_json::json!({ "path": path, "line": line })),
                None => "null".into(),
            }
        }

        // Images / Pixel Studio
        pub fn decode_image_info_json(&self, path: &str) -> Result<String, JsValue> {
            self.core
                .decode_image_rgba(path)
                .map(|(info, _)| to_json(&info))
                .map_err(err_js)
        }

        /// Returns `[width_u32_le, height_u32_le, ...rgba_pixels]`.
        pub fn decode_image_pixels(&self, path: &str) -> Result<Vec<u8>, JsValue> {
            let (info, rgba) = self.core.decode_image_rgba(path).map_err(err_js)?;
            let mut out = Vec::with_capacity(8 + rgba.len());
            out.extend_from_slice(&info.width.to_le_bytes());
            out.extend_from_slice(&info.height.to_le_bytes());
            out.extend_from_slice(&rgba);
            Ok(out)
        }

        pub fn commit_image_rgba(
            &mut self,
            path: &str,
            width: u32,
            height: u32,
            rgba: &[u8],
            live_preview_only: bool,
        ) -> Result<(), JsValue> {
            self.core
                .commit_image_rgba(path, width, height, rgba, live_preview_only)
                .map_err(err_js)
        }

        pub fn generate_2x_from_1x(&mut self, base_1x: &str) -> Result<String, JsValue> {
            self.core
                .generate_2x_from_1x(base_1x)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        pub fn sync_1x_from_2x(&mut self, base_1x: &str) -> Result<String, JsValue> {
            self.core
                .sync_1x_from_2x(base_1x)
                .map(|s| to_json(&s))
                .map_err(err_js)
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
        ) -> Result<String, JsValue> {
            self.core
                .generate_region_from_rgba(
                    path,
                    width,
                    height,
                    rgba,
                    key_r,
                    key_g,
                    key_b,
                    tolerance,
                    apply_to_project,
                )
                .map(|r| to_json(&r))
                .map_err(err_js)
        }

        pub fn generate_9slice_json(
            &mut self,
            bitmap_file: &str,
            id_prefix: &str,
            w_1x: i32,
            h_1x: i32,
            border: i32,
        ) -> Result<String, JsValue> {
            self.core
                .generate_9slice(bitmap_file, id_prefix, w_1x, h_1x, border)
                .map(|r| to_json(&r))
                .map_err(err_js)
        }

        pub fn upsert_bitmap_xml(
            &mut self,
            id: &str,
            file: &str,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
        ) -> Result<String, JsValue> {
            self.core
                .upsert_bitmap_xml(id, file, x, y, w, h)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        // Cursors
        pub fn decode_cursor_info_json(&self, path: &str) -> Result<String, JsValue> {
            self.core
                .decode_cursor_info(path)
                .map(|info| to_json(&info))
                .map_err(err_js)
        }

        pub fn decode_cursor_frame_rgba(&self, path: &str, frame_index: usize) -> Option<Vec<u8>> {
            self.core.decode_cursor_frame_rgba(path, frame_index)
        }

        pub fn assign_cursor_slot(
            &mut self,
            source_path: &str,
            target_slot: &str,
        ) -> Result<String, JsValue> {
            self.core
                .assign_cursor_slot(source_path, target_slot)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        // Live Runtime, Windows & Rendering
        pub fn tick(&mut self, dt_ms: f64) -> bool {
            self.core.tick(dt_ms)
        }

        pub fn windows_json(&self) -> String {
            to_json(&self.core.windows())
        }

        /// Returns `[width_u32_le, height_u32_le, ...rgba_pixels]` for zero-overhead canvas blit.
        pub fn render_window_frame(&mut self, window_id: usize, scale: i32) -> Option<Vec<u8>> {
            let (w, h, rgba) = self.core.render_window_rgba(window_id, scale)?;
            let mut out = Vec::with_capacity(8 + rgba.len());
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&h.to_le_bytes());
            out.extend_from_slice(&rgba);
            Some(out)
        }

        /// Renders only the first `max_cmds` draw commands for frame-by-frame Paint Replay debugging.
        pub fn render_window_frame_up_to(
            &mut self,
            window_id: usize,
            scale: i32,
            max_cmds: usize,
        ) -> Option<Vec<u8>> {
            let (w, h, rgba) =
                self.core
                    .render_window_rgba_up_to(window_id, scale, Some(max_cmds))?;
            let mut out = Vec::with_capacity(8 + rgba.len());
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&h.to_le_bytes());
            out.extend_from_slice(&rgba);
            Some(out)
        }

        pub fn pointer_down(&mut self, window_id: usize, x: i32, y: i32) -> bool {
            self.core.pointer_down(window_id, x, y)
        }

        pub fn pointer_move(&mut self, window_id: usize, x: i32, y: i32) -> bool {
            self.core.pointer_move(window_id, x, y)
        }

        pub fn pointer_up(&mut self, window_id: usize, x: i32, y: i32) -> bool {
            self.core.pointer_up(window_id, x, y)
        }

        pub fn pointer_hover(&mut self, window_id: usize, x: i32, y: i32) -> bool {
            self.core.pointer_hover(window_id, x, y)
        }

        pub fn double_tap(&mut self, window_id: usize, x: i32, y: i32) -> bool {
            self.core.double_tap(window_id, x, y)
        }

        pub fn open_window(&mut self, container_id: &str) -> String {
            to_json(&self.core.open_window(container_id))
        }

        pub fn close_window(&mut self, container_id: &str) -> String {
            to_json(&self.core.close_window(container_id))
        }

        pub fn set_window_layout(&mut self, window_id: usize, layout_id: &str) -> String {
            to_json(&self.core.set_window_layout(window_id, layout_id))
        }

        pub fn select_color_theme(&mut self, theme_name: &str) -> String {
            to_json(&self.core.select_color_theme(theme_name))
        }

        pub fn set_app_active(&mut self, active: bool) {
            self.core.set_app_active(active);
        }

        // Player Simulator
        pub fn player_state_json(&self) -> String {
            to_json(&self.core.player_state())
        }

        pub fn update_player_state(
            &mut self,
            status: Option<String>,
            volume: Option<i32>,
            pan: Option<i32>,
            shuffle: Option<bool>,
            repeat: Option<bool>,
            eq_enabled: Option<bool>,
            track_index: Option<usize>,
            position_ms: Option<f64>,
            track_title: Option<String>,
        ) -> String {
            to_json(&self.core.update_player_state(
                status.as_deref(),
                volume,
                pan,
                shuffle,
                repeat,
                eq_enabled,
                track_index,
                position_ms,
                track_title.as_deref(),
            ))
        }

        // Hierarchy & Inspection
        pub fn window_tree_json(&self, window_id: usize) -> String {
            to_json(&self.core.window_tree(window_id))
        }

        pub fn hit_test_json(&mut self, window_id: usize, x: i32, y: i32) -> String {
            to_json(&self.core.hit_test(window_id, x, y))
        }

        pub fn hit_test_all_json(&mut self, window_id: usize, x: i32, y: i32) -> String {
            to_json(&self.core.hit_test_all(window_id, x, y))
        }

        pub fn inspect_object_json(&self, window_id: usize, obj_id: usize) -> String {
            to_json(&self.core.inspect_object(window_id, obj_id))
        }

        pub fn inspect_set_param(&mut self, obj_id: usize, key: &str, value: &str) -> bool {
            self.core.inspect_set_param(obj_id, key, value)
        }

        // Color Themes (<gammaset>)
        pub fn list_gamma_sets_json(&self) -> String {
            to_json(&self.core.list_gamma_sets())
        }

        pub fn gamma_group_usage_json(&self) -> String {
            to_json(&self.core.gamma_group_usage())
        }

        pub fn list_gamma_assets_json(&self) -> String {
            to_json(&self.core.list_gamma_assets())
        }

        pub fn set_element_gamma_group(
            &mut self,
            xml_file: &str,
            line: usize,
            group_id: &str,
        ) -> Result<String, JsValue> {
            self.core
                .set_element_gamma_group(xml_file, line, group_id)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        pub fn preview_gamma_set(&mut self, groups_json: &str) -> Result<(), JsValue> {
            let groups: Vec<GammaGroupDto> = serde_json::from_str(groups_json)
                .map_err(|e| err_js(format!("Invalid gamma groups JSON: {e}")))?;
            self.core.preview_gamma_set(&groups).map_err(err_js)
        }

        pub fn clear_gamma_preview(&mut self) -> String {
            to_json(&self.core.clear_gamma_preview())
        }

        pub fn assign_default_gamma_group(&mut self, group_id: &str) -> String {
            let (count, summary) = self.core.assign_default_gamma_group(group_id);
            to_json(&serde_json::json!({ "count": count, "summary": summary }))
        }

        pub fn upsert_gamma_set(
            &mut self,
            theme_id: &str,
            groups_json: &str,
        ) -> Result<String, JsValue> {
            let groups: Vec<GammaGroupDto> = serde_json::from_str(groups_json)
                .map_err(|e| err_js(format!("Invalid gamma groups JSON: {e}")))?;
            self.core
                .upsert_gamma_set(theme_id, &groups)
                .map(|s| to_json(&s))
                .map_err(err_js)
        }

        // CodeMirror IntelliSense
        pub fn complete_code(
            &mut self,
            path: &str,
            text: &str,
            cursor_utf16: usize,
            explicit: bool,
        ) -> String {
            self.core.complete_code(path, text, cursor_utf16, explicit)
        }

        pub fn hover_code(&mut self, path: &str, text: &str, cursor_utf16: usize) -> String {
            self.core.hover_code(path, text, cursor_utf16)
        }

        pub fn resolve_code_ref(&mut self, path: &str, text: &str, cursor_utf16: usize) -> String {
            self.core.resolve_code_ref(path, text, cursor_utf16)
        }

        // Debug & Draw List
        pub fn scripts_json(&self) -> String {
            to_json(&self.core.scripts())
        }

        pub fn disassemble_script(&self, path: &str) -> String {
            self.core.disassemble_script(path)
        }

        pub fn decompile_script(&self, path: &str) -> String {
            self.core.decompile_script(path)
        }

        pub fn extract_maki_source(&mut self, maki_path: &str) -> Result<String, JsValue> {
            self.core
                .extract_maki_source(maki_path)
                .map(|(target, summary)| {
                    to_json(&serde_json::json!({ "path": target, "summary": summary }))
                })
                .map_err(err_js)
        }

        pub fn draw_list_json(&mut self, window_id: usize) -> String {
            to_json(&self.core.draw_list(window_id))
        }

        pub fn console_logs_json(&self) -> String {
            to_json(&self.core.console_logs())
        }

        pub fn clear_console_logs(&self) {
            self.core.clear_console_logs();
        }
    }

    impl Default for StudioEngine {
        fn default() -> Self {
            Self::new()
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use wasm_bridge::StudioEngine;
