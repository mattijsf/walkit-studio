// SPDX-License-Identifier: GPL-3.0-or-later

//! Pure-Rust context-aware XML and MAKI completion engine backed by `ProjectContext`
//! and the embedded `spec/skin-docs.json` + `spec/maki-docs.json` databases.

use crate::context::{
    analyze_maki_cursor, analyze_xml_cursor, MakiCursorCtx, MakiFileContext, ProjectContext,
    XmlCursorCtx,
};
use crate::docs_db::{db, maki_db};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeLang {
    Xml,
    Maki,
    Plain,
}

impl CodeLang {
    pub fn from_path(path: &str) -> Self {
        let lc = path.to_ascii_lowercase();
        if lc.ends_with(".xml") {
            Self::Xml
        } else if lc.ends_with(".m") || lc.ends_with(".mi") {
            Self::Maki
        } else {
            Self::Plain
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompletionItem {
    pub label: String,
    pub insert: String,
    pub kind: String,
    pub desc: String,
    /// Optional cursor offset back from end of `insert` (e.g. place cursor inside `""` or `()`).
    pub cursor_back: usize,
}

// ---------------------------------------------------------------------------
// Context-Aware XML & MAKI Completion Engine

pub fn compute_xml_completions(
    src: &str,
    cursor_byte: usize,
    explicit: bool,
    project_ctx: &ProjectContext,
) -> (Vec<CompletionItem>, usize) {
    let ctx = analyze_xml_cursor(src, cursor_byte);
    let mut out = Vec::new();
    match ctx {
        XmlCursorCtx::TagName {
            prefix,
            replace_start,
        } => {
            let q = prefix.to_ascii_lowercase();
            for el in &db().modern_elements {
                let tlc = el.tag.to_ascii_lowercase();
                if q.is_empty() || tlc.starts_with(&q) || tlc.contains(&q) {
                    let is_block = matches!(
                        tlc.as_str(),
                        "container"
                            | "layout"
                            | "group"
                            | "groupdef"
                            | "cfggroup"
                            | "elements"
                            | "gammaset"
                            | "skininfo"
                            | "scripts"
                            | "groupxfade"
                            | "tabsheet"
                            | "accelerators"
                            | "winampabstractionlayer"
                            | "wasabixml"
                    );
                    let (insert, back) = if is_block {
                        (
                            format!("<{} id=\"\">\n  \n</{}>", el.tag, el.tag),
                            el.tag.len() + 4,
                        )
                    } else if tlc == "include" || tlc == "script" {
                        (format!("<{} file=\"\" />", el.tag), 4)
                    } else if tlc == "bitmap" || tlc == "truetypefont" || tlc == "bitmapfont" {
                        (format!("<{} id=\"\" file=\"\" />", el.tag), 12)
                    } else if tlc == "color" {
                        ("<color id=\"\" value=\"45,212,191\" />".to_string(), 22)
                    } else if tlc == "rect" {
                        (
                            "<rect id=\"\" x=\"0\" y=\"0\" w=\"100\" h=\"40\" filled=\"1\" color=\"\" />"
                                .to_string(),
                            48,
                        )
                    } else {
                        (format!("<{} id=\"\" />", el.tag), 4)
                    };
                    out.push(CompletionItem {
                        label: format!("<{}>", el.tag),
                        insert,
                        kind: el.category.clone(),
                        desc: format!("{}: {}", el.title, el.summary),
                        cursor_back: back,
                    });
                }
            }
            // Prioritize prefix matches first
            out.sort_by_key(|it| {
                let l = it.label.trim_start_matches('<').to_ascii_lowercase();
                if l.starts_with(&q) {
                    0
                } else {
                    1
                }
            });
            out.truncate(18);
            (out, replace_start)
        }
        XmlCursorCtx::AttrName {
            tag,
            prefix,
            replace_start,
        } => {
            if !explicit && prefix.is_empty() {
                // Only auto-open on space if explicit Ctrl+Space, or once user starts typing an attr letter
                return (Vec::new(), replace_start);
            }
            let q = prefix.to_ascii_lowercase();
            for a in db().attrs_for_tag(&tag) {
                let nlc = a.name.to_ascii_lowercase();
                if q.is_empty() || nlc.starts_with(&q) || nlc.contains(&q) {
                    out.push(CompletionItem {
                        label: a.name.clone(),
                        insert: format!("{}=\"\"", a.name),
                        kind: a.ty.clone(),
                        desc: a.desc.clone(),
                        cursor_back: 1,
                    });
                }
            }
            out.sort_by_key(|it| {
                if it.label.to_ascii_lowercase().starts_with(&q) {
                    0
                } else {
                    1
                }
            });
            out.truncate(18);
            (out, replace_start)
        }
        XmlCursorCtx::AttrValue {
            tag,
            attr,
            prefix,
            replace_start,
        } => {
            let q = prefix.to_ascii_lowercase();
            let attr_lc = attr.to_ascii_lowercase();
            let tag_lc = tag.to_ascii_lowercase();

            if matches!(attr_lc.as_str(), "action" | "dblclickaction") {
                for a in &db().actions {
                    if q.is_empty() || a.name.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: a.name.clone(),
                            insert: a.name.clone(),
                            kind: "Action".into(),
                            desc: a.desc.clone(),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "display" {
                for d in &db().text_displays {
                    if q.is_empty() || d.name.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: d.name.clone(),
                            insert: d.name.clone(),
                            kind: "Display".into(),
                            desc: d.desc.clone(),
                            cursor_back: 0,
                        });
                    }
                }
            } else if matches!(attr_lc.as_str(), "hold")
                || (attr_lc == "param" && matches!(tag_lc.as_str(), "component" | "windowholder"))
            {
                for g in &db().component_guids {
                    if q.is_empty()
                        || g.name.to_ascii_lowercase().contains(&q)
                        || g.guid.to_ascii_lowercase().contains(&q)
                    {
                        out.push(CompletionItem {
                            label: g.guid.clone(),
                            insert: g.guid.clone(),
                            kind: "GUID".into(),
                            desc: g.name.clone(),
                            cursor_back: 0,
                        });
                    }
                }
            } else if matches!(
                attr_lc.as_str(),
                "image"
                    | "hoverimage"
                    | "downimage"
                    | "activeimage"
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
                    | "normal"
                    | "hover"
                    | "down"
                    | "bitmap"
            ) {
                for b in &project_ctx.bitmaps {
                    if q.is_empty() || b.id.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: b.id.clone(),
                            insert: b.id.clone(),
                            kind: "Bitmap".into(),
                            desc: format!("{} ({}:{})", b.file, b.source_file, b.line),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc.contains("color") {
                for c in &project_ctx.colors {
                    if q.is_empty() || c.id.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: c.id.clone(),
                            insert: c.id.clone(),
                            kind: "Color".into(),
                            desc: format!("RGB({}) - {}:{}", c.value, c.source_file, c.line),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "font" {
                for f in &project_ctx.fonts {
                    if q.is_empty() || f.id.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: f.id.clone(),
                            insert: f.id.clone(),
                            kind: "Font".into(),
                            desc: format!("{} ({}:{})", f.file, f.source_file, f.line),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "gammagroup" {
                for g in &project_ctx.gamma_groups {
                    if q.is_empty() || g.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: g.clone(),
                            insert: g.clone(),
                            kind: "GammaGroup".into(),
                            desc: "Project color theme gamma group".into(),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "cursor" {
                for c in &project_ctx.cursors {
                    if q.is_empty() || c.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: c.clone(),
                            insert: c.clone(),
                            kind: "Cursor".into(),
                            desc: "Project cursor asset / id".into(),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "file" {
                for f in &project_ctx.files {
                    let flc = f.to_ascii_lowercase();
                    let ok = match tag_lc.as_str() {
                        "include" => flc.ends_with(".xml"),
                        "script" => flc.ends_with(".maki") || flc.ends_with(".m"),
                        "bitmap" | "bitmapfont" => flc.ends_with(".png") || flc.ends_with(".bmp"),
                        "truetypefont" => flc.ends_with(".ttf") || flc.ends_with(".otf"),
                        "cursor" => flc.ends_with(".cur") || flc.ends_with(".ani"),
                        _ => true,
                    };
                    if ok && (q.is_empty() || flc.contains(&q)) {
                        let insert = if tag_lc == "script" && flc.ends_with(".m") {
                            format!("{}maki", &f[..f.len() - 1])
                        } else {
                            f.clone()
                        };
                        out.push(CompletionItem {
                            label: insert.clone(),
                            insert,
                            kind: "File".into(),
                            desc: format!("Project asset ({f})"),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "target" {
                for o in &project_ctx.objects {
                    if q.is_empty() || o.id.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: o.id.clone(),
                            insert: o.id.clone(),
                            kind: format!("<{}>", o.tag),
                            desc: format!("{}:{}", o.source_file, o.line),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "id" && tag_lc == "group" {
                for g in &project_ctx.groupdefs {
                    if q.is_empty() || g.id.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: g.id.clone(),
                            insert: g.id.clone(),
                            kind: "groupdef".into(),
                            desc: format!(
                                "Instantiate <groupdef> from {}:{}",
                                g.source_file, g.line
                            ),
                            cursor_back: 0,
                        });
                    }
                }
            } else if attr_lc == "param" {
                for l in project_ctx
                    .layouts
                    .iter()
                    .chain(project_ctx.containers.iter())
                {
                    if q.is_empty() || l.id.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: l.id.clone(),
                            insert: l.id.clone(),
                            kind: format!("<{}>", l.tag),
                            desc: format!("{}:{}", l.source_file, l.line),
                            cursor_back: 0,
                        });
                    }
                }
            }
            out.truncate(18);
            (out, replace_start)
        }
        XmlCursorCtx::Outside => (Vec::new(), cursor_byte),
    }
}

pub fn compute_maki_completions(
    src: &str,
    cursor_byte: usize,
    explicit: bool,
    project_ctx: &ProjectContext,
    maki_ctx: &MakiFileContext,
) -> (Vec<CompletionItem>, usize) {
    let ctx = analyze_maki_cursor(src, cursor_byte);
    let mut out = Vec::new();
    match ctx {
        MakiCursorCtx::ObjectLookupString {
            func,
            prefix,
            replace_start,
        } => {
            let q = prefix.to_ascii_lowercase();
            match func.as_str() {
                "getcontainer" => {
                    for c in &project_ctx.containers {
                        if q.is_empty() || c.id.to_ascii_lowercase().contains(&q) {
                            out.push(CompletionItem {
                                label: c.id.clone(),
                                insert: c.id.clone(),
                                kind: "<container>".into(),
                                desc: format!("Container in {}:{}", c.source_file, c.line),
                                cursor_back: 0,
                            });
                        }
                    }
                }
                "getlayout" | "switchtolayout" => {
                    for l in &project_ctx.layouts {
                        if q.is_empty() || l.id.to_ascii_lowercase().contains(&q) {
                            out.push(CompletionItem {
                                label: l.id.clone(),
                                insert: l.id.clone(),
                                kind: "<layout>".into(),
                                desc: format!("Layout in {}:{}", l.source_file, l.line),
                                cursor_back: 0,
                            });
                        }
                    }
                }
                "newgroup" | "newgroupaslayout" => {
                    for g in &project_ctx.groupdefs {
                        if q.is_empty() || g.id.to_ascii_lowercase().contains(&q) {
                            out.push(CompletionItem {
                                label: g.id.clone(),
                                insert: g.id.clone(),
                                kind: "<groupdef>".into(),
                                desc: format!("GroupDef in {}:{}", g.source_file, g.line),
                                cursor_back: 0,
                            });
                        }
                    }
                }
                "setxmlparam" => {
                    for a in &db().global_gui_attrs {
                        if q.is_empty() || a.name.to_ascii_lowercase().contains(&q) {
                            out.push(CompletionItem {
                                label: a.name.clone(),
                                insert: a.name.clone(),
                                kind: a.ty.clone(),
                                desc: a.desc.clone(),
                                cursor_back: 0,
                            });
                        }
                    }
                }
                _ => {
                    // findObject("...") / getObject("...") - suggest ALL XML widgets, layouts, containers!
                    for o in project_ctx
                        .objects
                        .iter()
                        .chain(project_ctx.layouts.iter())
                        .chain(project_ctx.containers.iter())
                    {
                        if q.is_empty()
                            || o.id.to_ascii_lowercase().contains(&q)
                            || o.tag.to_ascii_lowercase().contains(&q)
                        {
                            out.push(CompletionItem {
                                label: o.id.clone(),
                                insert: o.id.clone(),
                                kind: format!("<{}> · {}", o.tag, o.maki_class),
                                desc: format!("Defined in {}:{}", o.source_file, o.line),
                                cursor_back: 0,
                            });
                        }
                    }
                }
            }
            out.truncate(20);
            (out, replace_start)
        }
        MakiCursorCtx::MemberAccess {
            receiver,
            prefix,
            replace_start,
        } => {
            let q = prefix.to_ascii_lowercase();
            let resolved_cls = maki_ctx.resolve_type(&receiver).unwrap_or("GuiObject");
            let members = maki_db().members_for_class(resolved_cls);
            for (owner_cls, m) in members {
                let nlc = m.name.to_ascii_lowercase();
                let slc = m.sig.to_ascii_lowercase();
                if q.is_empty() || nlc.starts_with(&q) || slc.contains(&q) {
                    let (insert, back) = if m.is_event {
                        (format!("{} {{\n  \n}}", m.sig), 2)
                    } else if m.arity == 0 {
                        (m.sig.clone(), 0)
                    } else {
                        let base_name = m.sig.split('(').next().unwrap_or(&m.name);
                        (format!("{base_name}()"), 1)
                    };
                    let kind = if m.is_event {
                        format!("{owner_cls} event")
                    } else {
                        format!("{owner_cls} -> {}", m.ret)
                    };
                    out.push(CompletionItem {
                        label: m.sig.clone(),
                        insert,
                        kind,
                        desc: m.desc.clone(),
                        cursor_back: back,
                    });
                }
            }
            out.sort_by_key(|it| {
                if it.label.to_ascii_lowercase().starts_with(&q) {
                    0
                } else {
                    1
                }
            });
            out.truncate(20);
            (out, replace_start)
        }
        MakiCursorCtx::Identifier {
            prefix,
            replace_start,
        } => {
            if !explicit && prefix.len() < 2 {
                return (Vec::new(), replace_start);
            }
            let q = prefix.to_ascii_lowercase();

            // 1. Declared variables in this script
            for (orig, ty) in maki_ctx.vars.values() {
                if orig.to_ascii_lowercase().contains(&q) {
                    out.push(CompletionItem {
                        label: orig.clone(),
                        insert: orig.clone(),
                        kind: format!("var ({ty})"),
                        desc: format!("Declared {ty} variable in this script"),
                        cursor_back: 0,
                    });
                }
            }

            // 2. MAKI classes (for `Global <Class> name;`)
            for c in &maki_db().classes {
                if c.name.to_ascii_lowercase().contains(&q) {
                    out.push(CompletionItem {
                        label: c.name.clone(),
                        insert: c.name.clone(),
                        kind: "MAKI Class".into(),
                        desc: c.summary.clone(),
                        cursor_back: 0,
                    });
                }
            }

            // 3. Bare System methods (MAKI lets you call `getScriptGroup()`, `integerToString()`, etc. without `System.`)
            if let Some(sys) = maki_db().class("System") {
                for m in &sys.methods {
                    if m.name.to_ascii_lowercase().contains(&q)
                        || m.sig.to_ascii_lowercase().contains(&q)
                    {
                        let base_name = m.sig.split('(').next().unwrap_or(&m.name);
                        let (insert, back) = if m.arity == 0 {
                            (format!("{base_name}()"), 0)
                        } else {
                            (format!("{base_name}()"), 1)
                        };
                        out.push(CompletionItem {
                            label: m.sig.clone(),
                            insert,
                            kind: format!("System -> {}", m.ret),
                            desc: m.desc.clone(),
                            cursor_back: back,
                        });
                    }
                }
            }

            out.sort_by_key(|it| {
                if it.label.to_ascii_lowercase().starts_with(&q) {
                    0
                } else {
                    1
                }
            });
            out.truncate(18);
            (out, replace_start)
        }
        MakiCursorCtx::None => (Vec::new(), cursor_byte),
    }
}

// ---------------------------------------------------------------------------
// Text, Cursor & Color Swatch Helpers

pub fn utf16_to_byte_idx(s: &str, utf16_idx: usize) -> usize {
    let mut u16_acc = 0usize;
    for (b, ch) in s.char_indices() {
        if u16_acc >= utf16_idx {
            return b;
        }
        u16_acc += ch.len_utf16();
    }
    s.len()
}

pub fn byte_idx_to_utf16(s: &str, byte_idx: usize) -> usize {
    let clamped = byte_idx.min(s.len());
    let mut b = clamped;
    while b > 0 && !s.is_char_boundary(b) {
        b -= 1;
    }
    s[..b].encode_utf16().count()
}
