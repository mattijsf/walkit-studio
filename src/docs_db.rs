// SPDX-License-Identifier: GPL-3.0-or-later

//! Single-source structured documentation & schema database loaded from `spec/skin-docs.json`
//! and `spec/maki-docs.json`. Shared between `walkit-studio` (IDE autocomplete, element & MAKI
//! inspector, pixel zones, cursor slots, docs modal) and the Astro/Starlight docs site.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use walkit::draw::BitmapDef;

const SKIN_DOCS_JSON: &str = include_str!("../spec/skin-docs.json");
const MAKI_DOCS_JSON: &str = include_str!("../spec/maki-docs.json");

pub fn raw_skin_docs_json() -> &'static str {
    SKIN_DOCS_JSON
}

pub fn raw_maki_docs_json() -> &'static str {
    MAKI_DOCS_JSON
}

#[derive(Debug, Deserialize)]
pub struct SkinDocsDb {
    #[allow(dead_code)]
    pub version: u32,
    pub classic_sheets: Vec<ClassicSheetDoc>,
    pub classic_cursors: Vec<ClassicCursorDoc>,
    pub modern_elements: Vec<ModernElementDoc>,
    pub global_gui_attrs: Vec<ModernAttrDoc>,
    pub actions: Vec<NamedDescDoc>,
    pub text_displays: Vec<NamedDescDoc>,
    pub component_guids: Vec<ComponentGuidDoc>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CompatNote {
    pub badge: String,
    pub note: String,
}

#[derive(Debug, Deserialize)]
pub struct ClassicCursorDoc {
    pub file: String,
    pub window: String,
    pub kind: String,
    pub summary: String,
    #[serde(default)]
    pub compat: Option<CompatNote>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NamedDescDoc {
    pub name: String,
    pub desc: String,
}

#[derive(Debug, Deserialize)]
pub struct ComponentGuidDoc {
    pub name: String,
    pub guid: String,
}

#[derive(Debug, Deserialize)]
pub struct ClassicSheetDoc {
    pub file: String,
    pub title: String,
    pub dimensions: String,
    pub window: String,
    pub required: bool,
    pub doc_url: String,
    #[serde(default)]
    pub compat: Option<CompatNote>,
    pub summary: String,
    #[serde(default)]
    pub tips: Vec<String>,
    #[serde(default)]
    pub palette_slots: Vec<String>,
    #[serde(default)]
    pub zones: Vec<ClassicZoneDoc>,
}

#[derive(Debug, Deserialize)]
pub struct ClassicZoneDoc {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub title: String,
    pub where_used: String,
    pub summary: String,
    #[serde(default)]
    pub compat: Option<CompatNote>,
}

#[derive(Debug, Deserialize)]
pub struct ModernElementDoc {
    pub tag: String,
    pub title: String,
    pub maki_class: String,
    pub category: String,
    pub doc_url: String,
    #[serde(default)]
    pub compat: Option<CompatNote>,
    pub summary: String,
    #[serde(default)]
    pub attrs: Vec<ModernAttrDoc>,
    #[serde(default)]
    pub example: String,
    #[serde(default)]
    pub tips: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModernAttrDoc {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub desc: String,
}

// ---------------------------------------------------------------------------
// MAKI API Schema (`spec/maki-docs.json`)

#[derive(Debug, Deserialize)]
pub struct MakiDocsDb {
    #[allow(dead_code)]
    pub version: u32,
    #[serde(default)]
    pub language: Vec<MakiLanguageDoc>,
    pub classes: Vec<MakiClassDoc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MakiLanguageDoc {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub summary: String,
    #[serde(default)]
    pub syntax: String,
    #[serde(default)]
    pub example: String,
    #[serde(default)]
    pub items: Vec<NamedDescDoc>,
}

#[derive(Debug, Deserialize)]
pub struct MakiClassDoc {
    pub name: String,
    pub guid: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub example: String,
    #[serde(default)]
    pub methods: Vec<MakiMemberDoc>,
    #[serde(default)]
    pub events: Vec<MakiMemberDoc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MakiMemberDoc {
    pub name: String,
    pub sig: String,
    pub arity: u8,
    pub ret: String,
    #[serde(default)]
    pub is_event: bool,
    #[serde(default)]
    pub desc: String,
}

static DB: OnceLock<SkinDocsDb> = OnceLock::new();
static MAKI_DB: OnceLock<MakiDocsDb> = OnceLock::new();

/// Returns the parsed singleton `SkinDocsDb`.
pub fn db() -> &'static SkinDocsDb {
    DB.get_or_init(|| {
        let raw: SkinDocsRaw = serde_json::from_str(SKIN_DOCS_JSON)
            .expect("embedded spec/skin-docs.json must be valid JSON");
        SkinDocsDb {
            version: raw.version,
            classic_sheets: raw
                .classic_sheets
                .into_iter()
                .map(|s| ClassicSheetDoc {
                    file: s.file,
                    title: s.title,
                    dimensions: s.dimensions,
                    window: s.window,
                    required: s.required,
                    doc_url: s.doc_url,
                    compat: s.compat,
                    summary: s.summary,
                    tips: s.tips,
                    palette_slots: s.palette_slots,
                    zones: s
                        .zones
                        .into_iter()
                        .map(|z| ClassicZoneDoc {
                            id: z.id,
                            x: z.x,
                            y: z.y,
                            w: z.w,
                            h: z.h,
                            title: z.title,
                            where_used: z.r#where,
                            summary: z.summary,
                            compat: z.compat,
                        })
                        .collect(),
                })
                .collect(),
            classic_cursors: raw.classic_cursors,
            modern_elements: raw.modern_elements,
            global_gui_attrs: raw.global_gui_attrs,
            actions: raw.actions,
            text_displays: raw.text_displays,
            component_guids: raw.component_guids,
        }
    })
}

/// Returns the parsed singleton `MakiDocsDb` (54 classes, 867 members).
pub fn maki_db() -> &'static MakiDocsDb {
    MAKI_DB.get_or_init(|| {
        serde_json::from_str(MAKI_DOCS_JSON)
            .expect("embedded spec/maki-docs.json must be valid JSON")
    })
}

#[derive(Deserialize)]
struct SkinDocsRaw {
    version: u32,
    classic_sheets: Vec<ClassicSheetRaw>,
    #[serde(default)]
    classic_cursors: Vec<ClassicCursorDoc>,
    modern_elements: Vec<ModernElementDoc>,
    #[serde(default)]
    global_gui_attrs: Vec<ModernAttrDoc>,
    #[serde(default)]
    actions: Vec<NamedDescDoc>,
    #[serde(default)]
    text_displays: Vec<NamedDescDoc>,
    #[serde(default)]
    component_guids: Vec<ComponentGuidDoc>,
}

#[derive(Deserialize)]
struct ClassicSheetRaw {
    file: String,
    title: String,
    dimensions: String,
    window: String,
    required: bool,
    doc_url: String,
    #[serde(default)]
    compat: Option<CompatNote>,
    summary: String,
    #[serde(default)]
    tips: Vec<String>,
    #[serde(default)]
    palette_slots: Vec<String>,
    #[serde(default)]
    zones: Vec<ClassicZoneRaw>,
}

#[derive(Deserialize)]
struct ClassicZoneRaw {
    id: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    title: String,
    r#where: String,
    summary: String,
    #[serde(default)]
    compat: Option<CompatNote>,
}

impl SkinDocsDb {
    pub fn sheet(&self, file: &str) -> Option<&ClassicSheetDoc> {
        let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
        self.classic_sheets
            .iter()
            .find(|s| s.file.eq_ignore_ascii_case(base))
    }

