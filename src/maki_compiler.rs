// SPDX-License-Identifier: GPL-3.0-or-later

//! Pure Rust MAKI (`.m` -> `.maki`) bytecode compiler and disassembler.
//! Emits Winamp 5 / Wasabi `FG` v23 bytecode using `walkit::maki::stdapi` class GUIDs.

use std::collections::HashMap;

use walkit::maki::parser::parse;
use walkit::maki::program::op;
use walkit::maki::stdapi;

#[derive(Debug, Clone, PartialEq)]
enum TokKind {
    Id(String),
    Str(String),
    Int(i32),
    Float(f32),
    Op(&'static str),
    Eof,
}

#[derive(Debug, Clone)]
struct Tok {
    kind: TokKind,
    line: usize,
}

fn primitive_id(name: &str) -> Option<u8> {
    match name.to_ascii_lowercase().as_str() {
        "int" => Some(2),
        "float" => Some(3),
        "double" => Some(4),
        "boolean" | "bool" => Some(5),
        "string" => Some(6),
        _ => None,
    }
}

fn is_type_name(name: &str) -> bool {
    let lc = name.to_ascii_lowercase();
    lc == "void"
        || primitive_id(&lc).is_some()
        || stdapi::guid_of(&lc).is_some()
        || lc == "nstatesbutton"
}

fn class_guid(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("nstatesbutton") {
        return stdapi::guid_of("togglebutton");
    }
    stdapi::guid_of(name)
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = 1usize;
    let mut out = Vec::new();
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        if ch == '"' {
            i += 1;
            let mut s = String::new();
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    match chars[i] {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        c => s.push(c),
                    }
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    s.push(chars[i]);
                }
                i += 1;
            }
            if i >= chars.len() {
                return Err(format!("Line {line}: Unterminated string literal"));
            }
            i += 1;
            out.push(Tok {
                kind: TokKind::Str(s),
                line,
            });
            continue;
        }
        if ch.is_ascii_digit()
            || (ch == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            if ch == '0' && i + 1 < chars.len() && matches!(chars[i + 1], 'x' | 'X') {
                i += 2;
                let mut hex = String::new();
                while i < chars.len() && chars[i].is_ascii_hexdigit() {
                    hex.push(chars[i]);
                    i += 1;
                }
                let v = i32::from_str_radix(&hex, 16).unwrap_or(0);
                out.push(Tok {
                    kind: TokKind::Int(v),
                    line,
                });
                continue;
            }
            let mut num = String::new();
            let mut is_float = false;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                if chars[i] == '.' {
                    is_float = true;
                }
                num.push(chars[i]);
                i += 1;
            }
            if is_float {
                let v: f32 = num.parse().unwrap_or(0.0);
                out.push(Tok {
                    kind: TokKind::Float(v),
                    line,
                });
            } else {
                let v: i32 = num.parse().unwrap_or(0);
                out.push(Tok {
                    kind: TokKind::Int(v),
                    line,
                });
            }
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let mut id = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                id.push(chars[i]);
                i += 1;
            }
            out.push(Tok {
                kind: TokKind::Id(id),
                line,
            });
            continue;
        }
        // Punctuation accounts for most tokens. Keep it borrowed even when the
        // parser revisits a function body or argument list.
        let operator = match (ch, chars.get(i + 1)) {
            ('=', Some('=')) => "==",
            ('!', Some('=')) => "!=",
            ('<', Some('=')) => "<=",
            ('>', Some('=')) => ">=",
            ('&', Some('&')) => "&&",
            ('|', Some('|')) => "||",
            ('+', Some('+')) => "++",
            ('-', Some('-')) => "--",
            ('+', Some('=')) => "+=",
            ('-', Some('=')) => "-=",
            ('*', Some('=')) => "*=",
            ('/', Some('=')) => "/=",
            ('<', Some('<')) => "<<",
            ('>', Some('>')) => ">>",
            _ => {
                const SINGLE: &str = "+-*/%&|^!~<>(){}[];,.:=";
                let Some(at) = SINGLE.find(ch) else {
                    return Err(format!("Line {line}: Unexpected character '{ch}'"));
                };
                &SINGLE[at..at + 1]
            }
        };
        out.push(Tok {
            kind: TokKind::Op(operator),
            line,
        });
        i += operator.len();
    }
    out.push(Tok {
        kind: TokKind::Eof,
        line,
    });
    Ok(out)
}

#[derive(Clone)]
struct VarInfo {
    index: i32,
    ty: String,
}

struct VarOut {
    is_object: bool,
    type_offset: u8,
    u1: u16,
    u2: u16,
    global: bool,
    system: bool,
}

