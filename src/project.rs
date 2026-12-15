// SPDX-License-Identifier: GPL-3.0-or-later

//! Multi-file `.wal` project model, starter templates, ZIP import/export,
//! seamless `@2x` / `1×` density asset helpers, and skin validator.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Cursor, Read, Write};

use image::ImageFormat;
use walkit::draw::{BitmapDef, Rect as WkRect};
use walkit::files::MemoryFiles;
use walkit::runtime::inspect::InspectNode;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::maki_compiler::compile_maki;

const WALKIT_MODERN_WAL: &[u8] = include_bytes!("../assets/skins/walkit-modern.wal");
const WALKIT_CLASSIC_WSZ: &[u8] = include_bytes!("../assets/skins/walkit-classic.wsz");

/// One diagnostic produced by `validate_project`.
#[derive(Debug, Clone)]
pub struct ValidationIssue {
    pub severity: &'static str, // "error" | "warn" | "ok"
    pub file: String,
    pub line: Option<usize>,
    pub message: String,
}

/// Multi-file skin project in memory.
#[derive(Debug, Clone)]
pub struct SkinProject {
    pub name: String,
    pub files: BTreeMap<String, Vec<u8>>,
    /// Lowercase paths of `.m` source scripts authored or modified by the user in Studio.
    /// Only these (or `.m` files with no companion `.maki`) override precompiled `.maki` files.
    pub edited_sources: BTreeSet<String>,
}

impl SkinProject {
    /// Marks a `.m` script path as user-edited so its compiled bytecode overrides any shipped `.maki`.
    pub fn mark_source_edited(&mut self, path: &str) {
        if path.to_ascii_lowercase().ends_with(".m") {
            self.edited_sources.insert(path.to_ascii_lowercase());
        }
    }

    fn has_companion_maki(&self, m_path: &str) -> bool {
        let maki_lc = format!("{}.maki", &m_path[..m_path.len() - 2]).to_ascii_lowercase();
        self.files.keys().any(|k| k.to_ascii_lowercase() == maki_lc)
    }

    fn should_compile_m_source(&self, m_path: &str) -> bool {
        self.edited_sources.contains(&m_path.to_ascii_lowercase())
            || !self.has_companion_maki(m_path)
    }
    /// True when the project is a Winamp Classic `.wsz` skin (`main.bmp` without `skin.xml`).
    pub fn is_classic(&self) -> bool {
        let has_xml = self
            .files
            .keys()
            .any(|k| k.eq_ignore_ascii_case("skin.xml"));
        let has_main_bmp = self
            .files
            .keys()
            .any(|k| k.eq_ignore_ascii_case("main.bmp"));
        !has_xml && has_main_bmp
    }

    /// Suggested export archive filename (`.wsz` for Classic, `.wal` for Modern).
    pub fn export_filename(&self) -> String {
        let ext = if self.is_classic() { ".wsz" } else { ".wal" };
        let lc = self.name.to_ascii_lowercase();
        if lc.ends_with(".wal") || lc.ends_with(".wsz") {
            let stem = &self.name[..self.name.len() - 4];
            format!("{stem}{ext}")
        } else {
            format!("{}{ext}", self.name)
        }
    }

    /// Builds `MemoryFiles` ready for `walkit::SkinRuntime`, compiling user-edited `.m` scripts
    /// (and standalone `.m` scripts without a companion `.maki`) so preview matches export.
    pub fn build_runtime_files(&self) -> Result<(MemoryFiles, BTreeMap<String, Vec<u8>>), String> {
        let mut compiled_scripts = BTreeMap::new();
        let mut mem = MemoryFiles::new();
        // Pass 1: load all non-.m files (including shipped precompiled .maki files).
        for (path, bytes) in &self.files {
            if !path.to_ascii_lowercase().ends_with(".m") {
                mem.insert(path, bytes.clone());
            }
        }
        // Pass 2: compile authoritative .m scripts AFTER non-.m files so compiled bytecode
        // reliably overrides any stale companion .maki in the runtime preview.
        for (path, bytes) in &self.files {
            if !path.to_ascii_lowercase().ends_with(".m") {
                continue;
            }
            if !self.should_compile_m_source(path) {
                continue;
            }
            let src =
                std::str::from_utf8(bytes).map_err(|e| format!("{path}: invalid UTF-8 ({e})"))?;
            let bin = compile_maki(src).map_err(|e| format!("{path}: {e}"))?;
            let maki_path = format!("{}.maki", &path[..path.len() - 2]);
            compiled_scripts.insert(maki_path.clone(), bin.clone());
            mem.insert(&maki_path, bin);
        }
        Ok((mem, compiled_scripts))
    }

    /// Exports a Winamp 5-compatible `.wal` archive (with compiled `.maki` bytecode and guaranteed `1×` fallbacks).
    pub fn export_wal(&self) -> Result<Vec<u8>, String> {
        let mut out_files = self.files.clone();
        // Compile authoritative .m scripts -> .maki (matching build_runtime_files exactly)
        let m_paths: Vec<String> = out_files
            .keys()
            .filter(|k| k.to_ascii_lowercase().ends_with(".m"))
            .cloned()
            .collect();
        for mp in m_paths {
            if !self.should_compile_m_source(&mp) {
                continue;
            }
            let bytes = out_files.get(&mp).unwrap();
            let src =
                std::str::from_utf8(bytes).map_err(|e| format!("{mp}: invalid UTF-8 ({e})"))?;
            let bin = compile_maki(src).map_err(|e| format!("{mp}: {e}"))?;
            let maki_path = format!("{}.maki", &mp[..mp.len() - 2]);
            // Replace any case-variant companion .maki key in-place
            let existing_key = out_files
                .keys()
                .find(|k| k.eq_ignore_ascii_case(&maki_path))
                .cloned();
            if let Some(old_k) = existing_key {
                out_files.insert(old_k, bin);
            } else {
                out_files.insert(maki_path, bin);
            }
        }

        // Guarantee every @2x image has a 1x fallback so Winamp 5 never misses a bitmap
        let hi_paths: Vec<String> = out_files
            .keys()
            .filter(|k| is_hi_dpi_path(k) && is_image_path(k))
            .cloned()
            .collect();
        for hp in hi_paths {
            if let Some(base) = base_1x_path(&hp) {
                if !out_files.contains_key(&base) {
                    if let Some(bytes) = out_files.get(&hp) {
                        if let Ok(img) = image::load_from_memory(bytes) {
                            let rgba = img.to_rgba8();
                            let (w1, h1, data1) =
                                downsample_2x_to_1x(rgba.width(), rgba.height(), rgba.as_raw());
                            if let Ok(enc1) = encode_image_for_path(&base, w1, h1, &data1) {
                                out_files.insert(base, enc1);
                            }
                        }
                    }
                }
            }
        }

        let mut buf = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (path, bytes) in &out_files {
            if path.to_ascii_lowercase().ends_with(".m") {
                continue; // keep archive tidy; .maki is included
            }
            zip.start_file(path, opts)
                .map_err(|e| format!("zip start {path}: {e}"))?;
            zip.write_all(bytes)
                .map_err(|e| format!("zip write {path}: {e}"))?;
        }
        zip.finish().map_err(|e| format!("zip finish: {e}"))?;
        Ok(buf.into_inner())
    }

    /// Exports a lossless project snapshot ZIP containing every file verbatim (including `.m`
    /// source scripts and uncompiled text files) for cross-session persistence.
    pub fn export_session_zip(&self) -> Result<Vec<u8>, String> {
        let mut buf = Cursor::new(Vec::new());
        let mut zip = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut snapshot = self.files.clone();
        // Persist compiled bytecode for user-edited .m files so reloading a session preserves them
        for mp_lc in &self.edited_sources {
            if let Some((actual_m, bytes)) = self
                .files
                .iter()
                .find(|(k, _)| k.to_ascii_lowercase() == *mp_lc)
            {
                if let Ok(src) = std::str::from_utf8(bytes) {
                    if let Ok(bin) = compile_maki(src) {
                        let maki_path = format!("{}.maki", &actual_m[..actual_m.len() - 2]);
                        let existing_key = snapshot
                            .keys()
                            .find(|k| k.eq_ignore_ascii_case(&maki_path))
                            .cloned();
                        if let Some(old_k) = existing_key {
                            snapshot.insert(old_k, bin);
                        } else {
                            snapshot.insert(maki_path, bin);
                        }
                    }
                }
            }
        }
        for (path, bytes) in &snapshot {
            zip.start_file(path, opts)
                .map_err(|e| format!("session zip start {path}: {e}"))?;
            zip.write_all(bytes)
                .map_err(|e| format!("session zip write {path}: {e}"))?;
        }
        zip.finish()
            .map_err(|e| format!("session zip finish: {e}"))?;
        Ok(buf.into_inner())
    }

    /// Renames a file inside the project (and its paired `@2x` asset if renaming a 1× image).
    pub fn rename_file(&mut self, old_path: &str, new_path: &str) -> Result<(), String> {
        let new_clean = new_path
            .trim()
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_string();
        if new_clean.is_empty() {
            return Err("New filename cannot be empty".into());
        }
        if new_clean == old_path {
            return Ok(());
        }
        if self.files.contains_key(&new_clean) {
            return Err(format!("'{new_clean}' already exists"));
        }
        let Some(bytes) = self.files.remove(old_path) else {
            return Err(format!("'{old_path}' not found"));
        };
        self.files.insert(new_clean.clone(), bytes);

        // If renaming a 1× image that has a matching @2x twin, rename the @2x file too
        if is_image_path(old_path) && !is_hi_dpi_path(old_path) {
            if let (Some(old_hi), Some(new_hi)) = (hi_dpi_path(old_path), hi_dpi_path(&new_clean)) {
                if let Some(hi_bytes) = self.files.remove(&old_hi) {
                    self.files.insert(new_hi, hi_bytes);
                }
            }
        }
        Ok(())
    }

    /// Deletes a file (and optionally its `@2x` twin if `include_hi_dpi` is true).
    pub fn delete_file(&mut self, path: &str, include_hi_dpi: bool) -> bool {
        let removed = self.files.remove(path).is_some();
        if include_hi_dpi && is_image_path(path) && !is_hi_dpi_path(path) {
            if let Some(hi) = hi_dpi_path(path) {
                self.files.remove(&hi);
            }
        }
        removed
    }

    /// Removes the `@2x` counterpart of `base_1x`, returning its path & bytes for undo.
    pub fn remove_hi_dpi(&mut self, base_1x: &str) -> Option<(String, Vec<u8>)> {
        let hi = hi_dpi_path(base_1x)?;
        let bytes = self.files.remove(&hi)?;
        Some((hi, bytes))
    }

    /// Lists all cursor files (`.cur` / `.ani`) in the project.
    pub fn cursor_files(&self) -> Vec<String> {
        self.files
            .keys()
            .filter(|k| is_cursor_path(k))
            .cloned()
            .collect()
    }