    pub fn classic_cursor(&self, file: &str) -> Option<&ClassicCursorDoc> {
        let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
        self.classic_cursors
            .iter()
            .find(|c| c.file.eq_ignore_ascii_case(base))
    }

    pub fn zone(&self, file: &str, id: &str) -> Option<(&ClassicSheetDoc, &ClassicZoneDoc)> {
        let s = self.sheet(file)?;
        let z = s.zones.iter().find(|z| z.id.eq_ignore_ascii_case(id))?;
        Some((s, z))
    }

    pub fn modern_element(&self, tag: &str) -> Option<&ModernElementDoc> {
        self.modern_elements
            .iter()
            .find(|e| e.tag.eq_ignore_ascii_case(tag))
    }

    /// Returns all attributes valid for `tag`: tag-specific attributes first, followed by
    /// inherited global `GuiObject` attributes (when `tag` is a visual/layout widget).
    pub fn attrs_for_tag(&self, tag: &str) -> Vec<ModernAttrDoc> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let is_gui = if let Some(el) = self.modern_element(tag) {
            for a in &el.attrs {
                // Handle combined attr names like "x / y / w / h" cleanly by splitting on '/'
                for part in a.name.split('/') {
                    let clean = part.trim();
                    if !clean.is_empty() && seen.insert(clean.to_ascii_lowercase()) {
                        out.push(ModernAttrDoc {
                            name: clean.to_string(),
                            ty: a.ty.clone(),
                            desc: a.desc.clone(),
                        });
                    }
                }
            }
            !matches!(
                el.category.as_str(),
                "Structure" | "Resources" | "Themes" | "Scripting"
            )
        } else {
            true
        };
        if is_gui {
            for a in &self.global_gui_attrs {
                if seen.insert(a.name.to_ascii_lowercase()) {
                    out.push(a.clone());
                }
            }
        }
        out
    }

