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
        } else if lc.ends_with(".m") || lc.ends_with(".mi") || lc.ends_with(".maki") {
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
        MakiCursorCtx::PreprocessorDirective {
            prefix,
            replace_start,
        } => {
            let q = prefix.to_ascii_lowercase();
            const DIRECTIVES: &[(&str, &str, &str, usize)] = &[
                (
                    "#include \"lib/std.mi\"",
                    "#include \"lib/std.mi\"",
                    "Import core Winamp / Wasabi MAKI standard library (System, Button, Group, Slider, Text, Timer...)",
                    0,
                ),
                (
                    "#include \"...\"",
                    "#include \"\"",
                    "Include a MAKI header (.mi) or helper script (.m)",
                    1,
                ),
                (
                    "#define",
                    "#define ",
                    "Define a compile-time preprocessor constant or macro",
                    0,
                ),
                (
                    "#ifdef",
                    "#ifdef ",
                    "Conditionally compile block when macro is defined",
                    0,
                ),
                (
                    "#ifndef",
                    "#ifndef ",
                    "Conditionally compile block when macro is not defined",
                    0,
                ),
                ("#else", "#else", "Else branch of #ifdef / #ifndef", 0),
                ("#endif", "#endif", "Close #ifdef / #ifndef block", 0),
            ];
            for &(label, insert, desc, back) in DIRECTIVES {
                if q == "#" || label.to_ascii_lowercase().starts_with(&q) {
                    out.push(CompletionItem {
                        label: label.into(),
                        insert: insert.into(),
                        kind: "Directive".into(),
                        desc: desc.into(),
                        cursor_back: back,
                    });
                }
            }
            (out, replace_start)
        }
        MakiCursorCtx::IncludePath {
            prefix,
            replace_start,
        } => {
            let q = prefix.to_ascii_lowercase();
            // 1. Standard MAKI headers from docs DB
            if let Some(inc_doc) = maki_db()
                .language
                .iter()
                .find(|l| l.id.eq_ignore_ascii_case("#include"))
            {
                for it in &inc_doc.items {
                    if q.is_empty() || it.name.to_ascii_lowercase().contains(&q) {
                        out.push(CompletionItem {
                            label: it.name.clone(),
                            insert: it.name.clone(),
                            kind: "Std Header".into(),
                            desc: it.desc.clone(),
                            cursor_back: 0,
                        });
                    }
                }
            }
            // 2. Project `.mi` / `.m` files
            for f in &project_ctx.files {
                let flc = f.to_ascii_lowercase();
                if (flc.ends_with(".mi") || flc.ends_with(".m"))
                    && (q.is_empty() || flc.contains(&q))
                {
                    out.push(CompletionItem {
                        label: f.clone(),
                        insert: f.clone(),
                        kind: "Project File".into(),
                        desc: format!("Include project script ({f})"),
                        cursor_back: 0,
                    });
                }
            }
            out.truncate(18);
            (out, replace_start)
        }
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
            let mut ranked: Vec<(u8, u8, CompletionItem)> = Vec::new();

            let mut push_item = |category_rank: u8, item: CompletionItem| {
                let llc = item.label.to_ascii_lowercase();
                let match_rank = if q.is_empty() || llc.starts_with(&q) {
                    0u8
                } else {
                    1u8
                };
                ranked.push((match_rank, category_rank, item));
            };

            // 0. User-declared Function prototypes in this script (e.g. `func_1(Int i_2)`)
            for f in maki_ctx.functions.values() {
                if q.is_empty() || f.name.to_ascii_lowercase().contains(&q) {
                    let (insert, back) = if f.arity == 0 {
                        (format!("{}()", f.name), 0)
                    } else {
                        (format!("{}()", f.name), 1)
                    };
                    push_item(
                        0,
                        CompletionItem {
                            label: f.sig.clone(),
                            insert,
                            kind: "Function".into(),
                            desc: format!("Declared on line {} in this script", f.line),
                            cursor_back: back,
                        },
                    );
                }
            }

            // 1. Declared variables in this script
            for (orig, ty) in maki_ctx.vars.values() {
                if q.is_empty() || orig.to_ascii_lowercase().contains(&q) {
                    push_item(
                        0,
                        CompletionItem {
                            label: orig.clone(),
                            insert: orig.clone(),
                            kind: format!("var ({ty})"),
                            desc: format!("Declared {ty} variable in this script"),
                            cursor_back: 0,
                        },
                    );
                }
            }

            // 2. MAKI language keywords & primitive types
            const KEYWORDS: &[(&str, &str, &str, &str, usize)] = &[
                (
                    "Global",
                    "Global ",
                    "Keyword",
                    "Declare a script-wide variable (e.g. Global Button playBtn;)",
                    0,
                ),
                (
                    "Function",
                    "Function ",
                    "Keyword",
                    "Forward-declare a helper function (e.g. Function myFunc(Int x);)",
                    0,
                ),
                (
                    "Class",
                    "Class ",
                    "Keyword",
                    "Declare a custom MAKI class or interface",
                    0,
                ),
                (
                    "extern",
                    "extern ",
                    "Keyword",
                    "Reference an external class or function from a .mi header",
                    0,
                ),
                ("Int", "Int ", "Type", "32-bit signed integer primitive", 0),
                (
                    "Float",
                    "Float ",
                    "Type",
                    "32-bit floating-point primitive",
                    0,
                ),
                (
                    "Double",
                    "Double ",
                    "Type",
                    "64-bit floating-point primitive",
                    0,
                ),
                (
                    "Boolean",
                    "Boolean ",
                    "Type",
                    "Boolean primitive (0 / 1)",
                    0,
                ),
                (
                    "String",
                    "String ",
                    "Type",
                    "UTF-8/ASCII text string primitive",
                    0,
                ),
                ("if", "if () {\n  \n}", "Keyword", "Conditional branch", 6),
                ("else", "else {\n  \n}", "Keyword", "Else branch", 2),
                ("while", "while () {\n  \n}", "Keyword", "While loop", 6),
                (
                    "for",
                    "for (Int i = 0; i < ; i++) {\n  \n}",
                    "Keyword",
                    "For loop",
                    12,
                ),
                (
                    "return",
                    "return ",
                    "Keyword",
                    "Return from current function",
                    0,
                ),
                (
                    "complete",
                    "complete;",
                    "Keyword",
                    "Mark handled MAKI event complete",
                    0,
                ),
                ("NULL", "NULL", "Constant", "Null object reference", 0),
                ("true", "true", "Constant", "Boolean true (1)", 0),
                ("false", "false", "Constant", "Boolean false (0)", 0),
            ];
            for &(label, insert, kind, desc, back) in KEYWORDS {
                if q.is_empty() || label.to_ascii_lowercase().contains(&q) {
                    push_item(
                        1,
                        CompletionItem {
                            label: label.into(),
                            insert: insert.into(),
                            kind: kind.into(),
                            desc: desc.into(),
                            cursor_back: back,
                        },
                    );
                }
            }

            // 3. MAKI classes (for `Global <Class> name;`)
            for c in &maki_db().classes {
                if q.is_empty() || c.name.to_ascii_lowercase().contains(&q) {
                    push_item(
                        2,
                        CompletionItem {
                            label: c.name.clone(),
                            insert: c.name.clone(),
                            kind: "MAKI Class".into(),
                            desc: c.summary.clone(),
                            cursor_back: 0,
                        },
                    );
                }
            }

            // 4. Bare System methods (MAKI lets you call `getScriptGroup()`, `integerToString()`, etc. without `System.`)
            if let Some(sys) = maki_db().class("System") {
                for m in &sys.methods {
                    if q.is_empty()
                        || m.name.to_ascii_lowercase().contains(&q)
                        || m.sig.to_ascii_lowercase().contains(&q)
                    {
                        let base_name = m.sig.split('(').next().unwrap_or(&m.name);
                        let (insert, back) = if m.arity == 0 {
                            (format!("{base_name}()"), 0)
                        } else {
                            (format!("{base_name}()"), 1)
                        };
                        push_item(
                            3,
                            CompletionItem {
                                label: m.sig.clone(),
                                insert,
                                kind: format!("System -> {}", m.ret),
                                desc: m.desc.clone(),
                                cursor_back: back,
                            },
                        );
                    }
                }
            }

            ranked.sort_by(|a, b| {
                a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| {
                    a.2.label
                        .to_ascii_lowercase()
                        .cmp(&b.2.label.to_ascii_lowercase())
                })
            });
            out = ranked.into_iter().take(20).map(|(_, _, it)| it).collect();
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