    /// Imports an existing `.wal`, `.wsz`, or `.zip` skin archive.
    pub fn import_wal(name: &str, bytes: &[u8]) -> Result<Self, String> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| format!("Not a valid .wal/.wsz/.zip archive: {e}"))?;
        let mut raw = BTreeMap::new();
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
            if file.is_dir() {
                continue;
            }
            let p = file
                .name()
                .replace('\\', "/")
                .trim_start_matches('/')
                .to_string();
            if p.is_empty() || p.starts_with("__MACOSX/") {
                continue;
            }
            let mut data = Vec::new();
            file.read_to_end(&mut data).map_err(|e| e.to_string())?;
            raw.insert(p, data);
        }

        // Strip common outer folder if skin.xml or main.bmp sits one level deep
        let prefix = raw
            .keys()
            .find(|k| k.eq_ignore_ascii_case("skin.xml") || k.eq_ignore_ascii_case("main.bmp"))
            .map(|_| String::new())
            .or_else(|| {
                raw.keys()
                    .find(|k| k.to_ascii_lowercase().ends_with("/skin.xml"))
                    .map(|k| k[..k.len() - "skin.xml".len()].to_string())
            })
            .or_else(|| {
                raw.keys()
                    .find(|k| k.to_ascii_lowercase().ends_with("/main.bmp"))
                    .map(|k| k[..k.len() - "main.bmp".len()].to_string())
            })
            .unwrap_or_default();

        let files = if prefix.is_empty() {
            raw
        } else {
            raw.into_iter()
                .filter_map(|(k, v)| k.strip_prefix(&prefix).map(|rest| (rest.to_string(), v)))
                .collect()
        };

        Ok(Self {
            name: name.to_string(),
            files,
            edited_sources: BTreeSet::new(),
        })
    }

    /// Updates an existing `<bitmap id="...">` tag's `x`, `y`, `w`, `h` attributes in-place across
    /// project XML files, or inserts a new `<bitmap ... />` before `</elements>` if none matches.
    pub fn upsert_bitmap_xml(
        &mut self,
        id: &str,
        file: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> Result<String, String> {
        let needle = format!("id=\"{}\"", id.to_ascii_lowercase());
        let xml_paths: Vec<String> = self
            .files
            .keys()
            .filter(|k| k.to_ascii_lowercase().ends_with(".xml"))
            .cloned()
            .collect();

        // 1. Try updating an existing <bitmap ... id="<id>" ... /> tag in place
        for path in &xml_paths {
            let Some(bytes) = self.files.get(path) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            let mut changed = false;
            let mut out_lines = Vec::new();
            for line in text.lines() {
                let lc = line.to_ascii_lowercase();
                if !changed && lc.contains("<bitmap") && lc.contains(&needle) {
                    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                    // Preserve gammagroup if present
                    let gamma_extra = extract_xml_attr(line, "gammagroup")
                        .map(|g| format!(" gammagroup=\"{g}\""))
                        .unwrap_or_default();
                    out_lines.push(format!(
                        "{indent}<bitmap id=\"{id}\" file=\"{file}\" x=\"{x}\" y=\"{y}\" w=\"{w}\" h=\"{h}\"{gamma_extra} />"
                    ));
                    changed = true;
                } else {
                    out_lines.push(line.to_string());
                }
            }
            if changed {
                let mut joined = out_lines.join("\n");
                if text.ends_with('\n') {
                    joined.push('\n');
                }
                self.files.insert(path.clone(), joined.into_bytes());
                return Ok(format!("Updated <bitmap id=\"{id}\"> in {path}"));
            }
        }

        // 2. Otherwise insert a new <bitmap> right before the first </elements>
        for path in &xml_paths {
            let Some(bytes) = self.files.get(path) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            if let Some(pos) = text.to_ascii_lowercase().find("</elements>") {
                let snippet = format!(
                    "    <bitmap id=\"{id}\" file=\"{file}\" x=\"{x}\" y=\"{y}\" w=\"{w}\" h=\"{h}\" />\n"
                );
                let mut updated = String::with_capacity(text.len() + snippet.len());
                updated.push_str(&text[..pos]);
                updated.push_str(&snippet);
                updated.push_str(&text[pos..]);
                self.files.insert(path.clone(), updated.into_bytes());
                return Ok(format!("Inserted <bitmap id=\"{id}\"> into {path}"));
            }
        }

        Err("No <elements> block found in project XML files.".into())
    }

    /// Searches all text files (`*.xml`, `*.m`) for `needle` (case-insensitive) and returns `(file, line_1based, preview)`.
    pub fn search_text(&self, needle: &str) -> Vec<(String, usize, String)> {
        if needle.is_empty() {
            return Vec::new();
        }
        let q = needle.to_ascii_lowercase();
        let mut hits = Vec::new();
        for (path, bytes) in &self.files {
            if !is_text_path(path) {
                continue;
            }
            if let Ok(text) = std::str::from_utf8(bytes) {
                for (i, line) in text.lines().enumerate() {
                    if line.to_ascii_lowercase().contains(&q) {
                        hits.push((path.clone(), i + 1, line.trim().to_string()));
                        if hits.len() >= 100 {
                            return hits;
                        }
                    }
                }
            }
        }
        hits
    }

    /// Finds the first XML definition matching `id="..."` (case-insensitive).
    pub fn find_xml_id(&self, xml_id: &str) -> Option<(String, usize)> {
        let q = format!("id=\"{}\"", xml_id.to_ascii_lowercase());
        for (path, bytes) in &self.files {
            if !path.to_ascii_lowercase().ends_with(".xml") {
                continue;
            }
            if let Ok(text) = std::str::from_utf8(bytes) {
                for (i, line) in text.lines().enumerate() {
                    if line.to_ascii_lowercase().contains(&q) {
                        return Some((path.clone(), i + 1));
                    }
                }
            }
        }
        None
    }

    /// Returns unique logical 1× image paths paired with whether `1×` and `@2x` exist.
    pub fn image_asset_pairs(&self) -> Vec<(String, bool, bool)> {
        let mut map: BTreeMap<String, (bool, bool)> = BTreeMap::new();
        for path in self.files.keys() {
            if !is_image_path(path) {
                continue;
            }
            if let Some(base) = base_1x_path(path) {
                map.entry(base).or_insert((false, false)).1 = true;
            } else {
                map.entry(path.clone()).or_insert((false, false)).0 = true;
            }
        }
        map.into_iter().map(|(k, (a, b))| (k, a, b)).collect()
    }

    /// Validates the project for common skinning (`.wal` or `.wsz`) & high-density pitfalls.
    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();
        let classic = self.is_classic();

        if classic {
            // Check main.bmp dimensions (standard Classic main window is 275×116)
            if let Some((_, bytes)) = self
                .files
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("main.bmp"))
            {
                if let Ok(img) = image::load_from_memory(bytes) {
                    if img.width() != 275 || img.height() != 116 {
                        issues.push(ValidationIssue {
                            severity: "warn",
                            file: "main.bmp".into(),
                            line: None,
                            message: format!(
                                "Classic main.bmp is {}×{} (Winamp standard is 275×116).",
                                img.width(),
                                img.height()
                            ),
                        });
                    }
                }
            }
            // Check core classic sheets
            for sheet in [
                "cbuttons.bmp",
                "titlebar.bmp",
                "posbar.bmp",
                "volume.bmp",
                "shufrep.bmp",
                "text.bmp",
                "playpaus.bmp",
                "monoster.bmp",
                "eqmain.bmp",
                "pledit.bmp",
            ] {
                if !self.files.keys().any(|k| k.eq_ignore_ascii_case(sheet)) {
                    issues.push(ValidationIssue {
                        severity: "warn",
                        file: sheet.into(),
                        line: None,
                        message: format!("Optional classic sheet '{sheet}' is missing (Winamp falls back to base skin)."),
                    });
                }
            }
            if let Some((path, bytes)) = self
                .files
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("viscolor.txt"))
            {
                if let Ok(txt) = std::str::from_utf8(bytes) {
                    let color_lines = txt.lines().filter(|l| l.split(',').count() >= 3).count();
                    if color_lines < 24 {
                        issues.push(ValidationIssue {
                            severity: "warn",
                            file: path.clone(),
                            line: None,
                            message: format!("viscolor.txt defines {color_lines} RGB entries (Winamp expects 24 rows)."),
                        });
                    }
                }
            }
        } else if !self
            .files
            .keys()
            .any(|k| k.eq_ignore_ascii_case("skin.xml"))
        {
            issues.push(ValidationIssue {
                severity: "error",
                file: "skin.xml".into(),
                line: None,
                message: "Missing skin.xml (for Modern .wal) or main.bmp (for Classic .wsz) at archive root.".into(),
            });
        }

        // Case-collision check
        let mut lower_seen: HashMap<String, String> = HashMap::new();
        for path in self.files.keys() {
            let lc = path.to_ascii_lowercase();
            if let Some(prev) = lower_seen.insert(lc, path.clone()) {
                issues.push(ValidationIssue {
                    severity: "warn",
                    file: path.clone(),
                    line: None,
                    message: format!("Case collision with '{prev}' (breaks on Windows/Winamp 5)."),
                });
            }
        }

        // Density @2x checks: fallback existence, exact 2:1 dimensions, and visual parity
        for (base, has_1x, has_2x) in self.image_asset_pairs() {
            if has_2x && !has_1x {
                issues.push(ValidationIssue {
                    severity: "error",
                    file: base.clone(),
                    line: None,
                    message: format!("Missing 1× fallback '{base}' for @2x asset (required for Winamp 5 & 1× screens)."),
                });
            } else if has_1x && has_2x {
                if let (Some(b1), Some(hi)) = (self.files.get(&base), hi_dpi_path(&base)) {
                    if let Some(b2) = self.files.get(&hi) {
                        if let (Ok(i1), Ok(i2)) =
                            (image::load_from_memory(b1), image::load_from_memory(b2))
                        {
                            let (w1, h1) = (i1.width(), i1.height());
                            let (w2, h2) = (i2.width(), i2.height());
                            if w2 != w1 * 2 || h2 != h1 * 2 {
                                issues.push(ValidationIssue {
                                    severity: "warn",
                                    file: hi,
                                    line: None,
                                    message: format!(
                                        "@2x size is {w2}×{h2} but 1× is {w1}×{h1} (expected {}×{}).",
                                        w1 * 2, h1 * 2
                                    ),
                                });
                            } else if w1 > 0 && h1 > 0 {
                                let (diff_ratio, mean_diff) =
                                    compare_1x_vs_2x(&i1.to_rgba8(), &i2.to_rgba8());
                                if mean_diff > 14.0 || diff_ratio > 0.15 {
                                    issues.push(ValidationIssue {
                                        severity: "warn",
                                        file: base.clone(),
                                        line: None,
                                        message: format!(
                                            "1× fallback deviates noticeably from @2x ({:.0}% of pixels differ, avg delta {:.1}) - verify alignment or re-sync 1× in Paint.",
                                            diff_ratio * 100.0,
                                            mean_diff
                                        ),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        // Modern XML & MAKI cross-reference validation (missing files, unknown bitmap/color/font IDs, unclosed quotes, findObject refs)
        if !classic {
            self.validate_modern_references(&mut issues);
        }

        if issues.is_empty() {
            issues.push(ValidationIssue {
                severity: "ok",
                file: if classic {
                    "main.bmp".into()
                } else {
                    "skin.xml".into()
                },
                line: None,
                message: if classic {
                    "Valid Winamp Classic (.wsz) skin - all core sheets present.".into()
                } else {
                    "No broken references, XML errors, or @2x density issues detected.".into()
                },
            });
        }
        issues
    }

    fn validate_modern_references(&self, issues: &mut Vec<ValidationIssue>) {
        use std::collections::HashSet;
        let ctx = crate::context::ProjectContext::build(self, None, None);

        let file_set: HashSet<String> = self
            .files
            .keys()
            .map(|k| k.replace('\\', "/").to_ascii_lowercase())
            .collect();
        let file_basenames: HashSet<String> = file_set
            .iter()
            .filter_map(|p| p.rsplit('/').next().map(str::to_string))
            .collect();

        let mut bitmap_ids: HashSet<String> = ctx
            .bitmaps
            .iter()
            .map(|b| b.id.to_ascii_lowercase())
            .collect();
        let color_ids: HashSet<String> = ctx
            .colors
            .iter()
            .map(|c| c.id.to_ascii_lowercase())
            .collect();
        let font_ids: HashSet<String> = ctx
            .fonts
            .iter()
            .map(|f| f.id.to_ascii_lowercase())
            .collect();
        let object_ids: HashSet<String> = ctx
            .objects
            .iter()
            .map(|o| o.id.to_ascii_lowercase())
            .collect();

        // Collect <elementalias id="..."> as valid bitmap/element IDs too
        for (path, bytes) in &self.files {
            if !path.to_ascii_lowercase().ends_with(".xml") {
                continue;
            }
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            for (_, tag, attrs) in scan_xml_tags(text) {
                if tag.eq_ignore_ascii_case("elementalias")
                    || tag.eq_ignore_ascii_case("bitmapfont")
                {
                    if let Some((_, id)) = attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case("id"))
                    {
                        bitmap_ids.insert(id.to_ascii_lowercase());
                    }
                }
            }
        }

        let is_builtin_id = |id_lc: &str| {
            id_lc.is_empty()
                || id_lc.starts_with("wasabi.")
                || id_lc.starts_with("studio.")
                || id_lc.starts_with("pledit.")
                || id_lc.starts_with("player.")
                || id_lc.starts_with("$")
                || id_lc == "none"
        };

        let is_system_font = |f_lc: &str| {
            matches!(
                f_lc,
                "arial"
                    | "tahoma"
                    | "verdana"
                    | "segoe ui"
                    | "ms sans serif"
                    | "courier new"
                    | "times new roman"
                    | "liberation sans"
                    | "dejavu sans"
                    | "helvetica"
                    | "sans-serif"
            )
        };

        let has_project_file = |raw: &str, base_dir: &str, is_script: bool| -> bool {
            let norm = raw
                .trim()
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_ascii_lowercase();
            let norm = norm.strip_prefix("@defaultskinpath@").unwrap_or(&norm);
            if norm.is_empty()
                || norm.starts_with("wasabi/")
                || norm.starts_with("lib/")
                || norm.starts_with("fonts/liberationsans")
                || norm.starts_with("fonts/dejavusans")
                || norm.contains('$')
            {
                return true;
            }
            let check = |cand: &str| -> bool {
                if file_set.contains(cand) {
                    return true;
                }
                if is_script {
                    if let Some(stem) = cand.strip_suffix(".maki") {
                        if file_set.contains(&format!("{stem}.m")) {
                            return true;
                        }
                    }
                }
                false
            };
            if check(norm) {
                return true;
            }
            if !base_dir.is_empty() {
                let rel = format!("{base_dir}/{norm}");
                if check(&rel) {
                    return true;
                }
            }
            !norm.contains('/') && file_basenames.contains(norm)
        };

        for (path, bytes) in &self.files {
            let plc = path.to_ascii_lowercase();
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };

            if plc.ends_with(".xml") {
                let base_dir = plc.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                // 1. Check unbalanced quotes per line (ignoring XML comments)
                let mut in_comment = false;
                for (idx, line) in text.lines().enumerate() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("<!--") {
                        if !trimmed.contains("-->") {
                            in_comment = true;
                        }
                        continue;
                    }
                    if in_comment {
                        if trimmed.contains("-->") {
                            in_comment = false;
                        }
                        continue;
                    }
                    let stripped = if let Some(ci) = line.find("<!--") {
                        &line[..ci]
                    } else {
                        line
                    };
                    let quotes = stripped.bytes().filter(|&b| b == b'"').count();
                    if quotes % 2 == 1 {
                        issues.push(ValidationIssue {
                            severity: "error",
                            file: path.clone(),
                            line: Some(idx + 1),
                            message: format!(
                                "Unclosed quote (\") on line {} - attributes after this may be skipped.",
                                idx + 1
                            ),
                        });
                    }
                }

                // 2. Validate every XML tag's file, bitmap, color, and font references
                for (line_no, tag, attrs) in scan_xml_tags(text) {
                    let tlc = tag.to_ascii_lowercase();
                    for (k, v) in &attrs {
                        let klc = k.to_ascii_lowercase();
                        let val = v.trim();
                        if val.is_empty() {
                            continue;
                        }
                        let vlc = val.to_ascii_lowercase();

                        if klc == "file"
                            && matches!(
                                tlc.as_str(),
                                "bitmap"
                                    | "bitmapfont"
                                    | "truetypefont"
                                    | "include"
                                    | "script"
                                    | "cursor"
                            )
                        {
                            let is_script = tlc == "script";
                            if !has_project_file(val, base_dir, is_script) {
                                issues.push(ValidationIssue {
                                    severity: "error",
                                    file: path.clone(),
                                    line: Some(line_no),
                                    message: format!(
                                        "Missing file '{val}' referenced by <{tag} file=\"{val}\">."
                                    ),
                                });
                            }
                        } else if matches!(
                            klc.as_str(),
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
                                | "playbitmap"
                                | "pausebitmap"
                                | "stopbitmap"
                                | "notfoundimage"
                                | "bitmap"
                        ) && !matches!(tlc.as_str(), "bitmap" | "bitmapfont")
                        {
                            if !is_builtin_id(&vlc) && !bitmap_ids.contains(&vlc) {
                                // Some skins point `background`/`image` directly at a file path
                                if !has_project_file(val, base_dir, false) {
                                    issues.push(ValidationIssue {
                                        severity: "warn",
                                        file: path.clone(),
                                        line: Some(line_no),
                                        message: format!(
                                            "Unknown bitmap id '{val}' in <{tag} {k}=\"{val}\">."
                                        ),
                                    });
                                }
                            }
                        } else if klc == "color"
                            && tlc != "color"
                            && !val.contains(',')
                            && !val.starts_with('#')
                            && !is_builtin_id(&vlc)
                            && !color_ids.contains(&vlc)
                        {
                            issues.push(ValidationIssue {
                                severity: "warn",
                                file: path.clone(),
                                line: Some(line_no),
                                message: format!(
                                    "Unknown color id '{val}' in <{tag} color=\"{val}\">."
                                ),
                            });
                        } else if klc == "font"
                            && !is_builtin_id(&vlc)
                            && !is_system_font(&vlc)
                            && !font_ids.contains(&vlc)
                            && !bitmap_ids.contains(&vlc)
                        {
                            issues.push(ValidationIssue {
                                severity: "warn",
                                file: path.clone(),
                                line: Some(line_no),
                                message: format!(
                                    "Unknown font id '{val}' in <{tag} font=\"{val}\">."
                                ),
                            });
                        }
                    }
                }
            } else if plc.ends_with(".m") {
                // 3. Validate MAKI findObject("id") / getContainer("id") references
                for (idx, line) in text.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or(line);
                    for needle in ["findObject(\"", "getContainer(\""] {
                        let mut rest = code;
                        while let Some(pos) = rest.find(needle) {
                            let after = &rest[pos + needle.len()..];
                            if let Some(endq) = after.find('"') {
                                let id = &after[..endq];
                                let id_lc = id.to_ascii_lowercase();
                                if !id.is_empty()
                                    && !is_builtin_id(&id_lc)
                                    && !object_ids.contains(&id_lc)
                                {
                                    issues.push(ValidationIssue {
                                        severity: "warn",
                                        file: path.clone(),
                                        line: Some(idx + 1),
                                        message: format!(
                                            "MAKI references unknown XML id '{id}' in {needle}{id}\")."
                                        ),
                                    });
                                }
                                rest = &after[endq + 1..];
                            } else {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Lightweight XML opening-tag scanner returning `(1_based_line, tag_name, attrs)` while skipping comments.
fn scan_xml_tags(src: &str) -> Vec<(usize, String, Vec<(String, String)>)> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut line = 1usize;

    while i < bytes.len() {
        if bytes[i] == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            let end = bytes[i..]
                .windows(3)
                .position(|w| w == b"-->")
                .map_or(bytes.len(), |e| i + e + 3);
            line += bytes[i..end].iter().filter(|&&b| b == b'\n').count();
            i = end;
            continue;
        }
        if bytes[i] == b'<' {
            let start_line = line;
            let mut j = i + 1;
            if j < bytes.len() && matches!(bytes[j], b'/' | b'?' | b'!') {
                i += 1;
                continue;
            }
            let name_start = j;
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'-' | b':'))
            {
                j += 1;
            }
            if j == name_start {
                i += 1;
                continue;
            }
            let tag = src[name_start..j].to_string();
            let mut attrs = Vec::new();

            while j < bytes.len() && bytes[j] != b'>' {
                if bytes[j] == b'\n' {
                    line += 1;
                    j += 1;
                    continue;
                }
                if bytes[j].is_ascii_whitespace() || bytes[j] == b'/' {
                    j += 1;
                    continue;
                }
                let k_start = j;
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'-' | b':'))
                {
                    j += 1;
                }
                let k_end = j;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    if bytes[j] == b'\n' {
                        line += 1;
                    }
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        if bytes[j] == b'\n' {
                            line += 1;
                        }
                        j += 1;
                    }
                    if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let q = bytes[j];
                        j += 1;
                        let v_start = j;
                        while j < bytes.len() && bytes[j] != q && bytes[j] != b'\n' {
                            j += 1;
                        }
                        let val = src[v_start..j].to_string();
                        if j < bytes.len() && bytes[j] == q {
                            j += 1;
                        }
                        if k_end > k_start {
                            attrs.push((src[k_start..k_end].to_string(), val));
                        }
                    }
                } else if k_end == k_start {
                    j += 1;
                }
            }
            out.push((start_line, tag, attrs));
            i = if j < bytes.len() { j + 1 } else { j };
            continue;
        }
        i += 1;
    }
    out
}

/// Compares a `1×` RGBA image against a `2×` RGBA image (exact 2:1 dimensions) by 2×2 box-averaging
/// the `@2x` pixels. Returns `(fraction_of_pixels_differing_by_gt_32, mean_channel_delta)`.
fn compare_1x_vs_2x(img1: &image::RgbaImage, img2: &image::RgbaImage) -> (f32, f32) {
    let (w, h) = img1.dimensions();
    let total = (w as usize) * (h as usize);
    if total == 0 {
        return (0.0, 0.0);
    }
    let mut sum_delta: u64 = 0;
    let mut differing: usize = 0;
    for y in 0..h {
        for x in 0..w {
            let p1 = img1.get_pixel(x, y).0;
            let mut acc = [0u32; 4];
            for dy in 0..2 {
                for dx in 0..2 {
                    let p2 = img2.get_pixel(x * 2 + dx, y * 2 + dy).0;
                    for c in 0..4 {
                        acc[c] += u32::from(p2[c]);
                    }
                }
            }
            let p2_avg = [
                (acc[0] / 4) as u8,
                (acc[1] / 4) as u8,
                (acc[2] / 4) as u8,
                (acc[3] / 4) as u8,
            ];
            // If both pixels are fully transparent, ignore hidden RGB values.
            if p1[3] == 0 && p2_avg[3] == 0 {
                continue;
            }
            let mut max_c = 0u32;
            for c in 0..4 {
                let d = u32::from(p1[c].abs_diff(p2_avg[c]));
                sum_delta += u64::from(d);
                if d > max_c {
                    max_c = d;
                }
            }
            if max_c > 32 {
                differing += 1;
            }
        }
    }
    let diff_ratio = differing as f32 / total as f32;
    let mean_diff = sum_delta as f32 / (total as f32 * 4.0);
    (diff_ratio, mean_diff)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GammaAssetEntry {
    pub tag: String,
    pub id: String,
    pub file: String,
    pub line: usize,
    pub asset_file: String,
    pub gamma_group: String,
}

fn update_gammagroup_attr(tag_str: &str, group_id: &str) -> String {
    let raw = tag_str.as_bytes();
    // Locate existing `gammagroup="..."` or `gammagroup='...'` outside quotes
    let mut i = 0usize;
    while i < raw.len() {
        if raw[i].is_ascii_whitespace() {
            let ws_start = i;
            while i < raw.len() && raw[i].is_ascii_whitespace() {
                i += 1;
            }
            let name_start = i;
            while i < raw.len()
                && (raw[i].is_ascii_alphanumeric() || matches!(raw[i], b'_' | b'-' | b':'))
            {
                i += 1;
            }
            let attr_name = &tag_str[name_start..i];
            let mut eq_pos = i;
            while eq_pos < raw.len() && raw[eq_pos].is_ascii_whitespace() {
                eq_pos += 1;
            }
            if eq_pos < raw.len() && raw[eq_pos] == b'=' {
                let mut val_pos = eq_pos + 1;
                while val_pos < raw.len() && raw[val_pos].is_ascii_whitespace() {
                    val_pos += 1;
                }
                if val_pos < raw.len() && (raw[val_pos] == b'"' || raw[val_pos] == b'\'') {
                    let quote = raw[val_pos];
                    let val_start = val_pos + 1;
                    let mut val_end = val_start;
                    while val_end < raw.len() && raw[val_end] != quote {
                        val_end += 1;
                    }
                    if val_end < raw.len() && attr_name.eq_ignore_ascii_case("gammagroup") {
                        let attr_end = val_end + 1;
                        let mut out = String::with_capacity(tag_str.len() + group_id.len());
                        if group_id.is_empty() {
                            out.push_str(&tag_str[..ws_start]);
                            out.push_str(&tag_str[attr_end..]);
                        } else {
                            out.push_str(&tag_str[..val_start]);
                            out.push_str(group_id);
                            out.push_str(&tag_str[val_end..]);
                        }
                        return out;
                    }
                    i = (val_end + 1).min(raw.len());
                    continue;
                }
            }
            continue;
        }
        i += 1;
    }

    if group_id.is_empty() {
        return tag_str.to_string();
    }

    if let Some(pos) = tag_str.rfind("/>") {
        let before = tag_str[..pos].trim_end();
        format!(
            "{before} gammagroup=\"{group_id}\" />{}",
            &tag_str[pos + 2..]
        )
    } else if let Some(pos) = tag_str.rfind('>') {
        let before = tag_str[..pos].trim_end();
        format!("{before} gammagroup=\"{group_id}\">{}", &tag_str[pos + 1..])
    } else {
        tag_str.to_string()
    }
}

fn extract_xml_attr(line: &str, key: &str) -> Option<String> {
    let lc = line.to_ascii_lowercase();
    let pat = format!("{}=\"", key.to_ascii_lowercase());
    let start = lc.find(&pat)? + pat.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

pub fn is_text_path(path: &str) -> bool {
    let lc = path.to_ascii_lowercase();
    lc.ends_with(".xml")
        || lc.ends_with(".m")
        || lc.ends_with(".txt")
        || lc.ends_with(".mi")
        || lc.ends_with(".ini")
        || lc.ends_with(".md")
        || lc.ends_with(".cfg")
        || lc.ends_with(".json")
        || lc.ends_with(".nfo")
}

pub fn is_image_path(path: &str) -> bool {
    let lc = path.to_ascii_lowercase();
    lc.ends_with(".png") || lc.ends_with(".bmp") || lc.ends_with(".jpg") || lc.ends_with(".jpeg")
}

pub fn is_cursor_path(path: &str) -> bool {
    let lc = path.to_ascii_lowercase();
    lc.ends_with(".cur") || lc.ends_with(".ani")
}

/// Generates sensible starter bytes for any newly created file path (`.xml`, `.m`, `README.txt`,
/// `viscolor.txt`, `pledit.txt`, `region.txt`, `.png`, `.bmp`, or plain text).
pub fn starter_content_for_path(path: &str) -> Vec<u8> {
    let lc = path.to_ascii_lowercase();
    let base = lc.rsplit('/').next().unwrap_or(&lc);
    if base == "viscolor.txt" {
        return CLASSIC_VISCOLOR_STARTER.as_bytes().to_vec();
    }
    if base == "pledit.txt" {
        return CLASSIC_PLEDIT_STARTER.as_bytes().to_vec();
    }
    if base == "region.txt" {
        return CLASSIC_REGION_STARTER.as_bytes().to_vec();
    }
    if base == "readme.txt" || base == "readme.md" {
        return b"My Winamp Skin\n==============\n\nCreated with walkit-studio.\n".to_vec();
    }
    if lc.ends_with(".m") || lc.ends_with(".mi") {
        return b"#include <lib/std.mi>\n\nSystem.onScriptLoaded() {\n  Group g = getScriptGroup();\n}\n".to_vec();
    }
    if lc.ends_with(".xml") {
        return b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<WasabiXML>\n  \n</WasabiXML>\n".to_vec();
    }
    if lc.ends_with(".png") || lc.ends_with(".bmp") {
        let mut rgba = vec![0u8; 24 * 20 * 4];
        for px in rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&[30, 38, 48, 255]);
        }
        if let Ok(enc) = encode_image_for_path(path, 24, 20, &rgba) {
            return enc;
        }
    }
    Vec::new()
}

pub fn hi_dpi_path(path: &str) -> Option<String> {
    if is_hi_dpi_path(path) {
        return Some(path.to_string());
    }
    let name_start = path.rfind('/').map_or(0, |i| i + 1);
    let dot = path[name_start..].rfind('.')?;
    let split = name_start + dot;
    Some(format!("{}@2x{}", &path[..split], &path[split..]))
}

pub fn base_1x_path(path: &str) -> Option<String> {
    let name_start = path.rfind('/').map_or(0, |i| i + 1);
    let dot = path[name_start..].rfind('.')?;
    let split = name_start + dot;
    let stem = &path[..split];
    if stem.to_ascii_lowercase().ends_with("@2x") {
        Some(format!("{}{}", &stem[..stem.len() - 3], &path[split..]))
    } else {
        None
    }
}

pub fn is_hi_dpi_path(path: &str) -> bool {
    base_1x_path(path).is_some()
}

pub fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::RgbaImage::from_raw(w, h, rgba.to_vec())
        .ok_or_else(|| "invalid RGBA buffer dimensions".to_string())?;
    let mut cur = Cursor::new(Vec::new());
    img.write_to(&mut cur, ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(cur.into_inner())
}

/// Encodes an RGBA buffer as a 24-bit RGB BMP for `.bmp` paths (Winamp Classic compatible)
/// or as an RGBA PNG for `.png` / other paths.
pub fn encode_image_for_path(path: &str, w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if path.to_ascii_lowercase().ends_with(".bmp") {
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in rgba.chunks_exact(4) {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        }
        let img = image::RgbImage::from_raw(w, h, rgb)
            .ok_or_else(|| "invalid RGB buffer dimensions".to_string())?;
        let mut cur = Cursor::new(Vec::new());
        img.write_to(&mut cur, ImageFormat::Bmp)
            .map_err(|e| format!("BMP encode failed: {e}"))?;
        Ok(cur.into_inner())
    } else {
        encode_rgba_png(w, h, rgba)
    }
}

/// Returns the `region.txt` section name and `(x, y, w, h)` window crop for a Classic `.wsz` bitmap.
pub fn classic_region_section_for_file(file: &str) -> Option<(&'static str, u32, u32, u32, u32)> {
    let base = file
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file)
        .to_ascii_lowercase();
    match base.as_str() {
        "main.bmp" => Some(("Normal", 0, 0, 275, 116)),
        "eqmain.bmp" => Some(("Equalizer", 0, 0, 275, 116)),
        "titlebar.bmp" => Some(("WindowShade", 27, 29, 275, 14)),
        "eq_ex.bmp" => Some(("EqualizerWS", 0, 0, 275, 14)),
        _ => None,
    }
}

/// Generates a minimal merged-rectangle `NumPoints` / `PointList` body for `region.txt` from an
/// RGBA bitmap by treating `alpha == 0` or pixels within `tolerance` of `key_rgb` as cut away.
pub fn generate_region_section_from_rgba(
    rgba: &[u8],
    img_w: u32,
    img_h: u32,
    crop: (u32, u32, u32, u32),
    key_rgb: [u8; 3],
    tolerance: u8,
) -> (usize, String) {
    let (cx, cy, cw, ch) = crop;
    let cw = cw.min(img_w.saturating_sub(cx));
    let ch = ch.min(img_h.saturating_sub(cy));
    let tol = i32::from(tolerance);

    let is_opaque = |x: u32, y: u32| -> bool {
        let idx = (((cy + y) * img_w + (cx + x)) * 4) as usize;
        if idx + 3 >= rgba.len() {
            return false;
        }
        if rgba[idx + 3] == 0 {
            return false;
        }
        let dr = (i32::from(rgba[idx]) - i32::from(key_rgb[0])).abs();
        let dg = (i32::from(rgba[idx + 1]) - i32::from(key_rgb[1])).abs();
        let db = (i32::from(rgba[idx + 2]) - i32::from(key_rgb[2])).abs();
        !(dr <= tol && dg <= tol && db <= tol)
    };

    // Active rects: (x0, x1, y0, y1)
    let mut finished: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut active: Vec<(u32, u32, u32, u32)> = Vec::new();

    for y in 0..ch {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        let mut x = 0;
        while x < cw {
            while x < cw && !is_opaque(x, y) {
                x += 1;
            }
            let start = x;
            while x < cw && is_opaque(x, y) {
                x += 1;
            }
            if x > start {
                runs.push((start, x));
            }
        }
        let mut next_active = Vec::with_capacity(runs.len());
        for (rx0, rx1) in runs {
            if let Some(pos) = active
                .iter()
                .position(|&(ax0, ax1, _, ay1)| ax0 == rx0 && ax1 == rx1 && ay1 == y)
            {
                let mut r = active.swap_remove(pos);
                r.3 = y + 1;
                next_active.push(r);
            } else {
                next_active.push((rx0, rx1, y, y + 1));
            }
        }
        finished.extend(active);
        active = next_active;
    }
    finished.extend(active);
    finished.sort_by_key(|&(x0, _, y0, _)| (y0, x0));

    let count = finished.len();
    if count == 0 {
        return (0, String::new());
    }
    let num_points = std::iter::repeat_n("4", count)
        .collect::<Vec<_>>()
        .join(",");
    let mut pts = Vec::with_capacity(count * 4);
    for (x0, x1, y0, y1) in finished {
        pts.push(format!("{x0},{y0}, {x1},{y0}, {x1},{y1}, {x0},{y1}"));
    }
    let body = format!("NumPoints={num_points}\nPointList={}", pts.join(", "));
    (count, body)
}

impl SkinProject {
    /// Updates or removes a `[Section]` block inside `region.txt`, preserving all other sections.
    pub fn upsert_region_txt(&mut self, section: &str, body: Option<&str>) {
        let key = self
            .files
            .keys()
            .find(|k| k.eq_ignore_ascii_case("region.txt"))
            .cloned()
            .unwrap_or_else(|| "region.txt".to_string());
        let existing = self
            .files
            .get(&key)
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();

        let mut sections: Vec<(String, Vec<String>)> = Vec::new();
        let mut cur_name: Option<String> = None;
        let mut cur_lines: Vec<String> = Vec::new();
        for line in existing.lines() {
            let trimmed = line.trim();
            if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                if let Some(name) = cur_name.take() {
                    sections.push((name, std::mem::take(&mut cur_lines)));
                }
                cur_name = Some(inner.trim().to_string());
            } else if cur_name.is_some() {
                cur_lines.push(line.to_string());
            }
        }
        if let Some(name) = cur_name {
            sections.push((name, cur_lines));
        }

        sections.retain(|(n, _)| !n.eq_ignore_ascii_case(section));
        if let Some(new_body) = body.filter(|b| !b.trim().is_empty()) {
            sections.push((
                section.to_string(),
                new_body.lines().map(ToString::to_string).collect(),
            ));
        }

        if sections.is_empty() {
            self.files.remove(&key);
            return;
        }
        let mut out = String::new();
        for (i, (name, lines)) in sections.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&format!("[{name}]\n"));
            for l in lines {
                if !l.trim().is_empty() {
                    out.push_str(l);
                    out.push('\n');
                }
            }
        }
        self.files.insert(key, out.into_bytes());
    }
}

