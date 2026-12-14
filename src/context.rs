// SPDX-License-Identifier: GPL-3.0-or-later

//! Lightweight project-wide XML & MAKI AST/symbol index used by the IDE Code Editor for
//! context-aware inline autocomplete, cross-file `findObject("...")` references, typed
//! `varName.` member completion, and live cursor symbol inspection.

use std::collections::{BTreeSet, HashMap};

use crate::docs_db::{db, maki_db};
use crate::project::SkinProject;

#[derive(Debug, Clone)]
pub struct ObjectSymbol {
    pub id: String,
    pub tag: String,
    pub maki_class: String,
    pub source_file: String,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct BitmapSymbol {
    pub id: String,
    pub file: String,
    pub source_file: String,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct ColorSymbol {
    pub id: String,
    pub value: String,
    pub source_file: String,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct FontSymbol {
    pub id: String,
    pub file: String,
    pub source_file: String,
    pub line: usize,
}

/// Indexed symbols across every XML and asset file in the open `SkinProject`.
#[derive(Debug, Clone, Default)]
pub struct ProjectContext {
    pub bitmaps: Vec<BitmapSymbol>,
    pub colors: Vec<ColorSymbol>,
    pub fonts: Vec<FontSymbol>,
    pub cursors: Vec<String>,
    pub gamma_groups: Vec<String>,
    pub containers: Vec<ObjectSymbol>,
    pub layouts: Vec<ObjectSymbol>,
    pub groupdefs: Vec<ObjectSymbol>,
    pub objects: Vec<ObjectSymbol>,
    pub files: Vec<String>,
}

impl ProjectContext {
    /// Builds a fresh symbol index from all files in `project` (optionally substituting the
    /// live unsaved text of `active_path` so completions reflect edits immediately).
    pub fn build(
        project: &SkinProject,
        active_path: Option<&str>,
        active_text: Option<&str>,
    ) -> Self {
        let mut ctx = Self::default();
        let mut gamma_set: BTreeSet<String> = BTreeSet::new();
        let mut cursor_set: BTreeSet<String> = BTreeSet::new();

        for path in project.files.keys() {
            ctx.files.push(path.clone());
            let lc = path.to_ascii_lowercase();
            if lc.ends_with(".cur") || lc.ends_with(".ani") {
                cursor_set.insert(path.clone());
            }
        }

        for (path, bytes) in &project.files {
            if !path.to_ascii_lowercase().ends_with(".xml") {
                continue;
            }
            let owned;
            let text: &str = match (active_path, active_text) {
                (Some(ap), Some(at)) if ap == path => at,
                _ => {
                    owned = String::from_utf8_lossy(bytes);
                    &owned
                }
            };
            index_xml_file(path, text, &mut ctx, &mut gamma_set, &mut cursor_set);
        }

        ctx.gamma_groups = gamma_set.into_iter().collect();
        ctx.cursors = cursor_set.into_iter().collect();
        ctx
    }

    pub fn find_object(&self, id: &str) -> Option<&ObjectSymbol> {
        self.objects
            .iter()
            .find(|o| o.id.eq_ignore_ascii_case(id))
            .or_else(|| self.layouts.iter().find(|o| o.id.eq_ignore_ascii_case(id)))
            .or_else(|| {
                self.containers
                    .iter()
                    .find(|o| o.id.eq_ignore_ascii_case(id))
            })
    }
}

/// Scans an XML document tag-by-tag (tolerant of incomplete/in-progress edits) and populates `ctx`.
fn index_xml_file(
    path: &str,
    src: &str,
    ctx: &mut ProjectContext,
    gamma_set: &mut BTreeSet<String>,
    cursor_set: &mut BTreeSet<String>,
) {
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
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let tag_line = line;
        // Skip closing, XML declaration, or comment
        if i + 1 >= bytes.len() || matches!(bytes[i + 1], b'/' | b'?' | b'!') {
            i += 1;
            continue;
        }
        // Parse tag name
        let name_start = i + 1;
        let mut name_end = name_start;
        while name_end < bytes.len()
            && (bytes[name_end].is_ascii_alphanumeric()
                || matches!(bytes[name_end], b'_' | b'-' | b':'))
        {
            name_end += 1;
        }
        if name_end == name_start {
            i += 1;
            continue;
        }
        let tag = &src[name_start..name_end];
        let tag_lc = tag.to_ascii_lowercase();

        // Find end of this tag (`>` outside quotes)
        let mut j = name_end;
        let mut in_quote: Option<u8> = None;
        while j < bytes.len() {
            let b = bytes[j];
            if b == b'\n' {
                line += 1;
            }
            if let Some(q) = in_quote {
                if b == q {
                    in_quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                in_quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        let attrs_slice = &src[name_end..j.min(bytes.len())];
        let attrs = parse_xml_attrs(attrs_slice);

        let get = |k: &str| -> Option<&str> {
            attrs
                .iter()
                .find(|(ak, _)| ak.eq_ignore_ascii_case(k))
                .map(|(_, v)| v.as_str())
        };

        if let Some(gg) = get("gammagroup") {
            if !gg.is_empty() {
                gamma_set.insert(gg.to_string());
            }
        }

        match tag_lc.as_str() {
            "bitmap" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    ctx.bitmaps.push(BitmapSymbol {
                        id: id.to_string(),
                        file: get("file").unwrap_or("").to_string(),
                        source_file: path.to_string(),
                        line: tag_line,
                    });
                }
            }
            "color" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    ctx.colors.push(ColorSymbol {
                        id: id.to_string(),
                        value: get("value").unwrap_or("").to_string(),
                        source_file: path.to_string(),
                        line: tag_line,
                    });
                }
            }
            "truetypefont" | "bitmapfont" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    ctx.fonts.push(FontSymbol {
                        id: id.to_string(),
                        file: get("file").unwrap_or("").to_string(),
                        source_file: path.to_string(),
                        line: tag_line,
                    });
                }
            }
            "cursor" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    cursor_set.insert(id.to_string());
                }
            }
            "gammagroup" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    gamma_set.insert(id.to_string());
                }
            }
            "container" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    ctx.containers.push(ObjectSymbol {
                        id: id.to_string(),
                        tag: tag_lc,
                        maki_class: "Container".into(),
                        source_file: path.to_string(),
                        line: tag_line,
                    });
                }
            }
            "layout" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    ctx.layouts.push(ObjectSymbol {
                        id: id.to_string(),
                        tag: tag_lc,
                        maki_class: "Layout".into(),
                        source_file: path.to_string(),
                        line: tag_line,
                    });
                }
            }
            "groupdef" => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    ctx.groupdefs.push(ObjectSymbol {
                        id: id.to_string(),
                        tag: tag_lc,
                        maki_class: "Group".into(),
                        source_file: path.to_string(),
                        line: tag_line,
                    });
                }
            }
            "gammaset"
            | "skininfo"
            | "include"
            | "elements"
            | "winampabstractionlayer"
            | "wasabixml"
            | "sendparams"
            | "hideobject"
            | "showobject"
            | "accelerators"
            | "accelerator"
            | "snappoint"
            | "elementalias"
            | "script"
            | "scripts" => {}
            _ => {
                if let Some(id) = get("id").filter(|s| !s.is_empty()) {
                    let maki_class = db()
                        .modern_element(&tag_lc)
                        .map(|e| e.maki_class.clone())
                        .unwrap_or_else(|| "GuiObject".into());
                    ctx.objects.push(ObjectSymbol {
                        id: id.to_string(),
                        tag: tag_lc,
                        maki_class,
                        source_file: path.to_string(),
                        line: tag_line,
                    });
                }
            }
        }

        i = (j + 1).min(bytes.len());
    }
}