    pub fn classic_bitmap_defs(&self) -> Vec<BitmapDef> {
        let mut out = Vec::new();
        for s in &self.classic_sheets {
            for z in &s.zones {
                out.push(BitmapDef::new(
                    &z.id,
                    &s.file,
                    z.x,
                    z.y,
                    Some(z.w),
                    Some(z.h),
                    None,
                ));
            }
        }
        out
    }

    pub fn genex_palette_slot_at(&self, x: i32, y: i32) -> Option<(usize, &str)> {
        if y != 0 || !(48..=95).contains(&x) {
            return None;
        }
        let idx = ((x - 48) / 2) as usize;
        let sheet = self.sheet("genex.bmp")?;
        sheet.palette_slots.get(idx).map(|s| (idx, s.as_str()))
    }
}

impl MakiDocsDb {
    pub fn class(&self, name: &str) -> Option<&MakiClassDoc> {
        self.classes
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// Returns all methods & events available on `class_name` including inherited members
    /// (ordered subclass-first, deduplicated by lowercase member name).
    pub fn members_for_class(
        &self,
        class_name: &str,
    ) -> Vec<(&'static str, &'static MakiMemberDoc)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut cur = Some(class_name.to_string());
        let mut depth = 0;
        while let Some(cname) = cur {
            if depth > 12 {
                break;
            }
            depth += 1;
            let Some(cls) = maki_db().class(&cname) else {
                break;
            };
            for m in cls.methods.iter().chain(cls.events.iter()) {
                if seen.insert(m.name.to_ascii_lowercase()) {
                    out.push((cls.name.as_str(), m));
                }
            }
            cur = cls.parent.clone();
        }
        out
    }

    /// Finds a member doc by optional class name + lowercase/camelCase member name.
    pub fn find_member(
        &self,
        class_hint: Option<&str>,
        member_name: &str,
    ) -> Option<(&'static str, &'static MakiMemberDoc)> {
        if let Some(cname) = class_hint {
            let list = self.members_for_class(cname);
            if let Some(hit) = list
                .into_iter()
                .find(|(_, m)| m.name.eq_ignore_ascii_case(member_name))
            {
                return Some(hit);
            }
        }
        for cls in &maki_db().classes {
            if let Some(m) = cls
                .methods
                .iter()
                .chain(cls.events.iter())
                .find(|m| m.name.eq_ignore_ascii_case(member_name))
            {
                return Some((cls.name.as_str(), m));
            }
        }
        None
    }
}