impl SkinProject {
    /// Inserts or updates a 9-slice set of `<bitmap>` elements (`{prefix}.tl`, `.t`, `.tr`, `.l`,
    /// `.m`, `.r`, `.bl`, `.b`, `.br`) in `skin.xml` / `xml/elements.xml` and returns a ready-to-use
    /// `<grid>` snippet.
    pub fn generate_9slice_xml(
        &mut self,
        file: &str,
        prefix: &str,
        w_1x: i32,
        h_1x: i32,
        border: i32,
    ) -> Result<String, String> {
        let b = border.clamp(1, (w_1x / 2).min(h_1x / 2).max(1));
        let mw = (w_1x - b * 2).max(1);
        let mh = (h_1x - b * 2).max(1);
        let rx = w_1x - b;
        let by = h_1x - b;
        let slices = [
            ("tl", 0, 0, b, b),
            ("t", b, 0, mw, b),
            ("tr", rx, 0, b, b),
            ("l", 0, b, b, mh),
            ("m", b, b, mw, mh),
            ("r", rx, b, b, mh),
            ("bl", 0, by, b, b),
            ("b", b, by, mw, b),
            ("br", rx, by, b, b),
        ];
        for (suffix, x, y, w, h) in slices {
            let id = format!("{prefix}.{suffix}");
            self.upsert_bitmap_xml(&id, file, x, y, w, h)?;
        }
        Ok(format!(
            "<grid id=\"{prefix}.grid\" x=\"0\" y=\"0\" w=\"0\" h=\"0\" relatw=\"1\" relath=\"1\"\n  topleft=\"{prefix}.tl\" top=\"{prefix}.t\" topright=\"{prefix}.tr\"\n  left=\"{prefix}.l\" middle=\"{prefix}.m\" right=\"{prefix}.r\"\n  bottomleft=\"{prefix}.bl\" bottom=\"{prefix}.b\" bottomright=\"{prefix}.br\" />"
        ))
    }