fn parse_xml_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b':'))
        {
            i += 1;
        }
        if i == k_start {
            i += 1;
            continue;
        }
        let key = &s[k_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let q = bytes[i];
        if q == b'"' || q == b'\'' {
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let val = &s[v_start..i];
            out.push((key.to_string(), val.to_string()));
            if i < bytes.len() {
                i += 1;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// XML Cursor Context Analysis

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlCursorCtx {
    /// Typing a tag name right after `<` (e.g. `<re` -> prefix `"re"`).
    TagName {
        prefix: String,
        replace_start: usize,
    },
    /// Typing an attribute name inside `<tag ... ` (e.g. `<rect fi` -> tag `"rect"`, prefix `"fi"`).
    AttrName {
        tag: String,
        prefix: String,
        replace_start: usize,
    },
    /// Typing an attribute value inside `<tag ... attr="..."` (e.g. `action="PL`).
    AttrValue {
        tag: String,
        attr: String,
        prefix: String,
        replace_start: usize,
    },
    /// Cursor is outside any open `<...>` tag.
    Outside,
}

/// Inspects the text immediately preceding `cursor_byte` in an XML file to determine whether
/// the user is typing a `<tag`, an attribute name, or an attribute value.
pub fn analyze_xml_cursor(src: &str, cursor_byte: usize) -> XmlCursorCtx {
    let cursor_byte = cursor_byte.min(src.len());
    let before = &src[..cursor_byte];

    // Find the last `<` not closed by a `>` outside quotes
    let Some(lt) = before.rfind('<') else {
        return XmlCursorCtx::Outside;
    };
    let tail = &before[lt..];
    // Ignore comments, declarations, closing tags
    if tail.starts_with("<!--") || tail.starts_with("<?") || tail.starts_with("</") {
        return XmlCursorCtx::Outside;
    }

    // Walk `tail` tracking quotes to see if `>` already closed the tag
    let bytes = tail.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut last_quote_start: usize = 0;
    for (idx, &b) in bytes.iter().enumerate().skip(1) {
        if let Some(q) = in_quote {
            if b == q {
                in_quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            last_quote_start = idx;
        } else if b == b'>' {
            return XmlCursorCtx::Outside;
        }
    }

    // Extract tag name right after `<`
    let mut name_end = 1;
    while name_end < bytes.len()
        && (bytes[name_end].is_ascii_alphanumeric()
            || matches!(bytes[name_end], b'_' | b'-' | b':'))
    {
        name_end += 1;
    }

    // Still inside the tag name (no whitespace after `<tag`)
    if name_end == bytes.len() {
        return XmlCursorCtx::TagName {
            prefix: tail[1..].to_string(),
            replace_start: lt,
        };
    }

    let tag = tail[1..name_end].to_string();

    // Resilient check: even if an earlier attribute on the same line has an unclosed quote
    // (e.g. `<bitmap id="foo file="im|`), recognize `attr="prefix` directly before the cursor.
    if let Some(q_pos) = tail[name_end..].rfind(['"', '\'']) {
        let abs_q = name_end + q_pos;
        let quote_char = bytes[abs_q];
        let after_q = &tail[abs_q + 1..];
        if !after_q.contains(quote_char as char) && !after_q.contains('>') {
            let before_q = tail[..abs_q].trim_end();
            if let Some(before_eq) = before_q.strip_suffix('=') {
                let attr_part = before_eq.trim_end();
                let attr_start = attr_part
                    .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':')))
                    .map_or(0, |p| p + 1);
                let attr = attr_part[attr_start..].to_string();
                if !attr.is_empty() {
                    return XmlCursorCtx::AttrValue {
                        tag,
                        attr,
                        prefix: after_q.to_string(),
                        replace_start: lt + abs_q + 1,
                    };
                }
            }
        }
    }

    // Inside an attribute value quote: `attr="prefix`
    if in_quote.is_some() {
        let before_q = tail[..last_quote_start].trim_end();
        if let Some(before_eq) = before_q.strip_suffix('=') {
            let attr_part = before_eq.trim_end();
            let attr_start = attr_part
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':')))
                .map_or(0, |p| p + 1);
            let attr = attr_part[attr_start..].to_string();
            let prefix = tail[last_quote_start + 1..].to_string();
            return XmlCursorCtx::AttrValue {
                tag,
                attr,
                prefix,
                replace_start: lt + last_quote_start + 1,
            };
        }
        return XmlCursorCtx::Outside;
    }

    // Otherwise we are in attribute-name position inside `<tag ... `
    let tok_start_in_tail = tail
        .rfind(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .map_or(name_end, |p| p + 1);
    let prefix = tail[tok_start_in_tail..].to_string();
    XmlCursorCtx::AttrName {
        tag,
        prefix,
        replace_start: lt + tok_start_in_tail,
    }
}