struct FuncInfo {
    ret_type: String,
    code_offset: Option<usize>,
    fixups: Vec<usize>,
}

enum TopUnit {
    Event {
        obj_name: String,
        ev_name: String,
        params: Vec<(String, String)>,
        body_pos: usize,
        line: usize,
    },
    Func {
        name: String,
        params: Vec<(String, String)>,
        body_pos: usize,
    },
}

struct Compiler {
    tokens: Vec<Tok>,
    pos: usize,
    classes: Vec<String>,
    class_map: HashMap<String, usize>,
    methods: Vec<(usize, String)>,
    method_map: HashMap<(usize, String), usize>,
    vars: Vec<VarOut>,
    constants: Vec<(i32, String)>,
    bindings: Vec<(i32, i32, i32)>,
    globals: HashMap<String, VarInfo>,
    functions: HashMap<String, FuncInfo>,
    int_cache: HashMap<i32, i32>,
    float_cache: HashMap<u32, i32>,
    str_cache: HashMap<String, i32>,
    code: Vec<u8>,
    sys_idx: i32,
}

impl Compiler {
    fn new(tokens: Vec<Tok>) -> Self {
        let mut c = Self {
            tokens,
            pos: 0,
            classes: Vec::new(),
            class_map: HashMap::new(),
            methods: Vec::new(),
            method_map: HashMap::new(),
            vars: Vec::new(),
            constants: Vec::new(),
            bindings: Vec::new(),
            globals: HashMap::new(),
            functions: HashMap::new(),
            int_cache: HashMap::new(),
            float_cache: HashMap::new(),
            str_cache: HashMap::new(),
            code: Vec::new(),
            sys_idx: 0,
        };
        let sys_idx = c.add_var("system", true, true, 0, None, None).unwrap();
        c.sys_idx = sys_idx;
        c.globals.insert(
            "system".into(),
            VarInfo {
                index: sys_idx,
                ty: "system".into(),
            },
        );
        c
    }

    fn peek(&self, off: usize) -> &Tok {
        let i = (self.pos + off).min(self.tokens.len() - 1);
        &self.tokens[i]
    }

    fn next(&mut self) -> Tok {
        let t = self.peek(0).clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        t
    }

    fn is_op(&self, s: &str) -> bool {
        matches!(&self.peek(0).kind, TokKind::Op(o) if *o == s)
    }