    /// Parses all `<gammaset id="...">` themes and their `<gammagroup>` entries from project XML.
    pub fn list_gamma_sets(&self) -> Vec<(String, Vec<(String, i32, i32, i32, bool)>)> {
        let mut sets = Vec::new();
        for (path, bytes) in &self.files {
            if !path.to_ascii_lowercase().ends_with(".xml") {
                continue;
            }
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            let mut cur_set: Option<(String, Vec<(String, i32, i32, i32, bool)>)> = None;
            for line in text.lines() {
                let lc = line.to_ascii_lowercase();
                if lc.contains("<gammaset") {
                    if let Some(id) = extract_xml_attr(line, "id") {
                        cur_set = Some((id, Vec::new()));
                    }
                } else if lc.contains("</gammaset>") {
                    if let Some(s) = cur_set.take() {
                        sets.push(s);
                    }
                } else if lc.contains("<gammagroup") {
                    if let Some((_, ref mut groups)) = cur_set {
                        if let Some(gid) = extract_xml_attr(line, "id") {
                            let val =
                                extract_xml_attr(line, "value").unwrap_or_else(|| "0,0,0".into());
                            let mut nums =
                                val.split(',').filter_map(|p| p.trim().parse::<i32>().ok());
                            let r = nums.next().unwrap_or(0);
                            let g = nums.next().unwrap_or(0);
                            let b = nums.next().unwrap_or(0);
                            let gray = extract_xml_attr(line, "gray")
                                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                            groups.push((gid, r, g, b, gray));
                        }
                    }
                }
            }
        }
        sets
    }

    /// Inserts or replaces a `<gammaset id="...">` block in `xml/color-themes.xml` or `skin.xml`.
    pub fn upsert_gamma_set(
        &mut self,
        set_id: &str,
        groups: &[(String, i32, i32, i32, bool)],
    ) -> Result<String, String> {
        let target_file = self
            .files
            .iter()
            .find(|(k, v)| {
                k.to_ascii_lowercase().ends_with(".xml")
                    && std::str::from_utf8(v)
                        .is_ok_and(|t| t.to_ascii_lowercase().contains("<gammaset"))
            })
            .map(|(k, _)| k.clone())
            .or_else(|| {
                self.files
                    .keys()
                    .find(|k| k.eq_ignore_ascii_case("skin.xml"))
                    .cloned()
            })
            .ok_or_else(|| "No skin.xml found to save <gammaset>.".to_string())?;

        let raw = self
            .files
            .get(&target_file)
            .ok_or_else(|| format!("File '{target_file}' missing."))?;
        let text = String::from_utf8_lossy(raw).into_owned();

        let format_block = |indent: &str| {
            let mut b = format!("{indent}<gammaset id=\"{set_id}\">\n");
            for (gid, r, g, b_val, gray) in groups {
                if *gray {
                    b.push_str(&format!(
                        "{indent}  <gammagroup id=\"{gid}\" value=\"{r},{g},{b_val}\" gray=\"1\" />\n"
                    ));
                } else {
                    b.push_str(&format!(
                        "{indent}  <gammagroup id=\"{gid}\" value=\"{r},{g},{b_val}\" />\n"
                    ));
                }
            }
            b.push_str(&format!("{indent}</gammaset>\n"));
            b
        };

        // Detect existing <gammaset> indentation in this file (or 2 spaces when nested inside a wrapper)
        let existing_gammaset_indent = text.lines().find_map(|l| {
            if l.to_ascii_lowercase().contains("<gammaset") {
                let ws_len = l.len() - l.trim_start().len();
                Some(l[..ws_len].to_string())
            } else {
                None
            }
        });

        // Replace existing <gammaset id="...">...</gammaset> if present, preserving its indentation
        let mut out = String::with_capacity(text.len() + 256);
        let mut skipping = false;
        let mut replaced = false;
        for line in text.lines() {
            let lc = line.to_ascii_lowercase();
            if !skipping
                && lc.contains("<gammaset")
                && extract_xml_attr(line, "id").is_some_and(|id| id.eq_ignore_ascii_case(set_id))
            {
                let ws_len = line.len() - line.trim_start().len();
                let indent = &line[..ws_len];
                skipping = true;
                replaced = true;
                out.push_str(&format_block(indent));
                if lc.contains("</gammaset>") {
                    skipping = false;
                }
                continue;
            }
            if skipping {
                if lc.contains("</gammaset>") {
                    skipping = false;
                }
                continue;
            }
            out.push_str(line);
            out.push('\n');
        }

        if !replaced {
            let lower = out.to_ascii_lowercase();
            if let Some(pos) = lower
                .rfind("</winampabstractionlayer>")
                .or_else(|| lower.rfind("</wasabixml>"))
            {
                let indent = existing_gammaset_indent.as_deref().unwrap_or("  ");
                out.insert_str(pos, &format_block(indent));
            } else {
                let indent = existing_gammaset_indent.as_deref().unwrap_or("");
                out.push_str(&format_block(indent));
            }
        }

        self.files.insert(target_file.clone(), out.into_bytes());
        Ok(target_file)
    }