// ---------------------------------------------------------------------------
// MAKI Variable/Type Tracker & Cursor Analysis

/// User-declared `Function` inside the active MAKI script.
#[derive(Debug, Clone)]
pub struct MakiFunctionSym {
    pub name: String,
    pub sig: String,
    pub arity: usize,
    pub line: usize,
}

/// Parsed symbol table for the active `.m` MAKI file (`var_name_lc -> MakiClassName`).
#[derive(Debug, Clone, Default)]
pub struct MakiFileContext {
    /// Lowercase variable name -> `(original_name, type_name)`.
    pub vars: HashMap<String, (String, String)>,
    /// Lowercase function name -> function signature & declaration line.
    pub functions: HashMap<String, MakiFunctionSym>,
}

impl MakiFileContext {
    pub fn parse(src: &str, project_ctx: &ProjectContext) -> Self {
        let mut vars: HashMap<String, (String, String)> = HashMap::new();
        let mut functions: HashMap<String, MakiFunctionSym> = HashMap::new();
        vars.insert("system".into(), ("System".into(), "System".into()));

        // Collect known MAKI class names (case-insensitive map -> canonical name)
        let mut class_map: HashMap<String, String> = HashMap::new();
        for c in &maki_db().classes {
            class_map.insert(c.name.to_ascii_lowercase(), c.name.clone());
        }
        for prim in ["int", "float", "double", "boolean", "String"] {
            class_map.insert(prim.to_ascii_lowercase(), prim.to_string());
        }

        // Line-by-line declaration & assignment type extraction (resilient to partial edits)
        for (line_idx, raw_line) in src.lines().enumerate() {
            let line_no = line_idx + 1;
            let line = raw_line.split("//").next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            // Parse `Function [ReturnType] name(Type a, Type b);`
            if let Some(after_fn) = strip_ascii_prefix_ci(line, "function") {
                if after_fn.starts_with(char::is_whitespace) {
                    let rest = after_fn.trim_start();
                    if let (Some(lp), Some(rp)) = (rest.find('('), rest.rfind(')')) {
                        if lp < rp {
                            let head_tokens: Vec<&str> = rest[..lp].split_whitespace().collect();
                            if let Some(&fname) = head_tokens.last() {
                                if !fname.is_empty()
                                    && fname.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                                {
                                    let params_str = rest[lp + 1..rp].trim();
                                    let arity = if params_str.is_empty() {
                                        0
                                    } else {
                                        params_str.split(',').count()
                                    };
                                    let sig = format!("{fname}({params_str})");
                                    functions.insert(
                                        fname.to_ascii_lowercase(),
                                        MakiFunctionSym {
                                            name: fname.to_string(),
                                            sig,
                                            arity,
                                            line: line_no,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
            }

            let stripped = line
                .strip_prefix("Global ")
                .or_else(|| line.strip_prefix("global "))
                .or_else(|| line.strip_prefix("Local "))
                .unwrap_or(line)
                .trim();

            // Check `<Type> <name>[, <name2>][ = ...];`
            let mut parts = stripped.split_whitespace();
            if let Some(first) = parts.next() {
                if let Some(canon_ty) = class_map.get(&first.to_ascii_lowercase()) {
                    let rest = stripped[first.len()..].trim();
                    // Split on `=` first to ignore RHS when listing declared names
                    let lhs = rest.split('=').next().unwrap_or(rest).trim_end_matches(';');
                    for seg in lhs.split(',') {
                        let vname = seg.trim();
                        if !vname.is_empty()
                            && vname.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                            && !vname.contains('(')
                        {
                            vars.insert(
                                vname.to_ascii_lowercase(),
                                (vname.to_string(), canon_ty.clone()),
                            );
                        }
                    }
                }
            }

            // Refine type from `var = ...findObject("xml_id")` if var was declared as GuiObject or Object
            if let Some(eq_idx) = line.find('=') {
                let lhs_word = line[..eq_idx]
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim();
                let rhs = line[eq_idx + 1..].trim();
                if let Some(xml_id) = extract_call_string_arg(rhs, "findobject")
                    .or_else(|| extract_call_string_arg(rhs, "getobject"))
                {
                    if let Some(sym) = project_ctx.find_object(xml_id) {
                        if !lhs_word.is_empty() {
                            let entry = vars
                                .entry(lhs_word.to_ascii_lowercase())
                                .or_insert_with(|| (lhs_word.to_string(), sym.maki_class.clone()));
                            if entry.1 == "GuiObject" || entry.1 == "Object" {
                                entry.1 = sym.maki_class.clone();
                            }
                        }
                    }
                }
            }

            // Function parameters: `obj.onEvent(Type name, Type2 name2)`
            if let (Some(lp), Some(rp)) = (line.find('('), line.rfind(')')) {
                if lp < rp {
                    for param in line[lp + 1..rp].split(',') {
                        let p = param.trim();
                        let mut toks = p.split_whitespace();
                        if let (Some(pty), Some(pname)) = (toks.next(), toks.next()) {
                            if let Some(canon) = class_map.get(&pty.to_ascii_lowercase()) {
                                let clean = pname
                                    .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
                                if !clean.is_empty() {
                                    vars.insert(
                                        clean.to_ascii_lowercase(),
                                        (clean.to_string(), canon.clone()),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        Self { vars, functions }
    }

    pub fn resolve_type(&self, ident: &str) -> Option<&str> {
        if let Some((_, ty)) = self.vars.get(&ident.to_ascii_lowercase()) {
            return Some(ty.as_str());
        }
        // Also allow direct class names like `System.` or `Button.`
        maki_db().class(ident).map(|c| c.name.as_str())
    }
}

fn strip_ascii_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn extract_call_string_arg<'a>(s: &'a str, fn_lc: &str) -> Option<&'a str> {
    let lc = s.to_ascii_lowercase();
    let idx = lc.find(fn_lc)?;
    let after = &s[idx + fn_lc.len()..];
    let lp = after.find('(')?;
    let inside = after[lp + 1..].trim_start();
    let rest = inside.strip_prefix('"')?;
    let end_q = rest.find('"')?;
    Some(&rest[..end_q])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MakiCursorCtx {
    /// Typing a preprocessor directive like `#`, `#inc`, `#def`.
    PreprocessorDirective {
        prefix: String,
        replace_start: usize,
    },
    /// Inside `#include "..."` or `#include <...>`.
    IncludePath {
        prefix: String,
        replace_start: usize,
    },
    /// Inside `findObject("...` / `getObject("...` / `getContainer("...` / `getLayout("...` / `switchToLayout("...` / `newGroup("...`.
    ObjectLookupString {
        func: String,
        prefix: String,
        replace_start: usize,
    },
    /// Right after `receiver.prefix` (e.g. `playBtn.set` or `System.`).
    MemberAccess {
        receiver: String,
        prefix: String,
        replace_start: usize,
    },
    /// Typing a standalone identifier (keyword, class name, variable, function, or bare System method).
    Identifier {
        prefix: String,
        replace_start: usize,
    },
    /// Not in a completable token.
    None,
}

pub fn analyze_maki_cursor(src: &str, cursor_byte: usize) -> MakiCursorCtx {
    let cursor_byte = cursor_byte.min(src.len());
    let before = &src[..cursor_byte];
    let line_start = before.rfind('\n').map_or(0, |p| p + 1);
    let line = &before[line_start..];

    // Ignore inside `//` comments
    if line.contains("//") {
        // Rough check: if `//` appears before any open quote on this line
        if let Some(cpos) = line.find("//") {
            let quotes_before = line[..cpos].bytes().filter(|&b| b == b'"').count();
            if quotes_before % 2 == 0 {
                return MakiCursorCtx::None;
            }
        }
    }

    // Check preprocessor directives (`#include "..."`, `#include <...>`, `#inc`, `#def`)
    let trimmed_start = line.trim_start();
    let leading_ws = line.len() - trimmed_start.len();
    if let Some(after_hash) = trimmed_start.strip_prefix('#') {
        // Inside `#include "..."` or `#include <...>`
        if let Some(after_inc) = strip_ascii_prefix_ci(after_hash, "include") {
            if after_inc.starts_with(char::is_whitespace) {
                let inc_rest = after_inc.trim_start();
                let inc_offset = line.len() - inc_rest.len();
                if let Some(rest_q) = inc_rest.strip_prefix('"') {
                    if !rest_q.contains('"') {
                        return MakiCursorCtx::IncludePath {
                            prefix: rest_q.to_string(),
                            replace_start: line_start + inc_offset + 1,
                        };
                    }
                    return MakiCursorCtx::None;
                }
                if let Some(rest_a) = inc_rest.strip_prefix('<') {
                    if !rest_a.contains('>') {
                        return MakiCursorCtx::IncludePath {
                            prefix: rest_a.to_string(),
                            replace_start: line_start + inc_offset + 1,
                        };
                    }
                    return MakiCursorCtx::None;
                }
            }
        }
        // Typing `#` or `#inc` (no whitespace yet)
        if !after_hash.contains(char::is_whitespace) {
            return MakiCursorCtx::PreprocessorDirective {
                prefix: trimmed_start.to_string(),
                replace_start: line_start + leading_ws,
            };
        }
    }

    // Check if cursor is inside a double-quoted string on the current line
    let quote_count = line.bytes().filter(|&b| b == b'"').count();
    if quote_count % 2 == 1 {
        if let Some(open_q) = line.rfind('"') {
            let before_q = line[..open_q].trim_end();
            if let Some(before_lp) = before_q.strip_suffix('(') {
                let fn_part = before_lp.trim_end();
                let fn_start = fn_part
                    .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .map_or(0, |p| p + 1);
                let func = fn_part[fn_start..].to_ascii_lowercase();
                if matches!(
                    func.as_str(),
                    "findobject"
                        | "getobject"
                        | "getcontainer"
                        | "getlayout"
                        | "switchtolayout"
                        | "newgroup"
                        | "newgroupaslayout"
                        | "setxmlparam"
                ) {
                    return MakiCursorCtx::ObjectLookupString {
                        func,
                        prefix: line[open_q + 1..].to_string(),
                        replace_start: line_start + open_q + 1,
                    };
                }
            }
        }
        return MakiCursorCtx::None;
    }

    // Extract current identifier token
    let tok_start = before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |p| p + 1);
    let prefix = &before[tok_start..];

    // Check for `receiver.prefix`
    if tok_start > 0 && before.as_bytes()[tok_start - 1] == b'.' {
        let dot_pos = tok_start - 1;
        let recv_start = before[..dot_pos]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |p| p + 1);
        let receiver = &before[recv_start..dot_pos];
        if !receiver.is_empty() {
            return MakiCursorCtx::MemberAccess {
                receiver: receiver.to_string(),
                prefix: prefix.to_string(),
                replace_start: tok_start,
            };
        }
    }

    if !prefix.is_empty() {
        return MakiCursorCtx::Identifier {
            prefix: prefix.to_string(),
            replace_start: tok_start,
        };
    }

    MakiCursorCtx::None
}

// ---------------------------------------------------------------------------
// Cursor Symbol Inspector (for Code Editor live Inspector bar + `? Docs`)

#[derive(Debug, Clone)]
pub enum CursorInspectorInfo {
    XmlElement {
        tag: String,
        title: String,
        maki_class: String,
        summary: String,
        attr_hint: Option<(String, String, String)>, // (attr, type, desc)
    },
    MakiClass {
        name: String,
        parent: Option<String>,
        summary: String,
    },
    MakiMember {
        class_name: String,
        sig: String,
        ret: String,
        is_event: bool,
        desc: String,
    },
    XmlObjectRef {
        id: String,
        tag: String,
        maki_class: String,
        source_file: String,
        line: usize,
    },
    MakiLanguage {
        id: String,
        title: String,
        kind: String,
        summary: String,
        extra: Option<String>,
    },
    MakiFunction {
        name: String,
        sig: String,
        line: usize,
    },
}

/// Inspects the symbol currently under the cursor in XML or MAKI so the Code editor can show
/// a live signature/documentation bar and let the user jump to full docs or definitions.
pub fn inspect_symbol_at_cursor(
    is_xml: bool,
    is_maki: bool,
    src: &str,
    cursor_byte: usize,
    project_ctx: &ProjectContext,
    maki_ctx: &MakiFileContext,
) -> Option<CursorInspectorInfo> {
    let cursor_byte = cursor_byte.min(src.len());

    if is_xml {
        // Find enclosing `<tag ...>` around cursor (looking back to `<`, forward to `>`)
        let before = &src[..cursor_byte];
        let lt = before.rfind('<')?;
        let after_lt = &src[lt..];
        if after_lt.starts_with("<!--") || after_lt.starts_with("<?") {
            return None;
        }
        // Make sure cursor isn't past the closing `>` of that tag
        let gt_rel = after_lt.find('>');
        if let Some(gt) = gt_rel {
            if cursor_byte > lt + gt + 1 {
                return None;
            }
        }
        let name_start = if after_lt.starts_with("</") { 2 } else { 1 };
        let bytes = after_lt.as_bytes();
        let mut name_end = name_start;
        while name_end < bytes.len()
            && (bytes[name_end].is_ascii_alphanumeric()
                || matches!(bytes[name_end], b'_' | b'-' | b':'))
        {
            name_end += 1;
        }
        let tag = &after_lt[name_start..name_end];
        if tag.is_empty() {
            return None;
        }
        let elem = db().modern_element(tag)?;

        // Check if cursor is on an attribute name
        let word = word_at_cursor(src, cursor_byte);
        let attr_hint = if !word.is_empty() && !word.eq_ignore_ascii_case(tag) {
            db().attrs_for_tag(tag)
                .into_iter()
                .find(|a| a.name.eq_ignore_ascii_case(&word))
                .map(|a| (a.name, a.ty, a.desc))
        } else {
            None
        };

        return Some(CursorInspectorInfo::XmlElement {
            tag: elem.tag.clone(),
            title: elem.title.clone(),
            maki_class: elem.maki_class.clone(),
            summary: elem.summary.clone(),
            attr_hint,
        });
    }

    if is_maki {
        let line_start = src[..cursor_byte].rfind('\n').map_or(0, |p| p + 1);
        let line_end = src[cursor_byte..]
            .find('\n')
            .map_or(src.len(), |p| cursor_byte + p);
        let line = &src[line_start..line_end];
        let rel = cursor_byte - line_start;

        // Check `#include "..."` / `#include <...>` or `#define` preprocessor line
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            if let Some(after_inc) = strip_ascii_prefix_ci(trimmed, "#include") {
                if after_inc.is_empty() || after_inc.starts_with(char::is_whitespace) {
                    if let Some(doc) = maki_db()
                        .language
                        .iter()
                        .find(|l| l.id.eq_ignore_ascii_case("#include"))
                    {
                        // Check if cursor is on a specific standard header like `lib/std.mi`
                        let extra = doc
                            .items
                            .iter()
                            .find(|it| {
                                line.to_ascii_lowercase()
                                    .contains(&it.name.to_ascii_lowercase())
                            })
                            .map(|it| format!("{}: {}", it.name, it.desc));
                        return Some(CursorInspectorInfo::MakiLanguage {
                            id: doc.id.clone(),
                            title: doc.title.clone(),
                            kind: doc.kind.clone(),
                            summary: doc.summary.clone(),
                            extra,
                        });
                    }
                }
            } else if strip_ascii_prefix_ci(trimmed, "#define").is_some()
                || strip_ascii_prefix_ci(trimmed, "#ifdef").is_some()
                || strip_ascii_prefix_ci(trimmed, "#ifndef").is_some()
                || strip_ascii_prefix_ci(trimmed, "#else").is_some()
                || strip_ascii_prefix_ci(trimmed, "#endif").is_some()
            {
                if let Some(doc) = maki_db()
                    .language
                    .iter()
                    .find(|l| l.id.eq_ignore_ascii_case("#define"))
                {
                    return Some(CursorInspectorInfo::MakiLanguage {
                        id: doc.id.clone(),
                        title: doc.title.clone(),
                        kind: doc.kind.clone(),
                        summary: doc.summary.clone(),
                        extra: Some(doc.syntax.clone()),
                    });
                }
            }
        }

        // Check if cursor is inside a `"xml_id"` string passed to findObject / getContainer
        if let (Some(lq), Some(rq_rel)) = (line[..rel].rfind('"'), line[rel..].find('"')) {
            let quoted = &line[lq + 1..rel + rq_rel];
            if !quoted.is_empty() {
                if let Some(sym) = project_ctx.find_object(quoted) {
                    return Some(CursorInspectorInfo::XmlObjectRef {
                        id: sym.id.clone(),
                        tag: sym.tag.clone(),
                        maki_class: sym.maki_class.clone(),
                        source_file: sym.source_file.clone(),
                        line: sym.line,
                    });
                }
            }
        }

        // Check word under cursor (and whether it's preceded by `receiver.`)
        let (ws, we) = word_bounds_at_cursor(src, cursor_byte);
        let word = &src[ws..we];
        if word.is_empty() {
            return None;
        }

        // MAKI language keyword (`Global`, `Function`, `complete`)
        if word.eq_ignore_ascii_case("global") || word.eq_ignore_ascii_case("function") {
            if let Some(doc) = maki_db()
                .language
                .iter()
                .find(|l| l.id.eq_ignore_ascii_case(word))
            {
                return Some(CursorInspectorInfo::MakiLanguage {
                    id: doc.id.clone(),
                    title: doc.title.clone(),
                    kind: doc.kind.clone(),
                    summary: doc.summary.clone(),
                    extra: Some(doc.syntax.clone()),
                });
            }
        }

        // Local user-declared Function in this script
        if let Some(func) = maki_ctx.functions.get(&word.to_ascii_lowercase()) {
            return Some(CursorInspectorInfo::MakiFunction {
                name: func.name.clone(),
                sig: func.sig.clone(),
                line: func.line,
            });
        }

        if ws > 0 && src.as_bytes()[ws - 1] == b'.' {
            let dot = ws - 1;
            let rs = src[..dot]
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map_or(0, |p| p + 1);
            let recv = &src[rs..dot];
            let cls_hint = maki_ctx.resolve_type(recv);
            if let Some((cls_name, mem)) = maki_db().find_member(cls_hint, word) {
                return Some(CursorInspectorInfo::MakiMember {
                    class_name: cls_name.to_string(),
                    sig: mem.sig.clone(),
                    ret: mem.ret.clone(),
                    is_event: mem.is_event,
                    desc: mem.desc.clone(),
                });
            }
        }

        // Direct class name or variable name
        if let Some(ty) = maki_ctx.resolve_type(word) {
            if let Some(cls) = maki_db().class(ty) {
                return Some(CursorInspectorInfo::MakiClass {
                    name: cls.name.clone(),
                    parent: cls.parent.clone(),
                    summary: cls.summary.clone(),
                });
            }
        }

        // Bare System method/event
        if let Some((cls_name, mem)) = maki_db().find_member(Some("System"), word) {
            return Some(CursorInspectorInfo::MakiMember {
                class_name: cls_name.to_string(),
                sig: mem.sig.clone(),
                ret: mem.ret.clone(),
                is_event: mem.is_event,
                desc: mem.desc.clone(),
            });
        }
    }

    None
}

fn word_bounds_at_cursor(src: &str, cursor_byte: usize) -> (usize, usize) {
    let bytes = src.as_bytes();
    let mut s = cursor_byte.min(bytes.len());
    while s > 0
        && (bytes[s - 1].is_ascii_alphanumeric() || matches!(bytes[s - 1], b'_' | b'-' | b':'))
    {
        s -= 1;
    }
    let mut e = cursor_byte.min(bytes.len());
    while e < bytes.len()
        && (bytes[e].is_ascii_alphanumeric() || matches!(bytes[e], b'_' | b'-' | b':'))
    {
        e += 1;
    }
    (s, e)
}

fn word_at_cursor(src: &str, cursor_byte: usize) -> String {
    let (s, e) = word_bounds_at_cursor(src, cursor_byte);
    src[s..e].to_string()
}

/// Computes smart auto-indentation when pressing Enter at `cursor_byte`.
/// Preserves the current line's leading indentation, and adds 2 spaces when the line
/// ends with `{` or an unclosed XML opening tag `<tag ...>` (not `/>` or `</...>`).
pub fn compute_enter_indent(src: &str, cursor_byte: usize, is_xml: bool, is_maki: bool) -> String {
    let cursor_byte = cursor_byte.min(src.len());
    let line_start = src[..cursor_byte].rfind('\n').map_or(0, |p| p + 1);
    let cur_line = &src[line_start..cursor_byte];
    let base_indent: String = cur_line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let trimmed = cur_line.trim_end();

    let extra = if is_maki && trimmed.ends_with('{') {
        "  "
    } else if is_xml
        && trimmed.ends_with('>')
        && !trimmed.ends_with("/>")
        && !trimmed.ends_with("-->")
        && !trimmed.ends_with("?>")
    {
        // Only indent deeper if the last `<...>` on this line is an opening tag, not `</tag>`
        if let Some(lt) = trimmed.rfind('<') {
            let tag_slice = &trimmed[lt..];
            if !tag_slice.starts_with("</") {
                "  "
            } else {
                ""
            }
        } else {
            ""
        }
    } else {
        ""
    };

    format!("{base_indent}{extra}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::load_template;

    #[test]
    fn minimal_template_has_no_unrelated_sprites() {
        let proj = load_template("minimal");
        assert_eq!(proj.files.len(), 1);
        assert!(proj.files.contains_key("skin.xml"));
        assert!(!proj.files.contains_key("images/pulse.png"));
    }

    #[test]
    fn blank_templates_contain_all_expected_files_and_build() {
        let classic = load_template("blank_classic");
        assert!(classic.is_classic());
        assert!(classic.files.contains_key("main.bmp"));
        assert!(classic.files.contains_key("cbuttons.bmp"));
        assert!(classic.files.contains_key("viscolor.txt"));
        assert!(classic.files.contains_key("pledit.txt"));
        assert!(classic.files.contains_key("region.txt"));
        assert!(classic.files.contains_key("README.txt"));
        assert!(classic.build_runtime_files().is_ok());

        let modern = load_template("blank_modern");
        assert!(!modern.is_classic());
        assert!(modern.files.contains_key("skin.xml"));
        assert!(modern.files.contains_key("xml/elements.xml"));
        assert!(modern.files.contains_key("xml/color-themes.xml"));
        assert!(modern.files.contains_key("xml/player.xml"));
        assert!(modern.files.contains_key("scripts/main.m"));
        assert!(modern.files.contains_key("README.txt"));
        assert!(modern.build_runtime_files().is_ok());
    }

    #[test]
    fn walkit_classic_supports_all_classic_features_and_cursors() {
        let proj = load_template("walkit_classic");
        assert!(proj.is_classic());
        for required in [
            "video.bmp",
            "avs.bmp",
            "region.txt",
            "pledit.txt",
            "viscolor.txt",
            "README.txt",
        ] {
            assert!(proj.files.contains_key(required), "missing {required}");
        }
        let cursors = proj.cursor_files();
        assert_eq!(cursors.len(), 24, "expected all 24 Classic .cur slots");
        for c in &cursors {
            let bytes = proj.files.get(c).unwrap();
            let decoded = walkit::classic::cursor::decode(bytes)
                .unwrap_or_else(|| panic!("cursor {c} failed to decode"));
            assert!(!decoded.frames.is_empty(), "cursor {c} has 0 frames");
        }
        // Verify animated RIFF .ani cursors decode multi-frame
        let psize = walkit::classic::cursor::decode(proj.files.get("psize.cur").unwrap()).unwrap();
        assert_eq!(psize.frames.len(), 4);
        assert_eq!(psize.steps.len(), 4);
        let tbar =
            walkit::classic::cursor::decode(proj.files.get("titlebar.cur").unwrap()).unwrap();
        assert_eq!(tbar.frames.len(), 4);
    }

    #[test]
    fn project_file_rename_delete_and_2x_undo() {
        let mut proj = load_template("starter_2x");
        let (base, has_1x, has_2x) = proj
            .image_asset_pairs()
            .into_iter()
            .find(|(_, a, b)| *a && *b)
            .expect("starter_2x has at least one 1x+@2x pair");
        assert!(has_1x && has_2x);
        let hi = crate::project::hi_dpi_path(&base).unwrap();

        // Remove @2x and restore
        let removed = proj.remove_hi_dpi(&base).expect("has @2x");
        assert!(!proj.files.contains_key(&hi));
        proj.files.insert(removed.0, removed.1);
        assert!(proj.files.contains_key(&hi));

        // Rename 1x moves both 1x and @2x
        proj.rename_file(&base, "images/renamed-v2.png").unwrap();
        assert!(!proj.files.contains_key(&base));
        assert!(!proj.files.contains_key(&hi));
        assert!(proj.files.contains_key("images/renamed-v2.png"));
        assert!(proj.files.contains_key("images/renamed-v2@2x.png"));

        // Delete with include_hi_dpi removes both
        assert!(proj.delete_file("images/renamed-v2.png", true));
        assert!(!proj.files.contains_key("images/renamed-v2.png"));
        assert!(!proj.files.contains_key("images/renamed-v2@2x.png"));
    }

    #[test]
    fn xml_and_maki_ide_context_analysis() {
        let proj = load_template("blank_modern");
        let pctx = ProjectContext::build(&proj, None, None);
        assert!(pctx.find_object("btn.play").is_some());
        assert_eq!(pctx.find_object("btn.play").unwrap().maki_class, "Button");
        assert!(pctx.bitmaps.iter().any(|b| b.id == "player.bg"));

        // XML tag / attr / attr-value cursor analysis
        let xml = "<rect id=\"x\" fi";
        assert_eq!(
            analyze_xml_cursor(xml, xml.len()),
            XmlCursorCtx::AttrName {
                tag: "rect".into(),
                prefix: "fi".into(),
                replace_start: 13
            }
        );
        let xml2 = "<button action=\"PL";
        assert_eq!(
            analyze_xml_cursor(xml2, xml2.len()),
            XmlCursorCtx::AttrValue {
                tag: "button".into(),
                attr: "action".into(),
                prefix: "PL".into(),
                replace_start: 16
            }
        );

        // MAKI findObject cross-reference & typed member completion
        let maki =
            "Global Button playBtn;\nSystem.onScriptLoaded() {\n  playBtn = g.findObject(\"btn.";
        let mctx = MakiFileContext::parse(maki, &pctx);
        assert_eq!(mctx.resolve_type("playBtn"), Some("Button"));
        assert_eq!(
            analyze_maki_cursor(maki, maki.len()),
            MakiCursorCtx::ObjectLookupString {
                func: "findobject".into(),
                prefix: "btn.".into(),
                replace_start: maki.len() - 4,
            }
        );
        let maki_dot = "Global Button playBtn;\nplayBtn.set";
        assert_eq!(
            analyze_maki_cursor(maki_dot, maki_dot.len()),
            MakiCursorCtx::MemberAccess {
                receiver: "playBtn".into(),
                prefix: "set".into(),
                replace_start: maki_dot.len() - 3,
            }
        );

        // Smart auto-indent on Enter
        assert_eq!(
            compute_enter_indent("  <layout id=\"n\">", 17, true, false),
            "    "
        );
        assert_eq!(
            compute_enter_indent("  <rect id=\"r\" />", 17, true, false),
            "  "
        );
        assert_eq!(
            compute_enter_indent("  if (x == 1) {", 15, false, true),
            "    "
        );
    }

    #[test]
    fn xml_with_utf8_bom_and_non_ascii_does_not_panic() {
        let mut proj = load_template("minimal");
        let bom_xml = "\u{FEFF}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
            <!-- © 2026 Winamp™ café 日本語 -->\n\
            <WinampAbstractionLayer version=\"1.3\">\n\
              <elements>\n\
                <bitmap id=\"bg.café\" file=\"img/bg.png\" />\n\
              </elements>\n\
              <container id=\"main\" name=\"Main ©\">\n\
                <layout id=\"normal\" w=\"200\" h=\"100\">\n\
                  <text id=\"title\" default=\"Café © 100%\" />\n\
                </layout>\n\
              </container>\n\
            </WinampAbstractionLayer>\n";
        proj.files
            .insert("skin.xml".into(), bom_xml.as_bytes().to_vec());
        let ctx = ProjectContext::build(&proj, None, None);
        assert!(ctx.bitmaps.iter().any(|b| b.id == "bg.café"));
        assert!(ctx.objects.iter().any(|o| o.id == "title"));
        // Validate scanner must not panic on UTF-8 BOM / non-ASCII either
        let _issues = proj.validate();
    }
}