    fn match_op(&mut self, s: &str) -> bool {
        if self.is_op(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_op(&mut self, s: &str) -> Result<(), String> {
        let t = self.next();
        match t.kind {
            TokKind::Op(o) if o == s => Ok(()),
            _ => Err(format!("Line {}: Expected '{s}'", t.line)),
        }
    }

    fn expect_id(&mut self) -> Result<(String, usize), String> {
        let t = self.next();
        match t.kind {
            TokKind::Id(s) => Ok((s, t.line)),
            _ => Err(format!("Line {}: Expected identifier", t.line)),
        }
    }

    fn ensure_class(&mut self, name: &str) -> Result<usize, String> {
        let lc = name.to_ascii_lowercase();
        let guid = class_guid(&lc).ok_or_else(|| format!("Unknown MAKI class '{name}'"))?;
        if let Some(&idx) = self.class_map.get(guid) {
            return Ok(idx);
        }
        let idx = self.classes.len();
        if idx > u8::MAX as usize {
            return Err("MAKI supports at most 256 imported classes".into());
        }
        self.classes.push(guid.to_string());
        self.class_map.insert(guid.to_string(), idx);
        Ok(idx)
    }

    fn ensure_method(&mut self, class_name: &str, method_name: &str) -> Result<usize, String> {
        let c_idx = self.ensure_class(class_name)?;
        let m_lc = method_name.to_ascii_lowercase();
        if let Some(&idx) = self.method_map.get(&(c_idx, m_lc.clone())) {
            return Ok(idx);
        }
        let idx = self.methods.len();
        self.methods.push((c_idx, m_lc.clone()));
        self.method_map.insert((c_idx, m_lc), idx);
        Ok(idx)
    }

    fn add_var(
        &mut self,
        type_name: &str,
        global: bool,
        system: bool,
        init_int: i32,
        init_float: Option<f32>,
        const_str: Option<String>,
    ) -> Result<i32, String> {
        let idx = self.vars.len() as i32;
        if let Some(p) = primitive_id(type_name) {
            let (u1, u2) = if let Some(f) = init_float {
                let bits = f.to_bits();
                ((bits & 0xffff) as u16, ((bits >> 16) & 0xffff) as u16)
            } else {
                let bits = init_int as u32;
                ((bits & 0xffff) as u16, ((bits >> 16) & 0xffff) as u16)
            };
            self.vars.push(VarOut {
                is_object: false,
                type_offset: p,
                u1,
                u2,
                global,
                system,
            });
            if let Some(s) = const_str {
                self.constants.push((idx, s));
            }
            Ok(idx)
        } else {
            let c_idx = self.ensure_class(type_name)?;
            self.vars.push(VarOut {
                is_object: true,
                type_offset: c_idx as u8,
                u1: 0,
                u2: 0,
                global,
                system,
            });
            Ok(idx)
        }
    }

    fn const_int(&mut self, v: i32) -> i32 {
        if let Some(&idx) = self.int_cache.get(&v) {
            return idx;
        }
        let idx = self.add_var("int", false, false, v, None, None).unwrap();
        self.int_cache.insert(v, idx);
        idx
    }

    fn const_float(&mut self, v: f32) -> i32 {
        let bits = v.to_bits();
        if let Some(&idx) = self.float_cache.get(&bits) {
            return idx;
        }
        let idx = self
            .add_var("float", false, false, 0, Some(v), None)
            .unwrap();
        self.float_cache.insert(bits, idx);
        idx
    }

    fn const_str(&mut self, s: &str) -> i32 {
        if let Some(&idx) = self.str_cache.get(s) {
            return idx;
        }
        let idx = self
            .add_var("string", false, false, 0, None, Some(s.to_string()))
            .unwrap();
        self.str_cache.insert(s.to_string(), idx);
        idx
    }

    // Winamp RETF always consumes a value, including bare returns and fallthrough.
    fn emit_void_return(&mut self) {
        let zero = self.const_int(0);
        self.emit_op_idx(op::PUSH, zero);
        self.emit_op(op::RETURN);
    }

    fn emit_op(&mut self, opcode: u8) -> usize {
        let off = self.code.len();
        self.code.push(opcode);
        off
    }

    fn emit_op_idx(&mut self, opcode: u8, idx: i32) -> usize {
        let off = self.code.len();
        self.code.push(opcode);
        self.code.extend_from_slice(&idx.to_le_bytes());
        off
    }

    fn emit_jump(&mut self, opcode: u8) -> usize {
        self.emit_op_idx(opcode, 0)
    }

    fn patch_jump(&mut self, jump_off: usize, target_off: usize) {
        let rel = (target_off as i32) - 5 - (jump_off as i32);
        let bytes = rel.to_le_bytes();
        self.code[jump_off + 1..jump_off + 5].copy_from_slice(&bytes);
    }

    fn skip_block(&mut self) -> Result<(), String> {
        self.expect_op("{")?;
        let mut depth = 1usize;
        while depth > 0 {
            let t = self.next();
            match t.kind {
                TokKind::Eof => return Err(format!("Line {}: Unclosed '{{'", t.line)),
                TokKind::Op("{") => depth += 1,
                TokKind::Op("}") => depth -= 1,
                _ => {}
            }
        }
        Ok(())
    }

    fn parse_params(&mut self) -> Result<Vec<(String, String)>, String> {
        self.expect_op("(")?;
        let mut params = Vec::new();
        if !self.match_op(")") {
            loop {
                let (ty, _) = self.expect_id()?;
                let (name, _) = self.expect_id()?;
                params.push((ty.to_ascii_lowercase(), name.to_ascii_lowercase()));
                if self.match_op(")") {
                    break;
                }
                self.expect_op(",")?;
            }
        }
        Ok(params)
    }

    fn compile(mut self) -> Result<Vec<u8>, String> {
        let mut units = Vec::new();
        while !matches!(self.peek(0).kind, TokKind::Eof) {
            if let TokKind::Id(ref kw) = self.peek(0).kind {
                if kw.eq_ignore_ascii_case("global") {
                    self.next();
                    let (ty, _) = self.expect_id()?;
                    loop {
                        let (name, line) = self.expect_id()?;
                        let idx = self.add_var(&ty, true, false, 0, None, None)?;
                        self.globals.insert(
                            name.to_ascii_lowercase(),
                            VarInfo {
                                index: idx,
                                ty: ty.to_ascii_lowercase(),
                            },
                        );
                        if self.match_op("=") {
                            return Err(format!("Line {line}: Global initializers are not supported in MAKI; assign in System.onScriptLoaded()"));
                        }
                        if !self.match_op(",") {
                            break;
                        }
                    }
                    self.expect_op(";")?;
                    continue;
                }
                if kw.eq_ignore_ascii_case("function") {
                    self.next();
                    let mut ret_type = "void".to_string();
                    if let (TokKind::Id(t1), TokKind::Id(_), TokKind::Op(o2)) =
                        (&self.peek(0).kind, &self.peek(1).kind, &self.peek(2).kind)
                    {
                        if is_type_name(t1) && *o2 == "(" {
                            ret_type = t1.to_ascii_lowercase();
                            self.next();
                        }
                    }
                    let (name, _) = self.expect_id()?;
                    let lc = name.to_ascii_lowercase();
                    let params = self.parse_params()?;
                    self.functions.entry(lc.clone()).or_insert(FuncInfo {
                        ret_type,
                        code_offset: None,
                        fixups: Vec::new(),
                    });
                    if self.match_op(";") {
                        continue;
                    }
                    let body_pos = self.pos;
                    self.skip_block()?;
                    units.push(TopUnit::Func {
                        name: lc,
                        params,
                        body_pos,
                    });
                    continue;
                }
            }

            // Event handler: obj.onEvent(...) { ... }
            if let (TokKind::Id(obj), TokKind::Op(dot), TokKind::Id(ev)) =
                (&self.peek(0).kind, &self.peek(1).kind, &self.peek(2).kind)
            {
                if *dot == "." {
                    let obj_name = obj.clone();
                    let ev_name = ev.clone();
                    let line = self.peek(0).line;
                    self.pos += 3;
                    let params = self.parse_params()?;
                    let body_pos = self.pos;
                    self.skip_block()?;
                    units.push(TopUnit::Event {
                        obj_name,
                        ev_name,
                        params,
                        body_pos,
                        line,
                    });
                    continue;
                }
            }

            // Function definition without Function keyword
            let mut ret_type = "void".to_string();
            if let (TokKind::Id(t1), TokKind::Id(_), TokKind::Op(o2)) =
                (&self.peek(0).kind, &self.peek(1).kind, &self.peek(2).kind)
            {
                if is_type_name(t1) && *o2 == "(" {
                    ret_type = t1.to_ascii_lowercase();
                    self.next();
                }
            }
            let (name, _) = self.expect_id()?;
            let lc = name.to_ascii_lowercase();
            let params = self.parse_params()?;
            self.functions.entry(lc.clone()).or_insert(FuncInfo {
                ret_type,
                code_offset: None,
                fixups: Vec::new(),
            });
            let body_pos = self.pos;
            self.skip_block()?;
            units.push(TopUnit::Func {
                name: lc,
                params,
                body_pos,
            });
        }

        for unit in units {
            let mut locals: HashMap<String, VarInfo> = HashMap::new();
            let start_offset = self.code.len();
            let (params, body_pos) = match unit {
                TopUnit::Event {
                    obj_name,
                    ev_name,
                    params,
                    body_pos,
                    line,
                } => {
                    let obj = self
                        .globals
                        .get(&obj_name.to_ascii_lowercase())
                        .cloned()
                        .ok_or_else(|| format!("Line {line}: Undefined object '{obj_name}'"))?;
                    let m_idx = self.ensure_method(&obj.ty, &ev_name)?;
                    self.bindings
                        .push((obj.index, m_idx as i32, start_offset as i32));
                    (params, body_pos)
                }
                TopUnit::Func {
                    name,
                    params,
                    body_pos,
                } => {
                    let fixups = if let Some(fn_info) = self.functions.get_mut(&name) {
                        fn_info.code_offset = Some(start_offset);
                        std::mem::take(&mut fn_info.fixups)
                    } else {
                        Vec::new()
                    };
                    for j in fixups {
                        self.patch_jump(j, start_offset);
                    }
                    (params, body_pos)
                }
            };
            for (ty, pname) in params {
                let p_idx = self.add_var(&ty, false, false, 0, None, None)?;
                locals.insert(pname, VarInfo { index: p_idx, ty });
                self.emit_op_idx(op::POP_TO, p_idx);
            }
            // COMPLETE stops native event propagation. Parameter pops need no terminator.
            self.pos = body_pos;
            self.compile_block(&mut locals)?;
            self.emit_void_return();
        }

        Ok(self.serialize())
    }

    fn resolve_var(
        &self,
        locals: &HashMap<String, VarInfo>,
        name: &str,
        line: usize,
    ) -> Result<VarInfo, String> {
        let lc = name.to_ascii_lowercase();
        locals
            .get(&lc)
            .or_else(|| self.globals.get(&lc))
            .cloned()
            .ok_or_else(|| format!("Line {line}: Undefined variable '{name}'"))
    }

    fn compile_block(&mut self, locals: &mut HashMap<String, VarInfo>) -> Result<(), String> {
        self.expect_op("{")?;
        while !self.match_op("}") {
            self.compile_stmt(locals)?;
        }
        Ok(())
    }

    fn compile_stmt(&mut self, locals: &mut HashMap<String, VarInfo>) -> Result<(), String> {
        if self.is_op("{") {
            return self.compile_block(locals);
        }
        if self.match_op(";") {
            return Ok(());
        }
        if let TokKind::Id(ref kw) = self.peek(0).kind {
            let lc = kw.to_ascii_lowercase();
            if lc == "if" {
                self.next();
                self.expect_op("(")?;
                self.compile_expr(locals)?;
                self.expect_op(")")?;
                let j_false = self.emit_jump(op::JUMP_IF_NOT);
                self.compile_stmt(locals)?;
                if matches!(&self.peek(0).kind, TokKind::Id(s) if s.eq_ignore_ascii_case("else")) {
                    self.next();
                    let j_end = self.emit_jump(op::JUMP);
                    self.patch_jump(j_false, self.code.len());
                    self.compile_stmt(locals)?;
                    self.patch_jump(j_end, self.code.len());
                } else {
                    self.patch_jump(j_false, self.code.len());
                }
                return Ok(());
            }
            if lc == "while" {
                self.next();
                let loop_start = self.code.len();
                self.expect_op("(")?;
                self.compile_expr(locals)?;
                self.expect_op(")")?;
                let j_exit = self.emit_jump(op::JUMP_IF_NOT);
                self.compile_stmt(locals)?;
                let j_back = self.emit_jump(op::JUMP);
                self.patch_jump(j_back, loop_start);
                self.patch_jump(j_exit, self.code.len());
                return Ok(());
            }
            if lc == "return" {
                self.next();
                if self.match_op(";") {
                    self.emit_void_return();
                } else {
                    self.compile_expr(locals)?;
                    self.expect_op(";")?;
                    self.emit_op(op::RETURN);
                }
                return Ok(());
            }
            if lc == "delete" {
                self.next();
                self.compile_expr(locals)?;
                self.expect_op(";")?;
                self.emit_op(op::DELETE);
                return Ok(());
            }
            if is_type_name(&lc) && matches!(self.peek(1).kind, TokKind::Id(_)) {
                let ty = lc;
                self.next();
                loop {
                    let (name, _) = self.expect_id()?;
                    let v_idx = self.add_var(&ty, false, false, 0, None, None)?;
                    locals.insert(
                        name.to_ascii_lowercase(),
                        VarInfo {
                            index: v_idx,
                            ty: ty.clone(),
                        },
                    );
                    if self.match_op("=") {
                        self.emit_op_idx(op::PUSH, v_idx);
                        self.compile_expr(locals)?;
                        self.emit_op(op::MOV);
                        self.emit_op(op::POP);
                    }
                    if !self.match_op(",") {
                        break;
                    }
                }
                self.expect_op(";")?;
                return Ok(());
            }
        }
        self.compile_expr(locals)?;
        self.emit_op(op::POP);
        self.expect_op(";")?;
        Ok(())
    }

    fn compile_expr(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let ty = self.compile_log_or(locals)?;
        if self.match_op("=") {
            self.compile_expr(locals)?;
            self.emit_op(op::MOV);
        }
        Ok(ty)
    }

    fn compile_log_or(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let mut ty = self.compile_log_and(locals)?;
        while self.match_op("||") {
            self.compile_log_and(locals)?;
            self.emit_op(op::LOG_OR);
            ty = "int".into();
        }
        Ok(ty)
    }

    fn compile_log_and(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let mut ty = self.compile_eq(locals)?;
        while self.match_op("&&") {
            self.compile_eq(locals)?;
            self.emit_op(op::LOG_AND);
            ty = "int".into();
        }
        Ok(ty)
    }

    fn compile_eq(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let mut ty = self.compile_rel(locals)?;
        while self.is_op("==") || self.is_op("!=") {
            let is_eq = self.match_op("==");
            if !is_eq {
                self.next();
            }
            self.compile_rel(locals)?;
            self.emit_op(if is_eq { op::EQ } else { op::NE });
            ty = "int".into();
        }
        Ok(ty)
    }

    fn compile_rel(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let mut ty = self.compile_add(locals)?;
        while let TokKind::Op(o) = self.peek(0).kind {
            let opcode = match o {
                "<" => op::LT,
                "<=" => op::LE,
                ">" => op::GT,
                ">=" => op::GE,
                _ => break,
            };
            self.next();
            self.compile_add(locals)?;
            self.emit_op(opcode);
            ty = "int".into();
        }
        Ok(ty)
    }

    fn compile_add(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let mut ty = self.compile_mul(locals)?;
        while self.is_op("+") || self.is_op("-") {
            let is_add = self.match_op("+");
            if !is_add {
                self.next();
            }
            self.compile_mul(locals)?;
            self.emit_op(if is_add { op::ADD } else { op::SUB });
            if !is_add {
                ty = "int".into();
            }
        }
        Ok(ty)
    }

    fn compile_mul(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let mut ty = self.compile_unary(locals)?;
        while let TokKind::Op(o) = self.peek(0).kind {
            let opcode = match o {
                "*" => op::MUL,
                "/" => op::DIV,
                "%" => op::MOD,
                _ => break,
            };
            self.next();
            self.compile_unary(locals)?;
            self.emit_op(opcode);
            ty = "int".into();
        }
        Ok(ty)
    }

    fn compile_unary(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        if self.match_op("!") {
            self.compile_unary(locals)?;
            self.emit_op(op::NOT);
            return Ok("int".into());
        }
        if self.match_op("-") {
            self.compile_unary(locals)?;
            self.emit_op(op::NEG);
            return Ok("int".into());
        }
        if self.match_op("++") {
            self.compile_unary(locals)?;
            self.emit_op(op::PRE_INC);
            return Ok("int".into());
        }
        if self.match_op("--") {
            self.compile_unary(locals)?;
            self.emit_op(op::PRE_DEC);
            return Ok("int".into());
        }
        if matches!(&self.peek(0).kind, TokKind::Id(s) if s.eq_ignore_ascii_case("new")) {
            self.next();
            let (cls, _) = self.expect_id()?;
            let c_idx = self.ensure_class(&cls)?;
            self.emit_op_idx(op::NEW, c_idx as i32);
            return Ok(cls.to_ascii_lowercase());
        }
        self.compile_postfix(locals)
    }

    fn capture_args(&mut self) -> Result<Vec<usize>, String> {
        let mut starts = Vec::new();
        if !self.match_op(")") {
            loop {
                starts.push(self.pos);
                let mut depth = 0usize;
                loop {
                    let t = self.peek(0);
                    match &t.kind {
                        TokKind::Eof => {
                            return Err(format!("Line {}: Unclosed argument list", t.line))
                        }
                        TokKind::Op("(" | "[") => depth += 1,
                        TokKind::Op(")") if depth == 0 => break,
                        TokKind::Op(")" | "]") => depth -= 1,
                        TokKind::Op(",") if depth == 0 => break,
                        _ => {}
                    }
                    self.next();
                }
                if self.match_op(")") {
                    break;
                }
                self.expect_op(",")?;
            }
        }
        Ok(starts)
    }

    fn compile_postfix(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let mut ty = self.compile_primary(locals)?;
        loop {
            if self.match_op(".") {
                let (m_name, _) = self.expect_id()?;
                self.expect_op("(")?;
                let arg_starts = self.capture_args()?;
                let saved = self.pos;
                for &start in arg_starts.iter().rev() {
                    self.pos = start;
                    self.compile_expr(locals)?;
                }
                self.pos = saved;
                let m_idx = self.ensure_method(&ty, &m_name)?;
                self.emit_op_idx(op::CALL, m_idx as i32);
                ty = infer_return_type(&m_name);
            } else if self.match_op("++") {
                self.emit_op(op::POST_INC);
                ty = "int".into();
            } else if self.match_op("--") {
                self.emit_op(op::POST_DEC);
                ty = "int".into();
            } else {
                break;
            }
        }
        Ok(ty)
    }

    fn compile_primary(&mut self, locals: &HashMap<String, VarInfo>) -> Result<String, String> {
        let t = self.next();
        match t.kind {
            TokKind::Int(v) => {
                let idx = self.const_int(v);
                self.emit_op_idx(op::PUSH, idx);
                Ok("int".into())
            }
            TokKind::Float(v) => {
                let idx = self.const_float(v);
                self.emit_op_idx(op::PUSH, idx);
                Ok("float".into())
            }
            TokKind::Str(s) => {
                let idx = self.const_str(&s);
                self.emit_op_idx(op::PUSH, idx);
                Ok("string".into())
            }
            TokKind::Op("(") => {
                let ty = self.compile_expr(locals)?;
                self.expect_op(")")?;
                Ok(ty)
            }
            TokKind::Id(id) => {
                let lc = id.to_ascii_lowercase();
                if lc == "true" {
                    let idx = self.const_int(1);
                    self.emit_op_idx(op::PUSH, idx);
                    return Ok("boolean".into());
                }
                if lc == "false" || lc == "null" {
                    let idx = self.const_int(0);
                    self.emit_op_idx(op::PUSH, idx);
                    return Ok("int".into());
                }
                if self.match_op("(") {
                    let arg_starts = self.capture_args()?;
                    let saved = self.pos;
                    if self.functions.contains_key(&lc) {
                        for &start in arg_starts.iter().rev() {
                            self.pos = start;
                            self.compile_expr(locals)?;
                        }
                        self.pos = saved;
                        let j_off = self.emit_jump(op::CALL_GLOBAL);
                        let (ret, target) = {
                            let f = self.functions.get_mut(&lc).unwrap();
                            if f.code_offset.is_none() {
                                f.fixups.push(j_off);
                            }
                            (f.ret_type.clone(), f.code_offset)
                        };
                        if let Some(t_off) = target {
                            self.patch_jump(j_off, t_off);
                        }
                        return Ok(ret);
                    }
                    self.emit_op_idx(op::PUSH, self.sys_idx);
                    for &start in arg_starts.iter().rev() {
                        self.pos = start;
                        self.compile_expr(locals)?;
                    }
                    self.pos = saved;
                    let m_idx = self.ensure_method("system", &id)?;
                    self.emit_op_idx(op::CALL, m_idx as i32);
                    return Ok(infer_return_type(&id));
                }
                let v = self.resolve_var(locals, &id, t.line)?;
                self.emit_op_idx(op::PUSH, v.index);
                Ok(v.ty)
            }
            _ => Err(format!("Line {}: Unexpected token in expression", t.line)),
        }
    }

    fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"FG");
        out.extend_from_slice(&1027u16.to_le_bytes());
        out.extend_from_slice(&23i32.to_le_bytes());

        // Classes
        out.extend_from_slice(&(self.classes.len() as i32).to_le_bytes());
        for g in &self.classes {
            let d1 = u32::from_str_radix(&g[0..8], 16).unwrap_or(0);
            let d2 = u16::from_str_radix(&g[8..12], 16).unwrap_or(0);
            let d3 = u16::from_str_radix(&g[12..16], 16).unwrap_or(0);
            out.extend_from_slice(&d1.to_le_bytes());
            out.extend_from_slice(&d2.to_le_bytes());
            out.extend_from_slice(&d3.to_le_bytes());
            for i in 0..8 {
                let b = u8::from_str_radix(&g[16 + i * 2..18 + i * 2], 16).unwrap_or(0);
                out.push(b);
            }
        }

        // Methods
        out.extend_from_slice(&(self.methods.len() as i32).to_le_bytes());
        for (c_idx, name) in &self.methods {
            // FG v23 uses 0x100 + the class table index. Unmarked IDs select
            // Winamp's legacy built-in classes instead.
            out.extend_from_slice(&(0x100 | *c_idx as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
        }

        // Variables (version 23: 14 bytes each)
        out.extend_from_slice(&(self.vars.len() as i32).to_le_bytes());
        for v in &self.vars {
            out.push(v.type_offset);
            out.push(u8::from(v.is_object));
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&v.u1.to_le_bytes());
            out.extend_from_slice(&v.u2.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.push(u8::from(v.global));
            out.push(u8::from(v.system));
        }

        // Constants
        out.extend_from_slice(&(self.constants.len() as i32).to_le_bytes());
        for (v_idx, val) in &self.constants {
            out.extend_from_slice(&v_idx.to_le_bytes());
            out.extend_from_slice(&(val.len() as u16).to_le_bytes());
            out.extend_from_slice(val.as_bytes());
        }

        // Bindings
        out.extend_from_slice(&(self.bindings.len() as i32).to_le_bytes());
        for (v, m, off) in &self.bindings {
            out.extend_from_slice(&v.to_le_bytes());
            out.extend_from_slice(&m.to_le_bytes());
            out.extend_from_slice(&off.to_le_bytes());
        }

        // Code
        out.extend_from_slice(&(self.code.len() as i32).to_le_bytes());
        out.extend_from_slice(&self.code);
        out
    }
}

fn infer_return_type(method: &str) -> String {
    match method.to_ascii_lowercase().as_str() {
        "getscriptgroup" | "getparent" | "findobject" | "getobject" | "enumobject" => {
            "group".into()
        }
        "getparentlayout" | "getlayout" | "getcurlayout" | "enumlayout" => "layout".into(),
        "getcontainer" | "enumcontainer" => "container".into(),
        "getregion" => "region".into(),
        _ => "guiobject".into(),
    }
}

/// Compiles `.m` source into Winamp 5 / walkit `.maki` bytecode.
pub fn compile_maki(source: &str) -> Result<Vec<u8>, String> {
    let tokens = tokenize(source)?;
    Compiler::new(tokens).compile()
}

/// Parses and disassembles a `.maki` binary using `walkit::maki::parser::parse`.
pub fn disassemble_maki(bytes: &[u8], name: &str) -> String {
    let prog = match parse(bytes, name) {
        Ok(p) => p,
        Err(e) => return format!("Parse error: {e}"),
    };
    let mut out = format!(
        "{name} | FG v{} | {} bytes | {} classes | {} methods | {} vars | {} bindings | {} ops\n",
        prog.version,
        bytes.len(),
        prog.classes.len(),
        prog.methods.len(),
        prog.variables.len(),
        prog.bindings.len(),
        prog.code.len()
    );
    out.push_str("\nBindings:\n");
    for b in &prog.bindings {
        let m = prog
            .methods
            .get(b.method)
            .map_or("?", |mr| mr.name.as_str());
        let cls = prog
            .methods
            .get(b.method)
            .map_or_else(String::new, |mr| prog.class_name(mr.class_index));
        out.push_str(&format!(
            "  var#{:<2} {cls}.{m}  -> op#{}\n",
            b.variable, b.code_index
        ));
    }
    out.push_str("\nBytecode:\n");
    for (idx, o) in prog.code.iter().enumerate().take(120) {
        let mnem = match o.opcode {
            op::PUSH => format!("PUSH var#{}", o.arg),
            op::POP => "POP".into(),
            op::POP_TO => format!("POP_TO var#{}", o.arg),
            op::EQ => "EQ".into(),
            op::NE => "NE".into(),
            op::GT => "GT".into(),
            op::GE => "GE".into(),
            op::LT => "LT".into(),
            op::LE => "LE".into(),
            op::JUMP_IF_NOT => format!("JUMP_IF_NOT op#{}", o.arg),
            op::JUMP_IF => format!("JUMP_IF op#{}", o.arg),
            op::JUMP => format!("JUMP op#{}", o.arg),
            op::CALL | op::CALL2 => {
                let m = prog.methods.get(o.arg as usize);
                match m {
                    Some(mr) => format!("CALL {}.{}", prog.class_name(mr.class_index), mr.name),
                    None => format!("CALL #{}", o.arg),
                }
            }
            op::CALL_GLOBAL => format!("CALL_GLOBAL op#{}", o.arg),
            op::RETURN => "RETURN".into(),
            op::COMPLETE => "COMPLETE".into(),
            op::MOV => "MOV".into(),
            op::POST_INC => "POST_INC".into(),
            op::POST_DEC => "POST_DEC".into(),
            op::PRE_INC => "PRE_INC".into(),
            op::PRE_DEC => "PRE_DEC".into(),
            op::ADD => "ADD".into(),
            op::SUB => "SUB".into(),
            op::MUL => "MUL".into(),
            op::DIV => "DIV".into(),
            op::MOD => "MOD".into(),
            op::NOT => "NOT".into(),
            op::NEG => "NEG".into(),
            op::LOG_AND => "LOG_AND".into(),
            op::LOG_OR => "LOG_OR".into(),
            op::NEW => format!("NEW {}", prog.class_name(o.arg as usize)),
            op::DELETE => "DELETE".into(),
            other => format!("OP(0x{other:02x}) {}", o.arg),
        };
        out.push_str(&format!("  {idx:04} [+{:04}]: {mnem}\n", o.offset));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_imports_reference_the_class_table() {
        let bytes = compile_maki(
            "Global Button b; System.onScriptLoaded() { b.show(); } b.onLeftClick() {}",
        )
        .unwrap();
        let program = parse(&bytes, "imports").unwrap();
        // Inspect the raw bytes: Walkit also accepts old, unmarked Studio imports.
        let mut offset = 12 + 16 * program.classes.len() + 4;
        assert_eq!(program.methods.len(), 3);
        for method in &program.methods {
            assert_eq!(
                &bytes[offset..offset + 4],
                &[method.class_index as u8, 1, 0, 0]
            );
            offset += 6 + method.name.len();
        }
    }

    #[test]
    fn native_returns_supply_a_value_without_completing_the_event_chain() {
        let bytes = compile_maki(
            r#"Function int f() { return 7; }
               System.onKeyDown(String key) { if (key == "a") return; f(); }
               System.onPlay() {}"#,
        )
        .unwrap();
        let program = parse(&bytes, "returns").unwrap();
        let code = &program.code;
        assert_eq!(code[program.bindings[0].code_index].opcode, op::POP_TO);
        assert!(code.iter().all(|i| i.opcode != op::COMPLETE));
        let values: Vec<_> = code
            .windows(2)
            .filter(|pair| pair[1].opcode == op::RETURN)
            .map(|pair| {
                assert_eq!(pair[0].opcode, op::PUSH);
                program.variables[pair[0].arg as usize].initial.as_int()
            })
            .collect();
        assert_eq!(values.first(), Some(&7));
        // The key handler has two exits and onPlay falls through.
        assert!(values.len() >= 4);
        assert!(values[1..].iter().all(|&value| value == 0));
    }
}