    /// Lists every `<bitmap>` and `<color>` element across all XML files with its exact
    /// source file, 1-based line number, and current `gammagroup` assignment.
    pub fn list_gamma_assets(&self) -> Vec<GammaAssetEntry> {
        let mut out = Vec::new();
        for (path, bytes) in &self.files {
            if !path.to_ascii_lowercase().ends_with(".xml") {
                continue;
            }
            let Ok(src) = std::str::from_utf8(bytes) else {
                continue;
            };
            let raw = src.as_bytes();
            let mut i = 0usize;
            let mut line = 1usize;
            while i < raw.len() {
                if raw[i] == b'\n' {
                    line += 1;
                    i += 1;
                    continue;
                }
                if raw[i..].starts_with(b"<!--") {
                    i += 4;
                    while i < raw.len() {
                        if raw[i] == b'\n' {
                            line += 1;
                        }
                        if raw[i..].starts_with(b"-->") {
                            i += 3;
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }
                if raw[i] != b'<' {
                    i += 1;
                    continue;
                }
                let tag_line = line;
                let mut name_start = i + 1;
                if name_start < raw.len() && (raw[name_start] == b'/' || raw[name_start] == b'?') {
                    i += 1;
                    continue;
                }
                while name_start < raw.len() && raw[name_start].is_ascii_whitespace() {
                    if raw[name_start] == b'\n' {
                        line += 1;
                    }
                    name_start += 1;
                }
                let mut name_end = name_start;
                while name_end < raw.len()
                    && (raw[name_end].is_ascii_alphanumeric()
                        || matches!(raw[name_end], b'_' | b'-' | b':'))
                {
                    name_end += 1;
                }
                let tag_lc = src[name_start..name_end].to_ascii_lowercase();
                let mut j = name_end;
                let mut in_q: Option<u8> = None;
                while j < raw.len() {
                    let b = raw[j];
                    if b == b'\n' {
                        line += 1;
                    }
                    if let Some(q) = in_q {
                        if b == q {
                            in_q = None;
                        }
                    } else if b == b'"' || b == b'\'' {
                        in_q = Some(b);
                    } else if b == b'>' {
                        break;
                    }
                    j += 1;
                }
                if matches!(tag_lc.as_str(), "bitmap" | "color") && j < raw.len() {
                    let slice = &src[name_end..j];
                    let id = extract_xml_attr(slice, "id").unwrap_or_default();
                    if !id.is_empty() {
                        let asset_file = if tag_lc == "bitmap" {
                            extract_xml_attr(slice, "file").unwrap_or_default()
                        } else {
                            extract_xml_attr(slice, "value").unwrap_or_default()
                        };
                        let gamma_group = extract_xml_attr(slice, "gammagroup")
                            .map(|s| s.trim().to_string())
                            .unwrap_or_default();
                        out.push(GammaAssetEntry {
                            tag: tag_lc,
                            id,
                            file: path.clone(),
                            line: tag_line,
                            asset_file,
                            gamma_group,
                        });
                    }
                }
                i = (j + 1).min(raw.len());
            }
        }
        out
    }

    /// Sets (or clears, when `group_id` is empty) `gammagroup="..."` on the `<bitmap>` or `<color>`
    /// element starting at 1-based `target_line` in `xml_file`.
    pub fn set_element_gamma_group(
        &mut self,
        xml_file: &str,
        target_line: usize,
        group_id: &str,
    ) -> Result<bool, String> {
        let actual_key = self
            .files
            .keys()
            .find(|k| k.eq_ignore_ascii_case(xml_file))
            .cloned()
            .ok_or_else(|| format!("XML file '{xml_file}' not found."))?;
        let bytes = self
            .files
            .get(&actual_key)
            .ok_or_else(|| format!("XML file '{actual_key}' missing."))?;
        let src = std::str::from_utf8(bytes)
            .map_err(|_| format!("XML file '{actual_key}' is not valid UTF-8."))?
            .to_string();

        let raw = src.as_bytes();
        let mut i = 0usize;
        let mut line = 1usize;
        let mut tag_span: Option<(usize, usize)> = None;

        while i < raw.len() {
            if raw[i] == b'\n' {
                line += 1;
                i += 1;
                continue;
            }
            if raw[i..].starts_with(b"<!--") {
                i += 4;
                while i < raw.len() {
                    if raw[i] == b'\n' {
                        line += 1;
                    }
                    if raw[i..].starts_with(b"-->") {
                        i += 3;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            if raw[i] != b'<' {
                i += 1;
                continue;
            }
            let tag_line = line;
            let tag_start = i;
            let name_start = i + 1;
            if name_start < raw.len() && (raw[name_start] == b'/' || raw[name_start] == b'?') {
                i += 1;
                continue;
            }
            let mut name_end = name_start;
            while name_end < raw.len()
                && (raw[name_end].is_ascii_alphanumeric()
                    || matches!(raw[name_end], b'_' | b'-' | b':'))
            {
                name_end += 1;
            }
            let tag_lc = src[name_start..name_end].to_ascii_lowercase();
            let mut j = name_end;
            let mut in_q: Option<u8> = None;
            while j < raw.len() {
                let b = raw[j];
                if b == b'\n' {
                    line += 1;
                }
                if let Some(q) = in_q {
                    if b == q {
                        in_q = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    in_q = Some(b);
                } else if b == b'>' {
                    break;
                }
                j += 1;
            }
            if tag_line == target_line
                && matches!(tag_lc.as_str(), "bitmap" | "color")
                && j < raw.len()
            {
                tag_span = Some((tag_start, j + 1));
                break;
            }
            i = (j + 1).min(raw.len());
        }

        let Some((ts, te)) = tag_span else {
            return Err(format!(
                "No <bitmap> or <color> tag found on {actual_key}:{target_line}."
            ));
        };

        let tag_str = &src[ts..te];
        let clean_group = group_id.trim();
        let new_tag = update_gammagroup_attr(tag_str, clean_group);
        if new_tag == tag_str {
            return Ok(false);
        }

        let mut updated = String::with_capacity(src.len() + new_tag.len());
        updated.push_str(&src[..ts]);
        updated.push_str(&new_tag);
        updated.push_str(&src[te..]);
        self.files.insert(actual_key, updated.into_bytes());
        Ok(true)
    }

    /// Adds `gammagroup="<group_id>"` to any `<bitmap ...>` tags lacking a `gammagroup` attribute.
    /// Returns the number of `<bitmap>` tags updated.
    pub fn assign_default_gamma_group(&mut self, group_id: &str) -> usize {
        let mut updated = 0usize;
        let paths: Vec<String> = self
            .files
            .keys()
            .filter(|k| k.to_ascii_lowercase().ends_with(".xml"))
            .cloned()
            .collect();
        for path in paths {
            let Some(bytes) = self.files.get(&path) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            let mut changed = false;
            let mut out = String::with_capacity(text.len() + 256);
            for line in text.lines() {
                let lc = line.to_ascii_lowercase();
                if lc.contains("<bitmap ")
                    && !lc.contains("gammagroup=")
                    && !lc.trim_start().starts_with("<!--")
                {
                    if let Some(pos) = line.rfind("/>") {
                        let before = line[..pos].trim_end();
                        out.push_str(before);
                        out.push_str(&format!(" gammagroup=\"{group_id}\" />"));
                        out.push_str(&line[pos + 2..]);
                        out.push('\n');
                        updated += 1;
                        changed = true;
                        continue;
                    } else if let Some(pos) = line.rfind('>') {
                        let before = line[..pos].trim_end();
                        out.push_str(before);
                        out.push_str(&format!(" gammagroup=\"{group_id}\">"));
                        out.push_str(&line[pos + 1..]);
                        out.push('\n');
                        updated += 1;
                        changed = true;
                        continue;
                    }
                }
                out.push_str(line);
                out.push('\n');
            }
            if changed {
                self.files.insert(path, out.into_bytes());
            }
        }
        updated
    }
}

/// Standard Winamp Classic `.wsz` sprite sheet regions sourced from `spec/skin-docs.json`.
pub fn classic_sheet_regions() -> Vec<BitmapDef> {
    crate::docs_db::db().classic_bitmap_defs()
}

/// Returns `(description, docs_url_path)` for a Classic `.wsz` sheet or zone from `spec/skin-docs.json`.
pub fn classic_zone_doc(file: &str, id: &str) -> (&'static str, &'static str) {
    let db = crate::docs_db::db();
    if !id.is_empty() {
        if let Some((sheet, zone)) = db.zone(file, id) {
            return (zone.summary.as_str(), sheet.doc_url.as_str());
        }
    }
    if let Some(sheet) = db.sheet(file) {
        return (sheet.summary.as_str(), sheet.doc_url.as_str());
    }
    (
        "Fixed Winamp Classic sprite slice.",
        "https://mattijsf.github.io/walkit/skinning/classic/anatomy/",
    )
}

/// Returns the human-readable `genex.bmp` palette slot name for pixel `(x, y)` from `spec/skin-docs.json`.
pub fn genex_palette_slot_at(x: i32, y: i32) -> Option<(usize, &'static str)> {
    crate::docs_db::db().genex_palette_slot_at(x, y)
}

/// Synthetic `ObjId` offset for individual Winamp Classic (`.wsz`) sub-elements
/// synthesized under `<classicwindow>` in the Element Hierarchy & Picker.
pub const CLASSIC_PART_BASE: usize = 1_000_000;

/// Populates `<classicwindow>` nodes in `root` with individual Winamp Classic controls
/// (buttons, sliders, displays, vis, EQ bands, playlist regions) so Classic skins have a
/// full, clickable element hierarchy and `Bounds` overlay just like Modern `.wal` skins.
pub fn enrich_classic_tree(root: &mut InspectNode, win_w: i32, win_h: i32, next_id: &mut usize) {
    if root.tag == "classicwindow" {
        let win_kind = root
            .attrs
            .iter()
            .find(|(k, _)| k == "window")
            .map(|(_, v)| v.as_str())
            .unwrap_or("main");
        root.children = build_classic_parts(win_kind, win_w, win_h, next_id);
        return;
    }
    for ch in &mut root.children {
        enrich_classic_tree(ch, win_w, win_h, next_id);
    }
}

/// Finds a node by `obj_id` inside an enriched `InspectNode` tree (works for both real and
/// synthetic Classic sub-elements).
pub fn find_tree_node(node: &InspectNode, oid: usize) -> Option<&InspectNode> {
    if node.obj_id == oid {
        return Some(node);
    }
    for ch in &node.children {
        if let Some(found) = find_tree_node(ch, oid) {
            return Some(found);
        }
    }
    None
}

/// Returns true if an `InspectNode` acts as a structural container (`<layout>`, `<group>`, etc.)
/// rather than a concrete leaf widget or classic part.
pub fn is_container_node(node: &InspectNode) -> bool {
    if node.obj_id >= CLASSIC_PART_BASE {
        return false;
    }
    if !node.children.is_empty() {
        return true;
    }
    matches!(
        node.tag.to_ascii_lowercase().as_str(),
        "layout" | "group" | "container" | "groupdef" | "windowholder"
    )
}

fn is_interactive_widget(node: &InspectNode) -> bool {
    if node.obj_id >= CLASSIC_PART_BASE {
        return !node.id.ends_with(".bg");
    }
    let tag = node.tag.to_ascii_lowercase();
    if matches!(
        tag.as_str(),
        "button"
            | "togglebutton"
            | "nstatesbutton"
            | "slider"
            | "checkbox"
            | "dropdownlist"
            | "edit"
            | "text"
            | "status"
            | "vis"
            | "eqvis"
            | "animatedlayer"
            | "browser"
            | "tree"
            | "list"
            | "grid"
            | "menu"
            | "albumart"
            | "wasabi:button"
            | "wasabi:checkbox"
            | "wasabi:dropdownlist"
            | "wasabi:editbox"
            | "wasabi:titlebar"
    ) {
        return true;
    }
    node.attrs
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("action") && !v.trim().is_empty())
}

/// Collects every visible node in an `InspectNode` tree covering window-local `(x, y)`, ordered
/// so the most specific, smallest, closest interactive zone comes first and larger decorative /
/// ghost overlays and enclosing containers appear beneath it.
pub fn hit_tree_candidates(root: &InspectNode, x: i32, y: i32) -> Vec<&InspectNode> {
    struct Entry<'a> {
        node: &'a InspectNode,
        tier: u8,
        area: i64,
        non_interactive: u8,
        center_dist_sq: i64,
        depth: usize,
        paint_order: usize,
    }

    fn walk<'a>(
        node: &'a InspectNode,
        x: i32,
        y: i32,
        depth: usize,
        paint_seq: &mut usize,
        out: &mut Vec<Entry<'a>>,
    ) {
        if !node.visible || node.alpha <= 0 {
            return;
        }
        let paint_order = *paint_seq;
        *paint_seq += 1;

        if node.rect.width > 0 && node.rect.height > 0 && node.rect.contains(x, y) {
            let container = is_container_node(node);
            let tier = if container {
                2
            } else if node.ghost {
                1
            } else {
                0
            };
            let area = i64::from(node.rect.width) * i64::from(node.rect.height);
            let px2 = i64::from(x) * 2 + 1;
            let py2 = i64::from(y) * 2 + 1;
            let cx2 = i64::from(node.rect.left) * 2 + i64::from(node.rect.width);
            let cy2 = i64::from(node.rect.top) * 2 + i64::from(node.rect.height);
            let dx = px2 - cx2;
            let dy = py2 - cy2;
            let center_dist_sq = dx * dx + dy * dy;
            out.push(Entry {
                node,
                tier,
                area,
                non_interactive: u8::from(!is_interactive_widget(node)),
                center_dist_sq,
                depth,
                paint_order,
            });
        }

        for ch in &node.children {
            walk(ch, x, y, depth + 1, paint_seq, out);
        }
    }

    let mut entries = Vec::new();
    let mut seq = 0usize;
    walk(root, x, y, 0, &mut seq, &mut entries);

    entries.sort_by(|a, b| {
        a.tier
            .cmp(&b.tier)
            .then_with(|| a.area.cmp(&b.area))
            .then_with(|| a.non_interactive.cmp(&b.non_interactive))
            .then_with(|| a.center_dist_sq.cmp(&b.center_dist_sq))
            .then_with(|| b.depth.cmp(&a.depth))
            .then_with(|| b.paint_order.cmp(&a.paint_order))
    });

    entries.into_iter().map(|e| e.node).collect()
}

/// Hit-tests the highest-priority visible node in an enriched `InspectNode` tree at `(x, y)`.
pub fn hit_tree_node(node: &InspectNode, x: i32, y: i32) -> Option<usize> {
    hit_tree_candidates(node, x, y).first().map(|n| n.obj_id)
}

fn make_classic_part(
    next_id: &mut usize,
    tag: &str,
    id: &str,
    class_name: &str,
    rect: WkRect,
    sheet: &str,
    src: &str,
    note: &str,
) -> InspectNode {
    let oid = *next_id;
    *next_id += 1;
    InspectNode {
        obj_id: oid,
        id: id.to_string(),
        tag: tag.to_string(),
        class_name: class_name.to_string(),
        rect,
        visible: true,
        alpha: 255,
        ghost: false,
        attrs: vec![
            ("sheet".into(), sheet.into()),
            ("src".into(), src.into()),
            ("note".into(), note.into()),
        ],
        children: Vec::new(),
    }
}

fn build_classic_parts(win_kind: &str, w: i32, h: i32, nid: &mut usize) -> Vec<InspectNode> {
    let r = WkRect::new;
    match win_kind {
        "main" => {
            let mut titlebar = make_classic_part(
                nid,
                "layer",
                "titlebar",
                "ClassicTitlebar",
                r(0, 0, 275, 14),
                "titlebar.bmp",
                "(27, 0) 275×14 active · (27, 15) inactive",
                "Main window titlebar strip; double-click toggles shade mode.",
            );
            titlebar.children = vec![
                make_classic_part(
                    nid,
                    "button",
                    "menu",
                    "ClassicButton",
                    r(6, 3, 9, 9),
                    "titlebar.bmp",
                    "(0, 0) 9×9 · down (0, 9)",
                    "Winamp main menu button.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "minimize",
                    "ClassicButton",
                    r(244, 3, 9, 9),
                    "titlebar.bmp",
                    "(9, 0) 9×9 · down (9, 9)",
                    "Minimize window button.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "shade",
                    "ClassicButton",
                    r(254, 3, 9, 9),
                    "titlebar.bmp",
                    "(0, 18) 9×9 · down (9, 18)",
                    "Toggle windowshade (275×14 bar).",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "close",
                    "ClassicButton",
                    r(264, 3, 9, 9),
                    "titlebar.bmp",
                    "(18, 0) 9×9 · down (18, 9)",
                    "Close window button.",
                ),
            ];
            vec![
                make_classic_part(
                    nid,
                    "layer",
                    "background",
                    "ClassicLayer",
                    r(0, 0, 275, 116),
                    "main.bmp",
                    "(0, 0) 275×116",
                    "Base backdrop of the 275×116 Classic main window.",
                ),
                titlebar,
                make_classic_part(
                    nid,
                    "layer",
                    "clutterbar",
                    "ClassicLayer",
                    r(10, 22, 8, 43),
                    "titlebar.bmp",
                    "(304, 0) 8×43 active · (312, 0) inactive",
                    "Vertical O-A-I-D-V option strip on the left edge.",
                ),
                make_classic_part(
                    nid,
                    "status",
                    "playpaus",
                    "ClassicStatus",
                    r(24, 28, 9, 9),
                    "playpaus.bmp",
                    "(0, 0) play · (9, 0) pause · (18, 0) stop",
                    "Transport state icon left of the time digits.",
                ),
                make_classic_part(
                    nid,
                    "text",
                    "time",
                    "ClassicDigits",
                    r(36, 26, 63, 13),
                    "numbers.bmp",
                    "9×13 cells (0–9, blank; nums_ex.bmp adds '-')",
                    "Elapsed / remaining track time readout.",
                ),
                make_classic_part(
                    nid,
                    "vis",
                    "vis",
                    "ClassicVis",
                    r(24, 43, 76, 16),
                    "viscolor.txt",
                    "24 RGB rows (bg, dots, 16 bar rows, 5 osc, peak)",
                    "Live 76×16 spectrum analyzer & oscilloscope.",
                ),
                make_classic_part(
                    nid,
                    "text",
                    "songtitle",
                    "ClassicText",
                    r(111, 27, 154, 6),
                    "text.bmp",
                    "5×6 bitmap font grid (155×18)",
                    "Scrolling track title ticker.",
                ),
                make_classic_part(
                    nid,
                    "text",
                    "kbps",
                    "ClassicText",
                    r(111, 43, 15, 6),
                    "text.bmp",
                    "5×6 bitmap font digits",
                    "Track bitrate readout (kbps).",
                ),
                make_classic_part(
                    nid,
                    "text",
                    "khz",
                    "ClassicText",
                    r(156, 43, 10, 6),
                    "text.bmp",
                    "5×6 bitmap font digits",
                    "Sample rate readout (kHz).",
                ),
                make_classic_part(
                    nid,
                    "layer",
                    "mono",
                    "ClassicIndicator",
                    r(212, 41, 27, 12),
                    "monoster.bmp",
                    "(29, 0) lit · (29, 12) off",
                    "MONO audio channel badge.",
                ),
                make_classic_part(
                    nid,
                    "layer",
                    "stereo",
                    "ClassicIndicator",
                    r(239, 41, 29, 12),
                    "monoster.bmp",
                    "(0, 0) lit · (0, 12) off",
                    "STEREO audio channel badge.",
                ),
                make_classic_part(
                    nid,
                    "slider",
                    "volume",
                    "ClassicSlider",
                    r(107, 57, 68, 13),
                    "volume.bmp",
                    "28 frames (68×15) y=0..420 · thumb y=422",
                    "Volume slider using 28 pre-baked track frames.",
                ),
                make_classic_part(
                    nid,
                    "slider",
                    "balance",
                    "ClassicSlider",
                    r(177, 57, 38, 13),
                    "balance.bmp",
                    "28 frames (38×15) y=0..420 · thumb y=422",
                    "Left/right balance slider (center = frame 0).",
                ),
                make_classic_part(
                    nid,
                    "togglebutton",
                    "eq.toggle",
                    "ClassicToggle",
                    r(219, 58, 23, 12),
                    "shufrep.bmp",
                    "(0, 61) off · (0, 73) on",
                    "Shows or hides the Equalizer window.",
                ),
                make_classic_part(
                    nid,
                    "togglebutton",
                    "pl.toggle",
                    "ClassicToggle",
                    r(242, 58, 23, 12),
                    "shufrep.bmp",
                    "(23, 61) off · (23, 73) on",
                    "Shows or hides the Playlist Editor window.",
                ),
                make_classic_part(
                    nid,
                    "slider",
                    "posbar",
                    "ClassicSlider",
                    r(16, 72, 248, 10),
                    "posbar.bmp",
                    "track (0,0) 248×10 · thumb (248,0) · down (278,0)",
                    "Main track seek bar (notice 1 px gap at x=277).",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "prev",
                    "ClassicButton",
                    r(16, 88, 23, 18),
                    "cbuttons.bmp",
                    "(0, 0) 23×18 · down (0, 18)",
                    "Previous track button.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "play",
                    "ClassicButton",
                    r(39, 88, 23, 18),
                    "cbuttons.bmp",
                    "(23, 0) 23×18 · down (23, 18)",
                    "Play button.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "pause",
                    "ClassicButton",
                    r(62, 88, 23, 18),
                    "cbuttons.bmp",
                    "(46, 0) 23×18 · down (46, 18)",
                    "Pause button.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "stop",
                    "ClassicButton",
                    r(85, 88, 23, 18),
                    "cbuttons.bmp",
                    "(69, 0) 23×18 · down (69, 18)",
                    "Stop button.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "next",
                    "ClassicButton",
                    r(108, 88, 22, 18),
                    "cbuttons.bmp",
                    "(92, 0) 22×18 · down (92, 18)",
                    "Next track button (22 px wide, not 23).",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "eject",
                    "ClassicButton",
                    r(136, 89, 22, 16),
                    "cbuttons.bmp",
                    "(114, 0) 22×16 · down (114, 16)",
                    "Eject / Open file button (16 px tall, down at y=16).",
                ),
                make_classic_part(
                    nid,
                    "togglebutton",
                    "shuffle",
                    "ClassicToggle",
                    r(164, 89, 47, 15),
                    "shufrep.bmp",
                    "(28, 0) off · (28, 30) on",
                    "Shuffle toggle button.",
                ),
                make_classic_part(
                    nid,
                    "togglebutton",
                    "repeat",
                    "ClassicToggle",
                    r(210, 89, 28, 15),
                    "shufrep.bmp",
                    "(0, 0) off · (0, 30) on",
                    "Repeat toggle button.",
                ),
            ]
        }
        "mainshade" => vec![
            make_classic_part(
                nid,
                "layer",
                "shade.bar",
                "ClassicTitlebar",
                r(0, 0, 275, 14),
                "titlebar.bmp",
                "(27, 29) 275×14 active · (27, 42) inactive",
                "Collapsed 275×14 main windowshade bar.",
            ),
            make_classic_part(
                nid,
                "text",
                "shade.time",
                "ClassicText",
                r(129, 4, 30, 6),
                "text.bmp",
                "5×6 bitmap font",
                "Compact time readout in shade mode.",
            ),
            make_classic_part(
                nid,
                "slider",
                "shade.posbar",
                "ClassicSlider",
                r(226, 4, 17, 7),
                "titlebar.bmp",
                "mini seek thumb inside titlebar.bmp",
                "Mini seek slider in shade mode.",
            ),
            make_classic_part(
                nid,
                "button",
                "unshade",
                "ClassicButton",
                r(254, 3, 9, 9),
                "titlebar.bmp",
                "(0, 27) 9×9",
                "Restore normal 275×116 main window.",
            ),
            make_classic_part(
                nid,
                "button",
                "close",
                "ClassicButton",
                r(264, 3, 9, 9),
                "titlebar.bmp",
                "(18, 0) 9×9",
                "Close window button.",
            ),
        ],
        "equalizer" => {
            let mut parts = vec![
                make_classic_part(
                    nid,
                    "layer",
                    "eq.bg",
                    "ClassicLayer",
                    r(0, 0, 275, 116),
                    "eqmain.bmp",
                    "(0, 0) 275×116",
                    "Equalizer window background.",
                ),
                make_classic_part(
                    nid,
                    "layer",
                    "eq.titlebar",
                    "ClassicTitlebar",
                    r(0, 0, 275, 14),
                    "eqmain.bmp",
                    "(0, 134) active · (0, 149) inactive",
                    "Equalizer titlebar.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "eq.shade",
                    "ClassicButton",
                    r(254, 3, 9, 9),
                    "eqmain.bmp",
                    "(254, 137) 9×9",
                    "Toggle equalizer shade bar.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "eq.close",
                    "ClassicButton",
                    r(264, 3, 9, 9),
                    "eqmain.bmp",
                    "(0, 116) 9×9",
                    "Close equalizer window.",
                ),
                make_classic_part(
                    nid,
                    "togglebutton",
                    "eq.on",
                    "ClassicToggle",
                    r(14, 18, 25, 12),
                    "eqmain.bmp",
                    "(10, 119) off · (69, 119) on",
                    "Enable or bypass the 10-band equalizer.",
                ),
                make_classic_part(
                    nid,
                    "togglebutton",
                    "eq.auto",
                    "ClassicToggle",
                    r(39, 18, 33, 12),
                    "eqmain.bmp",
                    "(35, 119) off · (94, 119) on",
                    "Auto-load equalizer presets per track.",
                ),
                make_classic_part(
                    nid,
                    "eqvis",
                    "eq.graph",
                    "ClassicEqGraph",
                    r(86, 17, 113, 19),
                    "eqmain.bmp",
                    "bg (0, 294) 113×19 · curve from viscolor.txt",
                    "Live 10-band EQ response spline.",
                ),
                make_classic_part(
                    nid,
                    "button",
                    "eq.presets",
                    "ClassicButton",
                    r(217, 18, 44, 12),
                    "eqmain.bmp",
                    "(224, 164) 44×12 · down (224, 176)",
                    "Open equalizer presets menu.",
                ),
                make_classic_part(
                    nid,
                    "slider",
                    "eq.preamp",
                    "ClassicSlider",
                    r(21, 38, 14, 63),
                    "eqmain.bmp",
                    "28 track frames (14×63) + thumb (0, 164)",
                    "Preamp gain slider (-12 dB to +12 dB).",
                ),
            ];
            let freqs = [
                "60hz", "170hz", "310hz", "600hz", "1khz", "3khz", "6khz", "12khz", "14khz",
                "16khz",
            ];
            for (i, freq) in freqs.iter().enumerate() {
                parts.push(make_classic_part(
                    nid,
                    "slider",
                    &format!("eq.{freq}"),
                    "ClassicSlider",
                    r(78 + (i as i32) * 18, 38, 14, 63),
                    "eqmain.bmp",
                    "28 track frames (14×63) + thumb (0, 164)",
                    &format!("Equalizer band {} ({freq}).", i + 1),
                ));
            }
            parts
        }
        "equalizershade" => vec![
            make_classic_part(
                nid,
                "layer",
                "eq.shade.bar",
                "ClassicTitlebar",
                r(0, 0, 275, 14),
                "eq_ex.bmp",
                "(0, 0) 275×14 active · (0, 15) inactive",
                "Collapsed 275×14 equalizer shade bar.",
            ),
            make_classic_part(
                nid,
                "slider",
                "eq.shade.vol",
                "ClassicSlider",
                r(61, 4, 97, 7),
                "eq_ex.bmp",
                "mini volume bar in eq_ex.bmp",
                "Shade-mode volume slider.",
            ),
            make_classic_part(
                nid,
                "slider",
                "eq.shade.bal",
                "ClassicSlider",
                r(164, 4, 42, 7),
                "eq_ex.bmp",
                "mini balance bar in eq_ex.bmp",
                "Shade-mode balance slider.",
            ),
        ],
        "playlist" => vec![
            make_classic_part(
                nid,
                "layer",
                "pl.titlebar",
                "ClassicTitlebar",
                r(0, 0, w, 20),
                "pledit.bmp",
                "tl (0,0) · title (26,0) · fill (127,0) · tr (153,0)",
                "Tiled playlist titlebar (grows in 25 px steps).",
            ),
            make_classic_part(
                nid,
                "button",
                "pl.shade",
                "ClassicButton",
                r(w - 20, 3, 9, 9),
                "pledit.bmp",
                "pressed (62, 42) 9×9 (at x = w-20)",
                "Toggle playlist shade bar.",
            ),
            make_classic_part(
                nid,
                "button",
                "pl.close",
                "ClassicButton",
                r(w - 11, 3, 9, 9),
                "pledit.bmp",
                "pressed (52, 42) 9×9 (at x = w-11)",
                "Close playlist window.",
            ),
            make_classic_part(
                nid,
                "list",
                "pl.tracks",
                "ClassicPlaylist",
                r(12, 20, (w - 32).max(1), (h - 58).max(1)),
                "pledit.txt",
                "[Text] Normal, Current, NormalBG, SelectedBG, Font",
                "Track rows styled by pledit.txt.",
            ),
            make_classic_part(
                nid,
                "slider",
                "pl.scrollbar",
                "ClassicScrollbar",
                r(w - 15, 20, 8, (h - 58).max(1)),
                "pledit.bmp",
                "track (36, 42) 8×29 · thumb (52, 53) 8×18",
                "Vertical playlist scrollbar track & thumb.",
            ),
            make_classic_part(
                nid,
                "group",
                "pl.bottom.left",
                "ClassicControls",
                r(0, (h - 38).max(0), 125, 38),
                "pledit.bmp",
                "(0, 72) 125×38",
                "Bottom-left ADD / REM / SEL / MISC controls.",
            ),
            make_classic_part(
                nid,
                "group",
                "pl.bottom.right",
                "ClassicControls",
                r((w - 150).max(0), (h - 38).max(0), 150, 38),
                "pledit.bmp",
                "(126, 72) 150×38",
                "Bottom-right mini transport, time readout, LIST button & resize grip.",
            ),
        ],
        "playlistshade" => vec![
            make_classic_part(
                nid,
                "layer",
                "pl.shade.bar",
                "ClassicTitlebar",
                r(0, 0, w, 14),
                "pledit.bmp",
                "shade tiles y=42..56",
                "Collapsed 14 px playlist shade bar.",
            ),
            make_classic_part(
                nid,
                "button",
                "pl.unshade",
                "ClassicButton",
                r(w - 20, 3, 9, 9),
                "pledit.bmp",
                "pressed (150, 42) 9×9 (at x = w-20)",
                "Restore full playlist window.",
            ),
            make_classic_part(
                nid,
                "button",
                "pl.close",
                "ClassicButton",
                r(w - 11, 3, 9, 9),
                "pledit.bmp",
                "pressed (52, 42) 9×9 (at x = w-11)",
                "Close playlist window.",
            ),
        ],
        _ => Vec::new(),
    }
}

/// Box-filter downsamples a `@2x` RGBA buffer into its `1×` fallback.
pub fn downsample_2x_to_1x(w2: u32, h2: u32, rgba2: &[u8]) -> (u32, u32, Vec<u8>) {
    let w1 = (w2 / 2).max(1);
    let h1 = (h2 / 2).max(1);
    let mut out = vec![0u8; (w1 * h1 * 4) as usize];
    for y in 0..h1 {
        for x in 0..w1 {
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(w2 - 1);
                    let sy = (y * 2 + dy).min(h2 - 1);
                    let si = ((sy * w2 + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(rgba2[si + c]);
                    }
                    count += 1;
                }
            }
            let di = ((y * w1 + x) * 4) as usize;
            for c in 0..4 {
                out[di + c] = (sum[c] / count) as u8;
            }
        }
    }
    (w1, h1, out)
}

/// Nearest-neighbor upscales a `1×` RGBA buffer to `@2x` as a crisp starting point.
pub fn upscale_1x_to_2x(w1: u32, h1: u32, rgba1: &[u8]) -> (u32, u32, Vec<u8>) {
    let w2 = w1 * 2;
    let h2 = h1 * 2;
    let mut out = vec![0u8; (w2 * h2 * 4) as usize];
    for y in 0..h2 {
        for x in 0..w2 {
            let si = (((y / 2) * w1 + (x / 2)) * 4) as usize;
            let di = ((y * w2 + x) * 4) as usize;
            out[di..di + 4].copy_from_slice(&rgba1[si..si + 4]);
        }
    }
    (w2, h2, out)
}

// ---------------------------------------------------------------------------
// Built-in Templates (including Walkit Modern + HiDPI @2x Starter)

pub struct TemplateEntry {
    pub id: &'static str,
    pub label: &'static str,
}

pub const TEMPLATES: &[TemplateEntry] = &[
    TemplateEntry {
        id: "starter_2x",
        label: "Studio Starter (Modern + walkit @2x)",
    },
    TemplateEntry {
        id: "walkit_modern",
        label: "Walkit Modern (.wal 5-Window)",
    },
    TemplateEntry {
        id: "walkit_classic",
        label: "Walkit Classic (.wsz)",
    },
    TemplateEntry {
        id: "drawer_maki",
        label: "Animated Drawer (MAKI)",
    },
    TemplateEntry {
        id: "minimal",
        label: "Minimal Hello (.wal)",
    },
    TemplateEntry {
        id: "blank_modern",
        label: "Blank Modern (.wal - All Files)",
    },
    TemplateEntry {
        id: "blank_classic",
        label: "Blank Classic (.wsz - All Files)",
    },
];

pub fn load_template(id: &str) -> SkinProject {
    let norm = id.trim().to_ascii_lowercase().replace('-', "_");
    match norm.as_str() {
        "walkit_modern" | "modern" => {
            SkinProject::import_wal("walkit-modern.wal", WALKIT_MODERN_WAL)
                .unwrap_or_else(|_| make_starter_2x())
        }
        "walkit_classic" | "classic" => {
            SkinProject::import_wal("walkit-classic.wsz", WALKIT_CLASSIC_WSZ)
                .unwrap_or_else(|_| make_starter_2x())
        }
        "drawer_maki" | "drawer" => make_drawer_template(),
        "minimal" | "hello" => make_minimal_template(),
        "blank_modern" | "empty_modern" => make_blank_modern_template(),
        "blank_classic" | "empty_classic" => make_blank_classic_template(),
        _ => make_starter_2x(),
    }
}

struct PxBuf {
    w: u32,
    h: u32,
    data: Vec<u8>,
}

impl PxBuf {
    fn new(w: u32, h: u32, fill: [u8; 4]) -> Self {
        let mut data = vec![0u8; (w * h * 4) as usize];
        for px in data.chunks_exact_mut(4) {
            px.copy_from_slice(&fill);
        }
        Self { w, h, data }
    }
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        let x0 = x.max(0) as u32;
        let y0 = y.max(0) as u32;
        let x1 = (x + w).min(self.w as i32).max(0) as u32;
        let y1 = (y + h).min(self.h as i32).max(0) as u32;
        for yy in y0..y1 {
            for xx in x0..x1 {
                let i = ((yy * self.w + xx) * 4) as usize;
                self.data[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    fn bevel(&mut self, x: i32, y: i32, w: i32, h: i32, face: [u8; 4], hi: [u8; 4], lo: [u8; 4]) {
        self.fill(x, y, w, h, face);
        self.fill(x, y, w, 1, hi);
        self.fill(x, y, 1, h, hi);
        self.fill(x, y + h - 1, w, 1, lo);
        self.fill(x + w - 1, y, 1, h, lo);
    }
    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }
    fn to_png(&self) -> Vec<u8> {
        encode_rgba_png(self.w, self.h, &self.data).unwrap_or_default()
    }
}

fn add_density_pair(files: &mut BTreeMap<String, Vec<u8>>, base_path: &str, hi: &PxBuf) {
    let (w1, h1, data1) = downsample_2x_to_1x(hi.w, hi.h, &hi.data);
    files.insert(
        base_path.to_string(),
        encode_rgba_png(w1, h1, &data1).unwrap_or_default(),
    );
    if let Some(p2) = hi_dpi_path(base_path) {
        files.insert(p2, hi.to_png());
    }
}

fn build_generic_button_sprites_2x(files: &mut BTreeMap<String, Vec<u8>>) {
    let hi = [58, 65, 76, 255];
    let lo = [14, 16, 20, 255];
    let btn = [46, 51, 60, 255];
    let btn_h = [60, 68, 80, 255];
    let btn_d = [24, 27, 32, 255];

    // Generic buttons (48x40 @2x -> 24x20 1x)
    for (name, f, h, l) in [
        ("images/btn-normal.png", btn, hi, lo),
        ("images/btn-hover.png", btn_h, [84, 94, 108, 255], lo),
        ("images/btn-down.png", btn_d, lo, hi),
    ] {
        let mut b = PxBuf::new(48, 40, f);
        b.bevel(0, 0, 48, 40, f, h, l);
        add_density_pair(files, name, &b);
    }
}

fn build_starter_sprites_2x() -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let bg = [30, 33, 38, 255];
    let hi = [58, 65, 76, 255];
    let lo = [14, 16, 20, 255];
    let btn = [46, 51, 60, 255];
    let btn_h = [60, 68, 80, 255];
    let btn_d = [24, 27, 32, 255];
    let accent = [45, 212, 191, 255];
    let accent_hi = [94, 234, 212, 255];
    let accent_lo = [20, 128, 116, 255];
    let ink = [226, 232, 240, 255];

    // 48x48 @2x panel (downsamples to 24x24 1x)
    let mut panel = PxBuf::new(48, 48, bg);
    panel.bevel(0, 0, 48, 48, bg, hi, lo);
    panel.bevel(2, 2, 44, 44, bg, [42, 47, 55, 255], [22, 25, 30, 255]);
    add_density_pair(&mut files, "images/panel.png", &panel);

    build_generic_button_sprites_2x(&mut files);

    // Transport buttons drawn natively at @2x (48x40) for crisp vector-like edges!
    let make_transport = |kind: &str, f: [u8; 4], h: [u8; 4], l: [u8; 4], col: [u8; 4]| -> PxBuf {
        let mut b = PxBuf::new(48, 40, f);
        b.bevel(0, 0, 48, 40, f, h, l);
        match kind {
            "play" => {
                for i in 0..10 {
                    b.fill(18 + i, 10 + i, 1, 20 - i * 2, col);
                }
            }
            "pause" => {
                b.fill(16, 10, 6, 20, col);
                b.fill(26, 10, 6, 20, col);
            }
            "stop" => {
                b.fill(16, 12, 16, 16, col);
            }
            "prev" => {
                b.fill(14, 10, 4, 20, col);
                for i in 0..10 {
                    b.fill(30 - i, 10 + i, 1, 20 - i * 2, col);
                }
            }
            "next" => {
                for i in 0..10 {
                    b.fill(16 + i, 10 + i, 1, 20 - i * 2, col);
                }
                b.fill(30, 10, 4, 20, col);
            }
            _ => {}
        }
        b
    };

    for kind in ["prev", "play", "pause", "stop", "next"] {
        add_density_pair(
            &mut files,
            &format!("images/{kind}.png"),
            &make_transport(kind, btn, hi, lo, ink),
        );
        add_density_pair(
            &mut files,
            &format!("images/{kind}-hover.png"),
            &make_transport(kind, btn_h, [84, 94, 108, 255], lo, accent_hi),
        );
        add_density_pair(
            &mut files,
            &format!("images/{kind}-down.png"),
            &make_transport(kind, btn_d, lo, hi, accent),
        );
    }

    // Slider thumbs (24x28 @2x -> 12x14 1x)
    for (name, f, h, l) in [
        ("images/thumb.png", btn, hi, lo),
        ("images/thumb-hover.png", accent, accent_hi, accent_lo),
        ("images/thumb-down.png", accent_lo, lo, accent),
    ] {
        let mut t = PxBuf::new(24, 28, f);
        t.bevel(0, 0, 24, 28, f, h, l);
        t.fill(10, 6, 4, 16, ink);
        add_density_pair(&mut files, name, &t);
    }

    // 4-frame animated pulse (32x128 @2x -> 16x64 1x)
    let mut anim = PxBuf::new(32, 128, [18, 20, 24, 255]);
    for (idx, r) in [4i32, 8, 12, 8].iter().enumerate() {
        let oy = (idx as i32) * 32;
        anim.bevel(
            0,
            oy,
            32,
            32,
            [16, 18, 22, 255],
            [40, 44, 52, 255],
            [10, 12, 15, 255],
        );
        anim.fill(16 - r, oy + 16 - r, r * 2, r * 2, accent);
    }
    add_density_pair(&mut files, "images/pulse.png", &anim);

    files
}

fn make_starter_2x() -> SkinProject {
    let mut files = build_starter_sprites_2x();
    files.insert(
        "skin.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WinampAbstractionLayer version="1.35">
  <skininfo>
    <version>1.0</version>
    <name>Studio Starter (@2x)</name>
    <author>You</author>
  </skininfo>

  <include file="xml/elements.xml" />
  <include file="xml/player.xml" />
  <include file="xml/eq.xml" />
</WinampAbstractionLayer>"#
            .to_vec(),
    );
    files.insert(
        "xml/elements.xml".into(),
        br#"<elements>
  <color id="well" value="12,14,17" />
  <color id="groove" value="44,49,58" />
  <color id="ink" value="224,230,236" />
  <color id="accent" value="45,212,191" />
  <color id="muted" value="120,130,142" />

  <!-- All bitmaps reference 1x paths; walkit automatically uses @2x siblings at scale > 1 -->
  <bitmap id="p.tl" file="images/panel.png" x="0"  y="0"  w="8" h="8" />
  <bitmap id="p.t"  file="images/panel.png" x="8"  y="0"  w="8" h="8" />
  <bitmap id="p.tr" file="images/panel.png" x="16" y="0"  w="8" h="8" />
  <bitmap id="p.l"  file="images/panel.png" x="0"  y="8"  w="8" h="8" />
  <bitmap id="p.m"  file="images/panel.png" x="8"  y="8"  w="8" h="8" />
  <bitmap id="p.r"  file="images/panel.png" x="16" y="8"  w="8" h="8" />
  <bitmap id="p.bl" file="images/panel.png" x="0"  y="16" w="8" h="8" />
  <bitmap id="p.b"  file="images/panel.png" x="8"  y="16" w="8" h="8" />
  <bitmap id="p.br" file="images/panel.png" x="16" y="16" w="8" h="8" />

  <bitmap id="btn.n" file="images/btn-normal.png" />
  <bitmap id="btn.h" file="images/btn-hover.png" />
  <bitmap id="btn.d" file="images/btn-down.png" />

  <bitmap id="prev.n" file="images/prev.png" />
  <bitmap id="prev.h" file="images/prev-hover.png" />
  <bitmap id="prev.d" file="images/prev-down.png" />
  <bitmap id="play.n" file="images/play.png" />
  <bitmap id="play.h" file="images/play-hover.png" />
  <bitmap id="play.d" file="images/play-down.png" />
  <bitmap id="pause.n" file="images/pause.png" />
  <bitmap id="pause.h" file="images/pause-hover.png" />
  <bitmap id="pause.d" file="images/pause-down.png" />
  <bitmap id="stop.n" file="images/stop.png" />
  <bitmap id="stop.h" file="images/stop-hover.png" />
  <bitmap id="stop.d" file="images/stop-down.png" />
  <bitmap id="next.n" file="images/next.png" />
  <bitmap id="next.h" file="images/next-hover.png" />
  <bitmap id="next.d" file="images/next-down.png" />

  <bitmap id="thumb.n" file="images/thumb.png" />
  <bitmap id="thumb.h" file="images/thumb-hover.png" />
  <bitmap id="thumb.d" file="images/thumb-down.png" />
  <bitmap id="pulse.bmp" file="images/pulse.png" />
</elements>"#
            .to_vec(),
    );
    files.insert(
        "xml/player.xml".into(),
        br#"<container id="main" name="Main Window" default_visible="1">
  <layout id="normal" w="320" h="144" minimum_w="260" minimum_h="120" maximum_w="520" maximum_h="220">
    <grid
      id="bg" x="0" y="0" w="0" h="0" relatw="1" relath="1"
      topleft="p.tl" top="p.t" topright="p.tr"
      left="p.l" middle="p.m" right="p.r"
      bottomleft="p.bl" bottom="p.b" bottomright="p.br"
    />

    <text id="brand" x="12" y="7" w="160" h="16" default="WALKIT STUDIO" font="Arial" fontsize="11" bold="1" color="accent" />
    <button id="eq.btn" x="-62" relatx="1" y="5" w="24" h="18" image="btn.n" hoverimage="btn.h" downimage="btn.d" action="EQ_TOGGLE" tooltip="Equalizer" />
    <button id="shd.btn" x="-34" relatx="1" y="5" w="24" h="18" image="btn.n" hoverimage="btn.h" downimage="btn.d" action="SWITCH" param="shade" tooltip="Shade" />

    <rect id="well" x="10" y="28" w="-20" relatw="1" h="48" filled="1" color="well" />
    <vis id="vis" x="16" y="34" w="70" h="36" colorband1="45,212,191" colorbandpeak="224,230,236" colorosc1="45,212,191" />
    <animatedlayer id="pulse" x="92" y="34" w="16" h="16" image="pulse.bmp" speed="180" autoreplay="1" />
    <text id="time" x="114" y="32" w="68" h="18" display="time" font="Arial" fontsize="15" bold="1" color="accent" />
    <text id="info" x="-130" relatx="1" y="35" w="112" h="14" align="right" display="songinfo" font="Arial" fontsize="10" color="muted" />
    <text id="song" x="92" y="54" w="-108" relatw="1" h="16" display="songname" ticker="1" font="Arial" fontsize="12" color="ink" />

    <rect id="seek.g" x="10" y="86" w="-20" relatw="1" h="4" filled="1" color="groove" />
    <slider id="seek" x="10" y="81" w="-20" relatw="1" h="14" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="SEEK" tooltip="Seek" />

    <button id="prev"  x="10"  y="108" w="24" h="20" image="prev.n"  hoverimage="prev.h"  downimage="prev.d"  action="PREV" />
    <button id="play"  x="38"  y="108" w="24" h="20" image="play.n"  hoverimage="play.h"  downimage="play.d"  action="PLAY" />
    <button id="pause" x="66"  y="108" w="24" h="20" image="pause.n" hoverimage="pause.h" downimage="pause.d" action="PAUSE" />
    <button id="stop"  x="94"  y="108" w="24" h="20" image="stop.n"  hoverimage="stop.h"  downimage="stop.d"  action="STOP" />
    <button id="next"  x="122" y="108" w="24" h="20" image="next.n"  hoverimage="next.h"  downimage="next.d"  action="NEXT" />

    <rect id="vol.g" x="-120" relatx="1" y="116" w="100" h="4" filled="1" color="groove" />
    <slider id="vol" x="-120" relatx="1" y="111" w="100" h="14" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="VOLUME" tooltip="Volume" />

    <layer id="sizer" x="-14" relatx="1" y="-14" relaty="1" w="14" h="14" resize="bottomright" />
    <script id="main.script" file="scripts/main.maki" />
  </layout>

  <layout id="shade" w="320" h="30">
    <grid
      id="s.bg" x="0" y="0" w="0" h="0" relatw="1" relath="1"
      topleft="p.tl" top="p.t" topright="p.tr"
      left="p.l" middle="p.m" right="p.r"
      bottomleft="p.bl" bottom="p.b" bottomright="p.br"
    />
    <button id="s.play" x="6" y="5" w="24" h="20" image="play.n" hoverimage="play.h" downimage="play.d" action="PLAY" />
    <button id="s.stop" x="32" y="5" w="24" h="20" image="stop.n" hoverimage="stop.h" downimage="stop.d" action="STOP" />
    <text id="s.song" x="62" y="7" w="168" h="16" display="songname" ticker="1" font="Arial" fontsize="12" color="ink" />
    <text id="s.time" x="234" y="7" w="48" h="16" align="right" display="time" font="Arial" fontsize="12" bold="1" color="accent" />
    <button id="s.norm" x="-30" relatx="1" y="5" w="24" h="20" image="btn.n" hoverimage="btn.h" downimage="btn.d" action="SWITCH" param="normal" tooltip="Normal" />
  </layout>
</container>"#
            .to_vec(),
    );
    files.insert(
        "xml/eq.xml".into(),
        br#"<container id="eq" name="Equalizer" default_visible="1" default_x="0" default_y="152">
  <layout id="normal" w="320" h="108">
    <grid
      id="eq.bg" x="0" y="0" w="0" h="0" relatw="1" relath="1"
      topleft="p.tl" top="p.t" topright="p.tr"
      left="p.l" middle="p.m" right="p.r"
      bottomleft="p.bl" bottom="p.b" bottomright="p.br"
    />
    <text id="eq.title" x="12" y="7" w="120" h="16" default="EQUALIZER" font="Arial" fontsize="11" bold="1" color="accent" />
    <eqvis id="eq.vis" x="12" y="28" w="100" h="64" colorpreamp="224,230,236" colorbandtop="45,212,191" colorbandmid="32,150,136" colorbandbottom="14,52,49" />
    <slider id="eq.1"  x="124" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="1" />
    <slider id="eq.2"  x="142" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="2" />
    <slider id="eq.3"  x="160" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="3" />
    <slider id="eq.4"  x="178" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="4" />
    <slider id="eq.5"  x="196" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="5" />
    <slider id="eq.6"  x="214" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="6" />
    <slider id="eq.7"  x="232" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="7" />
    <slider id="eq.8"  x="250" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="8" />
    <slider id="eq.9"  x="268" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="9" />
    <slider id="eq.10" x="286" y="26" w="14" h="68" orientation="vertical" thumb="thumb.n" hoverthumb="thumb.h" downthumb="thumb.d" action="EQ_BAND" param="10" />
  </layout>
</container>"#
            .to_vec(),
    );
    files.insert(
        "scripts/main.m".into(),
        br#"#include <lib/std.mi>

Global AnimatedLayer pulse;

System.onScriptLoaded() {
  Group g = getScriptGroup();
  pulse = g.findObject("pulse");
  if (getStatus() == 1) pulse.play();
}

System.onPlay() {
  pulse.play();
  debugString("Playback started", 0);
}

System.onPause() {
  pulse.pause();
  debugString("Playback paused", 0);
}

System.onStop() {
  pulse.stop();
  debugString("Playback stopped", 0);
}"#
        .to_vec(),
    );
    SkinProject {
        name: "studio-starter.wal".into(),
        files,
        edited_sources: BTreeSet::new(),
    }
}

fn make_drawer_template() -> SkinProject {
    let mut files = BTreeMap::new();
    build_generic_button_sprites_2x(&mut files);
    files.insert(
        "skin.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WinampAbstractionLayer version="1.35">
  <skininfo>
    <version>1.0</version>
    <name>Animated Drawer</name>
    <author>You</author>
  </skininfo>
  <elements>
    <color id="bg" value="24,27,32" />
    <color id="drawer" value="15,18,23" />
    <color id="accent" value="45,212,191" />
    <color id="ink" value="224,230,236" />
    <bitmap id="btn.n" file="images/btn-normal.png" />
    <bitmap id="btn.h" file="images/btn-hover.png" />
    <bitmap id="btn.d" file="images/btn-down.png" />
  </elements>
  <container id="main" name="Main Window" default_visible="1">
    <layout id="normal" w="280" h="140">
      <rect id="bg" x="0" y="0" w="0" h="0" relatw="1" relath="1" filled="1" color="bg" />
      <group id="drawer" x="12" y="42" w="256" h="84" alpha="0">
        <rect id="d.bg" x="0" y="0" w="0" h="0" relatw="1" relath="1" filled="1" color="drawer" />
        <rect id="d.bd" x="0" y="0" w="0" h="0" relatw="1" relath="1" filled="0" color="accent" />
        <text id="d.txt" x="12" y="14" w="232" h="18" default="Smoothly animated via gotoTarget()" font="Arial" fontsize="12" color="accent" />
        <text id="d.sub" x="12" y="38" w="232" h="18" display="songname" ticker="1" font="Arial" fontsize="11" color="ink" />
      </group>
      <rect id="hdr.bg" x="0" y="0" w="280" h="38" filled="1" color="bg" />
      <button id="btn.slide" x="12" y="9" w="24" h="20" image="btn.n" hoverimage="btn.h" downimage="btn.d" tooltip="Slide drawer" />
      <text id="hdr.txt" x="44" y="11" w="220" h="18" default="Click to slide drawer" font="Arial" fontsize="12" bold="1" color="ink" />
      <script id="drawer.script" file="scripts/main.maki" />
    </layout>
  </container>
</WinampAbstractionLayer>"#
            .to_vec(),
    );
    files.insert(
        "scripts/main.m".into(),
        br#"#include <lib/std.mi>

Global Button slideBtn;
Global Group drawer;
Global Text hdrText;
Global int open;

System.onScriptLoaded() {
  Group g = getScriptGroup();
  slideBtn = g.findObject("btn.slide");
  drawer = g.findObject("drawer");
  hdrText = g.findObject("hdr.txt");
  open = 0;
  drawer.setTargetY(10);
  drawer.setTargetA(0);
  drawer.setTargetSpeed(0.01);
  drawer.gotoTarget();
}

slideBtn.onLeftClick() {
  drawer.cancelTarget();
  drawer.setTargetSpeed(0.35);
  if (open == 0) {
    drawer.setTargetY(44);
    drawer.setTargetA(255);
    hdrText.setText("Drawer open (click to close)");
    open = 1;
  } else {
    drawer.setTargetY(10);
    drawer.setTargetA(0);
    hdrText.setText("Click to slide drawer");
    open = 0;
  }
  drawer.gotoTarget();
}"#
        .to_vec(),
    );
    SkinProject {
        name: "animated-drawer.wal".into(),
        files,
        edited_sources: BTreeSet::new(),
    }
}

fn make_minimal_template() -> SkinProject {
    let mut files = BTreeMap::new();
    files.insert(
        "skin.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WinampAbstractionLayer version="1.35">
  <skininfo>
    <version>1.0</version>
    <name>Minimal Hello</name>
    <author>You</author>
  </skininfo>
  <elements>
    <color id="bg" value="20,23,28" />
    <color id="accent" value="45,212,191" />
    <color id="ink" value="226,232,240" />
  </elements>
  <container id="main" name="Main Window" default_visible="1">
    <layout id="normal" w="280" h="100">
      <rect id="bg" x="0" y="0" w="0" h="0" relatw="1" relath="1" filled="1" color="bg" />
      <rect id="bd" x="0" y="0" w="0" h="0" relatw="1" relath="1" filled="0" color="accent" />
      <text id="hi" x="16" y="20" w="248" h="24" default="Hello, Winamp!" font="Arial" fontsize="18" bold="1" color="accent" />
      <text id="song" x="16" y="54" w="248" h="18" display="songname" ticker="1" font="Arial" fontsize="12" color="ink" />
    </layout>
  </container>
</WinampAbstractionLayer>"#
            .to_vec(),
    );
    SkinProject {
        name: "minimal-hello.wal".into(),
        files,
        edited_sources: BTreeSet::new(),
    }
}

const CLASSIC_VISCOLOR_STARTER: &str = "\
0,0,0          // 0: background
24,24,41       // 1: dot grid
239,49,16      // 2: spectrum top (peak red)
206,41,16      // 3
214,90,0       // 4
214,102,0      // 5
214,115,0      // 6
198,123,8      // 7
222,165,24     // 8
214,181,33     // 9: spectrum mid
189,222,41     // 10
148,222,33     // 11
41,206,16      // 12
50,190,16      // 13
57,181,16      // 14
49,156,8       // 15
41,148,0       // 16
24,132,8       // 17: spectrum bottom
255,255,255    // 18: oscilloscope peak
214,214,222    // 19
181,189,189    // 20
160,170,175    // 21
148,156,165    // 22: oscilloscope base
150,150,150    // 23: peak hold cap
";

const CLASSIC_PLEDIT_STARTER: &str = "\
[Text]
Normal=#00FF00
Current=#FFFFFF
NormalBG=#000000
SelectedBG=#0000C6
Font=Arial
";

const CLASSIC_REGION_STARTER: &str = "\
; Optional Winamp Classic window cutout polygons.
; Tip: In Paint mode, open main.bmp and click 'Region Maker' to generate [Normal] automatically!
; [Normal]
; NumPoints=4
; PointList=0,0, 275,0, 275,116, 0,116
";

fn make_blank_classic_template() -> SkinProject {
    let mut files = BTreeMap::new();
    // Every standard Winamp Classic sprite sheet at its exact canonical dimensions
    const SHEETS: &[(&str, u32, u32)] = &[
        ("main.bmp", 275, 116),
        ("cbuttons.bmp", 136, 36),
        ("titlebar.bmp", 344, 87),
        ("posbar.bmp", 307, 10),
        ("volume.bmp", 68, 433),
        ("balance.bmp", 68, 433),
        ("shufrep.bmp", 92, 85),
        ("text.bmp", 155, 18),
        ("numbers.bmp", 99, 13),
        ("playpaus.bmp", 42, 9),
        ("monoster.bmp", 58, 24),
        ("eqmain.bmp", 275, 315),
        ("eq_ex.bmp", 275, 82),
        ("pledit.bmp", 280, 186),
        ("gen.bmp", 196, 140),
        ("genex.bmp", 110, 42),
        ("video.bmp", 280, 184),
        ("avs.bmp", 102, 82),
    ];

    for &(name, w, h) in SHEETS {
        let mut buf = PxBuf::new(w, h, [28, 33, 42, 255]);
        // Subtle 1px outer guide frame so every sheet is visibly oriented right away
        buf.stroke_rect(0, 0, w as i32, h as i32, [52, 64, 82, 255]);
        if let Ok(bmp) = encode_image_for_path(name, w, h, &buf.data) {
            files.insert(name.to_string(), bmp);
        }
    }

    files.insert(
        "viscolor.txt".into(),
        CLASSIC_VISCOLOR_STARTER.as_bytes().to_vec(),
    );
    files.insert(
        "pledit.txt".into(),
        CLASSIC_PLEDIT_STARTER.as_bytes().to_vec(),
    );
    files.insert(
        "region.txt".into(),
        CLASSIC_REGION_STARTER.as_bytes().to_vec(),
    );
    files.insert(
        "README.txt".into(),
        b"Blank Winamp Classic (.wsz) Skin Skeleton\n=========================================\n\nAll 18 standard Classic BMP sprite sheets + viscolor.txt, pledit.txt, and region.txt are included at their exact Winamp dimensions.\nOpen Paint mode to paint directly inside each pixel zone guide.\n".to_vec(),
    );

    SkinProject {
        name: "blank-classic.wsz".into(),
        files,
        edited_sources: BTreeSet::new(),
    }
}

fn make_blank_modern_template() -> SkinProject {
    let mut files = BTreeMap::new();

    // Clean blank 1x starter PNGs
    let mut bg = PxBuf::new(280, 120, [24, 28, 36, 255]);
    bg.stroke_rect(0, 0, 280, 120, [56, 68, 86, 255]);
    if let Ok(p) = encode_rgba_png(280, 120, &bg.data) {
        files.insert("images/bg.png".into(), p);
    }

    let mut btn = PxBuf::new(24, 20, [42, 52, 66, 255]);
    btn.stroke_rect(0, 0, 24, 20, [92, 224, 184, 255]);
    if let Ok(p) = encode_rgba_png(24, 20, &btn.data) {
        files.insert("images/btn.png".into(), p);
    }

    files.insert(
        "skin.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WinampAbstractionLayer version="1.35">
  <skininfo>
    <version>1.0</version>
    <name>Blank Modern Skin</name>
    <author>You</author>
    <comment>Clean multi-file Modern (.wal) skin skeleton</comment>
  </skininfo>

  <include file="xml/elements.xml" />
  <include file="xml/color-themes.xml" />
  <include file="xml/player.xml" />
  <include file="xml/eq.xml" />
  <include file="xml/pledit.xml" />
</WinampAbstractionLayer>
"#
        .to_vec(),
    );

    files.insert(
        "xml/elements.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WasabiXML>
  <elements>
    <bitmap id="player.bg" file="images/bg.png" gammagroup="Background" />
    <bitmap id="btn.base" file="images/btn.png" gammagroup="Buttons" />
    <color id="skin.bg" value="24,28,36" gammagroup="Background" />
    <color id="skin.accent" value="45,212,191" gammagroup="Display" />
    <color id="skin.text" value="226,232,240" gammagroup="Text" />
  </elements>
</WasabiXML>
"#
        .to_vec(),
    );

    files.insert(
        "xml/color-themes.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WasabiXML>
  <gammaset id="Default">
    <gammagroup id="Background" value="0,0,0" />
    <gammagroup id="Display" value="0,0,0" />
    <gammagroup id="Buttons" value="0,0,0" />
    <gammagroup id="Text" value="0,0,0" />
  </gammaset>
</WasabiXML>
"#
        .to_vec(),
    );

    files.insert(
        "xml/player.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WasabiXML>
  <container id="main" name="Main Window" default_visible="1">
    <layout id="normal" w="280" h="120" background="player.bg">
      <text id="song.title" x="14" y="16" w="252" h="18" display="songname" ticker="1" font="Arial" fontsize="12" color="skin.text" />
      <text id="song.time" x="14" y="40" w="64" h="18" display="time" font="Arial" fontsize="13" bold="1" color="skin.accent" />
      <button id="btn.play" x="14" y="84" w="24" h="20" image="btn.base" action="PLAY" tooltip="Play" />
      <button id="btn.pause" x="44" y="84" w="24" h="20" image="btn.base" action="PAUSE" tooltip="Pause" />
      <button id="btn.stop" x="74" y="84" w="24" h="20" image="btn.base" action="STOP" tooltip="Stop" />
      <script id="main.script" file="scripts/main.maki" />
    </layout>
  </container>
</WasabiXML>
"#
        .to_vec(),
    );

    files.insert(
        "xml/eq.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WasabiXML>
  <container id="eq" name="Equalizer" default_visible="0">
    <layout id="normal" w="280" h="116">
      <rect id="eq.bg" x="0" y="0" w="0" h="0" relatw="1" relath="1" filled="1" color="skin.bg" />
      <text id="eq.hdr" x="12" y="10" w="140" h="16" default="Equalizer" font="Arial" fontsize="12" bold="1" color="skin.accent" />
      <eqvis id="eq.curve" x="12" y="34" w="256" h="64" colorpreamp="226,232,240" colorbandtop="45,212,191" colorbandmid="32,150,136" colorbandbottom="18,64,62" />
    </layout>
  </container>
</WasabiXML>
"#
        .to_vec(),
    );

    files.insert(
        "xml/pledit.xml".into(),
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<WasabiXML>
  <container id="pl" name="Playlist Editor" default_visible="0">
    <layout id="normal" w="280" h="180" minimum_w="240" minimum_h="120">
      <rect id="pl.bg" x="0" y="0" w="0" h="0" relatw="1" relath="1" filled="1" color="skin.bg" />
      <text id="pl.hdr" x="12" y="8" w="160" h="16" default="Playlist" font="Arial" fontsize="12" bold="1" color="skin.accent" />
      <windowholder id="pl.holder" hold="guid:{45F3F7C1-A6F3-4EE6-A15E-125E92FC3F8D}" x="8" y="28" w="-16" h="-36" relatw="1" relath="1" />
    </layout>
  </container>
</WasabiXML>
"#
        .to_vec(),
    );

    files.insert(
        "scripts/main.m".into(),
        br#"#include <lib/std.mi>

Global Text titleText;

System.onScriptLoaded() {
  Group g = getScriptGroup();
  titleText = g.findObject("song.title");
}
"#
        .to_vec(),
    );

    files.insert(
        "README.txt".into(),
        b"Blank Winamp Modern (.wal) Skin Skeleton\n========================================\n\nStructured with skin.xml, xml/elements.xml, xml/color-themes.xml, xml/player.xml, xml/eq.xml, xml/pledit.xml, and scripts/main.m.\n".to_vec(),
    );

    SkinProject {
        name: "blank-modern.wal".into(),
        files,
        edited_sources: BTreeSet::new(),
    }
}
