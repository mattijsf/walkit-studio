// SPDX-License-Identifier: GPL-3.0-or-later

//! Decompiles compiled Winamp 5 / Wasabi `.maki` bytecode into readable MAKI `.m` source.
//!
//! Recovers:
//! - `#include "lib/std.mi"` and `Global` / local variable declarations with exact types
//! - Inline literal constants (strings, numbers, booleans)
//! - Canonical camelCase API method & event names from `spec/maki-docs.json`
//! - Friendly synthesized variable names inferred from `findObject("...")` / `getContainer("...")`
//! - Event handlers (`obj.onEvent(Type param) { ... }`) and user helper functions (`Function ...`)
//! - Structured control flow (`if` / `else if` / `else`, `while`, `return`)

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use walkit::maki::parser::parse;
use walkit::maki::program::{op, Program, VarDecl};
use walkit::maki::stdapi;
use walkit::maki::value::{format_double, Kind, Value};

use crate::docs_db::maki_db;

/// Decompiles a compiled `.maki` binary into readable MAKI `.m` source code.
pub fn decompile_maki(bytes: &[u8], name: &str) -> Result<String, String> {
    let prog = parse(bytes, name)?;
    Ok(Decompiler::new(&prog, name, bytes.len()).decompile())
}

#[derive(Clone, Debug)]
struct Expr {
    code: String,
    prec: u8,
    /// If this expression directly references a variable slot (for `MOV` dst / `INC` / `DEC`).
    var_idx: Option<usize>,
    /// If this expression is a string literal (for naming inference).
    str_lit: Option<String>,
}

impl Expr {
    fn atom(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            prec: 100,
            var_idx: None,
            str_lit: None,
        }
    }

    fn var(idx: usize, name: impl Into<String>) -> Self {
        Self {
            code: name.into(),
            prec: 100,
            var_idx: Some(idx),
            str_lit: None,
        }
    }

    fn str_literal(raw: &str) -> Self {
        Self {
            code: format!("\"{}\"", escape_maki_string(raw)),
            prec: 100,
            var_idx: None,
            str_lit: Some(raw.to_string()),
        }
    }

    fn wrapped(&self, min_prec: u8) -> String {
        if self.prec < min_prec {
            format!("({})", self.code)
        } else {
            self.code.clone()
        }
    }
}

#[derive(Clone, Debug)]
enum FuncKind {
    Event { var_idx: usize, event_name: String },
    Helper { name: String },
}

#[derive(Clone, Debug)]
struct FuncInfo {
    body_start: usize,
    end: usize,
    params: Vec<usize>,
    kind: FuncKind,
    returns_value: bool,
}

#[derive(Clone, Debug)]
enum Stmt {
    Line(String),
    If {
        cond: String,
        then_body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    While {
        cond: String,
        body: Vec<Stmt>,
    },
}

struct Decompiler<'a> {
    prog: &'a Program,
    name: &'a str,
    byte_len: usize,
    /// Inline literal representation for immutable constant variables.
    inline_const: HashMap<usize, Expr>,
    /// Human-readable identifier for every non-inline variable.
    var_names: HashMap<usize, String>,
    /// All functions/handlers ordered by `start`.
    funcs: Vec<FuncInfo>,
    /// Map from helper entry `code_index` -> index in `funcs`.
    helper_by_ip: HashMap<usize, usize>,
    /// Variable indices referenced inside each function (excluding params & inline constants).
    func_vars: Vec<BTreeSet<usize>>,
    /// Global variables declared at file scope.
    global_vars: BTreeSet<usize>,
    /// Variables never written to anywhere (used to strip mc.exe's dummy void-return sentinel).
    unwritten_vars: HashSet<usize>,
}

impl<'a> Decompiler<'a> {
    fn new(prog: &'a Program, name: &'a str, byte_len: usize) -> Self {
        let mut d = Self {
            prog,
            name,
            byte_len,
            inline_const: HashMap::new(),
            var_names: HashMap::new(),
            funcs: Vec::new(),
            helper_by_ip: HashMap::new(),
            func_vars: Vec::new(),
            global_vars: BTreeSet::new(),
            unwritten_vars: HashSet::new(),
        };
        d.analyze();
        d
    }

    fn analyze(&mut self) {
        let code = &self.prog.code;

        // 1. Discover which variables are ever written to or bound as event receivers.
        let mut written: HashSet<usize> = HashSet::new();
        let mut bound_vars: HashSet<usize> = HashSet::new();
        for b in &self.prog.bindings {
            bound_vars.insert(b.variable);
        }
        // Lightweight pass for POP_TO, MOV dst, PRE/POST INC/DEC, and receiver usage.
        let mut sim_vars: Vec<Option<usize>> = Vec::new();
        for (ip, o) in code.iter().enumerate() {
            match o.opcode {
                op::PUSH => sim_vars.push(Some(o.arg as usize)),
                op::POP => {
                    sim_vars.pop();
                }
                op::POP_TO => {
                    sim_vars.pop();
                    written.insert(o.arg as usize);
                }
                op::MOV => {
                    let src = sim_vars.pop().flatten();
                    if let Some(Some(dst)) = sim_vars.pop() {
                        written.insert(dst);
                    }
                    sim_vars.push(src);
                }
                op::POST_INC | op::POST_DEC | op::PRE_INC | op::PRE_DEC => {
                    if let Some(Some(v)) = sim_vars.pop() {
                        written.insert(v);
                    }
                    sim_vars.push(None);
                }
                op::CALL | op::CALL2 => {
                    let argc = self.method_argc(o.arg as usize, o.argc);
                    for _ in 0..argc {
                        sim_vars.pop();
                    }
                    sim_vars.pop(); // receiver
                    sim_vars.push(None);
                }
                op::EQ
                | op::NE
                | op::GT
                | op::GE
                | op::LT
                | op::LE
                | op::ADD
                | op::SUB
                | op::MUL
                | op::DIV
                | op::MOD
                | op::AND
                | op::OR
                | op::XOR
                | op::SHL
                | op::SHL2
                | op::SHR
                | op::SHR2
                | op::LOG_AND
                | op::LOG_OR
                | op::MEMBER => {
                    sim_vars.pop();
                    sim_vars.pop();
                    sim_vars.push(None);
                }
                op::NOT | op::BIT_NOT | op::NEG | op::DELETE => {
                    sim_vars.pop();
                    sim_vars.push(None);
                }
                op::NEW => sim_vars.push(None),
                op::JUMP_IF | op::JUMP_IF_NOT => {
                    sim_vars.pop();
                }
                op::RETURN | op::COMPLETE | op::JUMP | op::CALL_GLOBAL => {
                    // Reset lightweight var tracker on control-flow boundaries.
                    let _ = ip;
                    sim_vars.clear();
                }
                _ => {}
            }
        }

        // 2. Identify inline literal constants and record unwritten variables.
        for (idx, v) in self.prog.variables.iter().enumerate() {
            if !v.system && !written.contains(&idx) && !bound_vars.contains(&idx) {
                self.unwritten_vars.insert(idx);
            }
            if v.system || written.contains(&idx) || bound_vars.contains(&idx) {
                continue;
            }
            if let Some(cval) = &v.constant {
                if let Some(expr) = literal_expr_for_value(cval, v.kind) {
                    self.inline_const.insert(idx, expr);
                    continue;
                }
            }
            if !v.global && v.kind != Kind::Object {
                if let Some(expr) = literal_expr_for_value(&v.initial, v.kind) {
                    self.inline_const.insert(idx, expr);
                }
            }
        }

        // 3. Collect all function/handler entry points.
        let mut binding_by_ip: BTreeMap<usize, usize> = BTreeMap::new();
        for (bi, b) in self.prog.bindings.iter().enumerate() {
            if b.code_index < code.len() {
                binding_by_ip.entry(b.code_index).or_insert(bi);
            }
        }
        let mut helper_ips: BTreeSet<usize> = BTreeSet::new();
        for o in code {
            if o.opcode == op::CALL_GLOBAL {
                let target = o.arg as usize;
                if target < code.len() && !binding_by_ip.contains_key(&target) {
                    helper_ips.insert(target);
                }
            }
        }
        // Include op#0 if code starts with an unreferenced helper / prologue before the first binding.
        if !code.is_empty() && !binding_by_ip.contains_key(&0) {
            helper_ips.insert(0);
        }

        let mut all_starts: BTreeSet<usize> = BTreeSet::new();
        all_starts.extend(binding_by_ip.keys().copied());
        all_starts.extend(helper_ips.iter().copied());
        let starts_vec: Vec<usize> = all_starts.into_iter().collect();

        let mut helper_counter = 0usize;
        for (i, &start) in starts_vec.iter().enumerate() {
            let end = starts_vec.get(i + 1).copied().unwrap_or(code.len());
            let (params, body_start) = parse_prologue(code, start, end);
            let kind = if let Some(&bi) = binding_by_ip.get(&start) {
                let b = &self.prog.bindings[bi];
                let (_, ev) = self.method_display_name(b.method);
                FuncKind::Event {
                    var_idx: b.variable,
                    event_name: ev,
                }
            } else {
                helper_counter += 1;
                FuncKind::Helper {
                    name: format!("func_{helper_counter}"),
                }
            };

            let fi = self.funcs.len();
            if matches!(kind, FuncKind::Helper { .. }) {
                self.helper_by_ip.insert(start, fi);
            }
            self.funcs.push(FuncInfo {
                body_start,
                end,
                params,
                kind,
                returns_value: false,
            });
        }

        // Check which helper functions return a value (caller does NOT immediately POP after CALL_GLOBAL).
        for (ip, o) in code.iter().enumerate() {
            if o.opcode == op::CALL_GLOBAL {
                if let Some(&fi) = self.helper_by_ip.get(&(o.arg as usize)) {
                    let next_is_pop = code.get(ip + 1).is_some_and(|n| n.opcode == op::POP);
                    if !next_is_pop {
                        self.funcs[fi].returns_value = true;
                    }
                }
            }
        }

        // 4. Infer friendly variable names from findObject("...") / getContainer("...") / getLayout("...").
        let mut name_hints: HashMap<usize, String> = HashMap::new();
        for ip in 0..code.len() {
            let o = code[ip];
            if matches!(o.opcode, op::CALL | op::CALL2) {
                let Some(mr) = self.prog.methods.get(o.arg as usize) else {
                    continue;
                };
                if matches!(
                    mr.name.as_str(),
                    "findobject" | "getobject" | "getcontainer" | "getlayout" | "getregion"
                ) && ip >= 2
                    && ip + 1 < code.len()
                    && code[ip + 1].opcode == op::MOV
                {
                    // Pattern: PUSH dst; PUSH recv; PUSH str_arg; CALL findObject; MOV
                    if code[ip - 1].opcode == op::PUSH {
                        let arg_var = code[ip - 1].arg as usize;
                        if let Some(Expr {
                            str_lit: Some(raw), ..
                        }) = self.inline_const.get(&arg_var)
                        {
                            // Walk back past receiver PUSH (and possible nested call) to find dst PUSH
                            if ip >= 3 && code[ip - 3].opcode == op::PUSH {
                                let dst_var = code[ip - 3].arg as usize;
                                if dst_var < self.prog.variables.len()
                                    && !self.prog.variables[dst_var].system
                                    && !self.inline_const.contains_key(&dst_var)
                                {
                                    let hint = sanitize_ident(raw);
                                    if !hint.is_empty() {
                                        name_hints.entry(dst_var).or_insert(hint);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Assign unique names to all non-inline variables.
        let mut used_names: HashSet<String> = HashSet::new();
        for kw in [
            "int", "string", "float", "double", "boolean", "global", "function", "return", "if",
            "else", "while", "for", "new", "delete", "null", "true", "false", "void",
        ] {
            used_names.insert(kw.into());
        }
        // System variables first so `System` keeps its exact name.
        for (idx, v) in self.prog.variables.iter().enumerate() {
            if v.system {
                let base = if idx == 0 {
                    "System".to_string()
                } else {
                    self.var_type_name(v)
                };
                let name = unique_ident(&base, &mut used_names, false);
                self.var_names.insert(idx, name);
            }
        }
        used_names.insert("system".into());
        let mut prefix_counts: HashMap<String, usize> = HashMap::new();
        for (idx, v) in self.prog.variables.iter().enumerate() {
            if v.system || self.inline_const.contains_key(&idx) {
                continue;
            }
            let chosen = if let Some(hint) = name_hints.get(&idx) {
                unique_ident(hint, &mut used_names, false)
            } else {
                let prefix = default_var_prefix(&self.var_type_name(v));
                let n = prefix_counts.entry(prefix.clone()).or_insert(0);
                loop {
                    *n += 1;
                    let cand = format!("{prefix}_{n}");
                    if !used_names.contains(&cand.to_ascii_lowercase()) {
                        used_names.insert(cand.to_ascii_lowercase());
                        break cand;
                    }
                }
            };
            self.var_names.insert(idx, chosen);
        }

        // 5. Determine which variables belong at Global scope vs function-local scope.
        // Skip mc.exe's dummy void-return sentinel (`PUSH var#u; RETURN` where `var#u` is unwritten).
        let mut var_func_count: HashMap<usize, usize> = HashMap::new();
        for f in &self.funcs {
            let param_set: HashSet<usize> = f.params.iter().copied().collect();
            let mut vars = BTreeSet::new();
            for ip in f.body_start..f.end {
                let o = code[ip];
                if matches!(o.opcode, op::PUSH | op::POP_TO) {
                    let vi = o.arg as usize;
                    let is_void_return_sentinel = !f.returns_value
                        && o.opcode == op::PUSH
                        && self.unwritten_vars.contains(&vi)
                        && ip + 1 < f.end
                        && code[ip + 1].opcode == op::RETURN;
                    if is_void_return_sentinel {
                        continue;
                    }
                    if vi < self.prog.variables.len()
                        && !self.prog.variables[vi].system
                        && !self.inline_const.contains_key(&vi)
                        && !param_set.contains(&vi)
                    {
                        vars.insert(vi);
                    }
                }
            }
            for &vi in &vars {
                *var_func_count.entry(vi).or_insert(0) += 1;
            }
            self.func_vars.push(vars);
        }

        for (idx, v) in self.prog.variables.iter().enumerate() {
            if v.system || self.inline_const.contains_key(&idx) {
                continue;
            }
            let used_in = var_func_count.get(&idx).copied().unwrap_or(0);
            if used_in == 0 && !bound_vars.contains(&idx) {
                continue;
            }
            if v.global || bound_vars.contains(&idx) || used_in > 1 {
                self.global_vars.insert(idx);
            }
        }
    }

    fn decompile(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "// Decompiled from {} (FG v{}, {} bytes, {} bindings, {} ops)\n",
            self.name,
            self.prog.version,
            self.byte_len,
            self.prog.bindings.len(),
            self.prog.code.len()
        ));
        out.push_str(
            "// Note: Original variable names and comments are stripped during compilation.\n\n",
        );
        out.push_str("#include \"lib/std.mi\"\n\n");

        // Forward-declare helper functions
        let helper_indices: Vec<usize> = self
            .funcs
            .iter()
            .enumerate()
            .filter_map(|(i, f)| matches!(f.kind, FuncKind::Helper { .. }).then_some(i))
            .collect();
        if !helper_indices.is_empty() {
            for &fi in &helper_indices {
                out.push_str(&format!(
                    "Function {};\n",
                    self.helper_signature(&self.funcs[fi])
                ));
            }
            out.push('\n');
        }

        // Global variable declarations
        if !self.global_vars.is_empty() {
            for &vi in &self.global_vars {
                let v = &self.prog.variables[vi];
                let ty = self.var_type_name(v);
                let name = self.var_name(vi);
                if let Some(init) = non_default_init(v) {
                    out.push_str(&format!("Global {ty} {name} = {init};\n"));
                } else {
                    out.push_str(&format!("Global {ty} {name};\n"));
                }
            }
            out.push('\n');
        }

        // Emit event handlers first (most useful to skin authors), then helper functions.
        let mut ordered: Vec<usize> = Vec::with_capacity(self.funcs.len());
        for (i, f) in self.funcs.iter().enumerate() {
            if matches!(f.kind, FuncKind::Event { .. }) {
                ordered.push(i);
            }
        }
        ordered.extend(helper_indices);

        for (pos, fi) in ordered.into_iter().enumerate() {
            if pos > 0 {
                out.push('\n');
            }
            self.emit_function(fi, &mut out);
        }

        out
    }

    fn helper_signature(&self, f: &FuncInfo) -> String {
        let name = match &f.kind {
            FuncKind::Helper { name } => name.as_str(),
            FuncKind::Event { event_name, .. } => event_name.as_str(),
        };
        let params = self.format_params(&f.params);
        if f.returns_value {
            format!("Int {name}({params})")
        } else {
            format!("{name}({params})")
        }
    }

    fn format_params(&self, params: &[usize]) -> String {
        params
            .iter()
            .map(|&vi| {
                let ty = self
                    .prog
                    .variables
                    .get(vi)
                    .map_or_else(|| "Int".into(), |v| self.var_type_name(v));
                format!("{ty} {}", self.var_name(vi))
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn emit_function(&self, fi: usize, out: &mut String) {
        let f = &self.funcs[fi];
        match &f.kind {
            FuncKind::Event {
                var_idx,
                event_name,
                ..
            } => {
                let recv = self.var_name(*var_idx);
                let params = self.format_params(&f.params);
                out.push_str(&format!("{recv}.{event_name}({params}) {{\n"));
            }
            FuncKind::Helper { .. } => {
                out.push_str(&format!("{} {{\n", self.helper_signature(f)));
            }
        }

        // Local variable declarations (variables used solely in this function)
        let locals: Vec<usize> = self.func_vars[fi]
            .iter()
            .copied()
            .filter(|vi| !self.global_vars.contains(vi))
            .collect();
        for vi in &locals {
            let v = &self.prog.variables[*vi];
            let ty = self.var_type_name(v);
            let name = self.var_name(*vi);
            out.push_str(&format!("  {ty} {name};\n"));
        }

        let mut stmts = self.decompile_range(f.body_start, f.end, f.returns_value);
        // Strip redundant trailing `return;` on void handlers/functions
        if !f.returns_value {
            if let Some(Stmt::Line(s)) = stmts.last() {
                if s == "return;" {
                    stmts.pop();
                }
            }
        }
        emit_stmts(&stmts, 1, out);
        out.push_str("}\n");
    }

    fn decompile_range(&self, start: usize, end: usize, returns_value: bool) -> Vec<Stmt> {
        let code = &self.prog.code;
        let mut stmts: Vec<Stmt> = Vec::new();
        let mut stack: Vec<Expr> = Vec::new();
        let mut ip = start;
        // Track the instruction index where the current expression on the stack began (for while detection).
        let mut expr_start_ip: Option<usize> = None;

        while ip < end && ip < code.len() {
            if stack.is_empty() {
                expr_start_ip = Some(ip);
            }
            let o = code[ip];
            match o.opcode {
                op::PUSH => {
                    let vi = o.arg as usize;
                    if let Some(c) = self.inline_const.get(&vi) {
                        stack.push(c.clone());
                    } else {
                        stack.push(Expr::var(vi, self.var_name(vi)));
                    }
                }
                op::POP => {
                    if let Some(e) = stack.pop() {
                        // Emit statement for side-effectful expressions (assignments, calls, inc/dec, delete)
                        if !e.code.is_empty() {
                            stmts.push(Stmt::Line(format!("{};", e.code)));
                        }
                    }
                }
                op::POP_TO => {
                    let vi = o.arg as usize;
                    let val = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    stmts.push(Stmt::Line(format!("{} = {};", self.var_name(vi), val.code)));
                }
                op::MOV => {
                    let src = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    let dst = stack.pop().unwrap_or_else(|| Expr::atom("_"));
                    stack.push(Expr {
                        code: format!("{} = {}", dst.code, src.wrapped(10)),
                        prec: 10,
                        var_idx: dst.var_idx,
                        str_lit: None,
                    });
                }
                op::POST_INC | op::POST_DEC => {
                    let sym = if o.opcode == op::POST_INC { "++" } else { "--" };
                    let v = stack.pop().unwrap_or_else(|| Expr::atom("_"));
                    stack.push(Expr {
                        code: format!("{}{sym}", v.wrapped(90)),
                        prec: 90,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::PRE_INC | op::PRE_DEC => {
                    let sym = if o.opcode == op::PRE_INC { "++" } else { "--" };
                    let v = stack.pop().unwrap_or_else(|| Expr::atom("_"));
                    stack.push(Expr {
                        code: format!("{sym}{}", v.wrapped(90)),
                        prec: 90,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::NOT => {
                    let v = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    stack.push(Expr {
                        code: format!("!{}", v.wrapped(90)),
                        prec: 90,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::BIT_NOT => {
                    let v = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    stack.push(Expr {
                        code: format!("~{}", v.wrapped(90)),
                        prec: 90,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::NEG => {
                    let v = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    stack.push(Expr {
                        code: format!("-{}", v.wrapped(90)),
                        prec: 90,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::DELETE => {
                    let v = stack.pop().unwrap_or_else(|| Expr::atom("NULL"));
                    stack.push(Expr {
                        code: format!("delete {}", v.wrapped(90)),
                        prec: 90,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::NEW => {
                    let cls = self.prog.class_name(o.arg as usize);
                    stack.push(Expr {
                        code: format!("new {cls}"),
                        prec: 90,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::MEMBER => {
                    let name_e = stack.pop().unwrap_or_else(|| Expr::atom("field"));
                    let owner = stack.pop().unwrap_or_else(|| Expr::atom("this"));
                    let member_name = name_e
                        .str_lit
                        .unwrap_or_else(|| name_e.code.trim_matches('"').to_string());
                    stack.push(Expr::atom(format!("{}.{member_name}", owner.wrapped(100))));
                }
                op::EQ
                | op::NE
                | op::GT
                | op::GE
                | op::LT
                | op::LE
                | op::ADD
                | op::SUB
                | op::MUL
                | op::DIV
                | op::MOD
                | op::AND
                | op::OR
                | op::XOR
                | op::SHL
                | op::SHL2
                | op::SHR
                | op::SHR2
                | op::LOG_AND
                | op::LOG_OR => {
                    let (sym, prec) = binary_op_info(o.opcode);
                    let b = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    let a = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    let right_min = if matches!(o.opcode, op::SUB | op::DIV | op::MOD) {
                        prec + 1
                    } else {
                        prec
                    };
                    stack.push(Expr {
                        code: format!("{} {sym} {}", a.wrapped(prec), b.wrapped(right_min)),
                        prec,
                        var_idx: None,
                        str_lit: None,
                    });
                }
                op::CALL | op::CALL2 => {
                    let mi = o.arg as usize;
                    let argc = self.method_argc(mi, o.argc);
                    let mut args = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        args.push(stack.pop().unwrap_or_else(|| Expr::atom("0")).code);
                    }
                    let recv = stack.pop().unwrap_or_else(|| Expr::atom("System"));
                    let (_, mname) = self.method_display_name(mi);
                    let call = format!("{}.{mname}({})", recv.wrapped(100), args.join(", "));
                    stack.push(Expr::atom(call));
                }
                op::CALL_GLOBAL => {
                    let target = o.arg as usize;
                    if let Some(&fi) = self.helper_by_ip.get(&target) {
                        let callee = &self.funcs[fi];
                        let fname = match &callee.kind {
                            FuncKind::Helper { name } => name.clone(),
                            FuncKind::Event { event_name, .. } => event_name.clone(),
                        };
                        let mut args = Vec::with_capacity(callee.params.len());
                        for _ in 0..callee.params.len() {
                            args.push(stack.pop().unwrap_or_else(|| Expr::atom("0")).code);
                        }
                        // Caller pushes last param first (same convention as events/methods)
                        let call = format!("{fname}({})", args.join(", "));
                        stack.push(Expr::atom(call));
                    } else {
                        stack.push(Expr::atom(format!("call_op_{target}()")));
                    }
                }
                op::COMPLETE => {
                    // Handler prologue boundary (ignore if encountered mid-body)
                }
                op::RETURN => {
                    if let Some(val) = stack.pop() {
                        let is_dummy_void = !returns_value
                            && val
                                .var_idx
                                .is_some_and(|vi| self.unwritten_vars.contains(&vi));
                        if is_dummy_void {
                            stmts.push(Stmt::Line("return;".into()));
                        } else {
                            stmts.push(Stmt::Line(format!("return {};", val.code)));
                        }
                    } else if returns_value {
                        stmts.push(Stmt::Line("return 0;".into()));
                    } else {
                        stmts.push(Stmt::Line("return;".into()));
                    }
                }
                op::JUMP_IF_NOT | op::JUMP_IF => {
                    let cond_raw = stack.pop().unwrap_or_else(|| Expr::atom("0"));
                    let cond = if o.opcode == op::JUMP_IF_NOT {
                        cond_raw.code
                    } else {
                        format!("!{}", cond_raw.wrapped(90))
                    };
                    let target = o.arg as usize;
                    let cond_origin = expr_start_ip.unwrap_or(ip);

                    if target > ip && target <= end {
                        // 1. Check for `while (cond) { body }`: instruction at `target - 1` jumps back to `cond_origin`
                        if target >= 2
                            && code[target - 1].opcode == op::JUMP
                            && (code[target - 1].arg as usize) <= cond_origin
                            && (code[target - 1].arg as usize) >= start
                        {
                            let body = self.decompile_range(ip + 1, target - 1, returns_value);
                            stmts.push(Stmt::While { cond, body });
                            ip = target;
                            continue;
                        }

                        // 2. Check for `if (cond) { then } else { else }`:
                        // `code[target - 1]` is a forward `JUMP merge` with `target < merge <= end`.
                        if target > ip + 1 && code[target - 1].opcode == op::JUMP {
                            let merge = code[target - 1].arg as usize;
                            if merge > target && merge <= end {
                                let then_body =
                                    self.decompile_range(ip + 1, target - 1, returns_value);
                                let else_body = self.decompile_range(target, merge, returns_value);
                                stmts.push(Stmt::If {
                                    cond,
                                    then_body,
                                    else_body,
                                });
                                ip = merge;
                                continue;
                            }
                        }

                        // 3. Plain `if (cond) { then }`
                        let then_body = self.decompile_range(ip + 1, target, returns_value);
                        stmts.push(Stmt::If {
                            cond,
                            then_body,
                            else_body: Vec::new(),
                        });
                        ip = target;
                        continue;
                    }

                    // Fallback for unstructured jump
                    stmts.push(Stmt::Line(format!("// if (!({cond})) goto op#{target};")));
                }
                op::JUMP => {
                    let target = o.arg as usize;
                    if target == end {
                        // Jump to function end acts as early return
                        stmts.push(Stmt::Line("return;".into()));
                    } else if target > ip && target < end {
                        // Unstructured forward skip
                        stmts.push(Stmt::Line(format!("// goto op#{target};")));
                    } else {
                        stmts.push(Stmt::Line(format!("// goto op#{target};")));
                    }
                }
                other => {
                    stmts.push(Stmt::Line(format!("// op 0x{other:02x} arg={}", o.arg)));
                }
            }
            ip += 1;
        }

        // Flush any remaining stack expression (shouldn't happen on well-formed scripts)
        for e in stack {
            if !e.code.is_empty() {
                stmts.push(Stmt::Line(format!("{};", e.code)));
            }
        }
        stmts
    }

    fn var_name(&self, idx: usize) -> String {
        self.var_names
            .get(&idx)
            .cloned()
            .unwrap_or_else(|| format!("var_{idx}"))
    }

    fn var_type_name(&self, v: &VarDecl) -> String {
        match v.kind {
            Kind::Int => "Int".into(),
            Kind::Float => "Float".into(),
            Kind::Double => "Double".into(),
            Kind::Boolean => "Boolean".into(),
            Kind::String => "String".into(),
            Kind::Object => v
                .guid
                .as_deref()
                .and_then(stdapi::class)
                .map(|c| c.name.to_string())
                .unwrap_or_else(|| "GuiObject".into()),
        }
    }

    fn method_argc(&self, method_idx: usize, op_argc: i32) -> usize {
        if op_argc >= 0 {
            return op_argc as usize;
        }
        let Some(mr) = self.prog.methods.get(method_idx) else {
            return 0;
        };
        let Some(guid) = self.prog.classes.get(mr.class_index) else {
            return 0;
        };
        stdapi::method(guid, &mr.name).map_or(0, |m| m.params as usize)
    }

    fn method_display_name(&self, method_idx: usize) -> (String, String) {
        let Some(mr) = self.prog.methods.get(method_idx) else {
            return ("Object".into(), format!("method_{method_idx}"));
        };
        let cls = self.prog.class_name(mr.class_index);
        let canonical = canonical_method_name(&cls, &mr.name);
        (cls, canonical)
    }
}

fn parse_prologue(
    code: &[walkit::maki::program::Op],
    start: usize,
    end: usize,
) -> (Vec<usize>, usize) {
    let mut params = Vec::new();
    let mut ip = start;
    while ip < end && code[ip].opcode == op::POP_TO {
        params.push(code[ip].arg as usize);
        ip += 1;
    }
    if ip < end && code[ip].opcode == op::COMPLETE {
        ip += 1;
    }
    (params, ip)
}

fn canonical_method_name(class_name: &str, lower_name: &str) -> String {
    let db = maki_db();
    for (_, m) in db.members_for_class(class_name) {
        if m.name.eq_ignore_ascii_case(lower_name) {
            return m
                .sig
                .split('(')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&m.name)
                .to_string();
        }
    }
    // Also search across all classes in case method was invoked via base/alias GUID
    for c in &db.classes {
        for m in c.methods.iter().chain(c.events.iter()) {
            if m.name.eq_ignore_ascii_case(lower_name) {
                return m
                    .sig
                    .split('(')
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&m.name)
                    .to_string();
            }
        }
    }
    lower_name.to_string()
}

fn literal_expr_for_value(val: &Value, kind: Kind) -> Option<Expr> {
    match val {
        Value::Str(s) => Some(Expr::str_literal(s)),
        Value::Bool(b) => Some(Expr::atom(if *b { "1" } else { "0" })),
        Value::Int(i) => {
            if kind == Kind::Boolean {
                Some(Expr::atom(if *i != 0 { "1" } else { "0" }))
            } else {
                Some(Expr::atom(i.to_string()))
            }
        }
        Value::Num(n) => Some(Expr::atom(format_double(*n))),
        Value::Null => match kind {
            Kind::String => Some(Expr::str_literal("")),
            Kind::Int | Kind::Boolean => Some(Expr::atom("0")),
            Kind::Float | Kind::Double => Some(Expr::atom("0.0")),
            Kind::Object => None,
        },
        Value::Obj(_) => None,
    }
}

fn non_default_init(v: &VarDecl) -> Option<String> {
    if let Some(c) = &v.constant {
        if let Some(e) = literal_expr_for_value(c, v.kind) {
            return Some(e.code);
        }
    }
    match &v.initial {
        Value::Int(i) if *i != 0 => Some(i.to_string()),
        Value::Num(n) if *n != 0.0 => Some(format_double(*n)),
        Value::Str(s) if !s.is_empty() => Some(format!("\"{}\"", escape_maki_string(s))),
        _ => None,
    }
}

fn binary_op_info(opcode: u8) -> (&'static str, u8) {
    match opcode {
        op::MUL => ("*", 80),
        op::DIV => ("/", 80),
        op::MOD => ("%", 80),
        op::ADD => ("+", 70),
        op::SUB => ("-", 70),
        op::SHL | op::SHL2 => ("<<", 65),
        op::SHR | op::SHR2 => (">>", 65),
        op::LT => ("<", 60),
        op::LE => ("<=", 60),
        op::GT => (">", 60),
        op::GE => (">=", 60),
        op::EQ => ("==", 55),
        op::NE => ("!=", 55),
        op::AND => ("&", 50),
        op::XOR => ("^", 45),
        op::OR => ("|", 40),
        op::LOG_AND => ("&&", 35),
        op::LOG_OR => ("||", 30),
        _ => ("?", 50),
    }
}

fn emit_stmts(stmts: &[Stmt], indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    for s in stmts {
        match s {
            Stmt::Line(line) => {
                out.push_str(&pad);
                out.push_str(line);
                out.push('\n');
            }
            Stmt::While { cond, body } => {
                out.push_str(&format!("{pad}while ({cond}) {{\n"));
                emit_stmts(body, indent + 1, out);
                out.push_str(&format!("{pad}}}\n"));
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                emit_if(cond, then_body, else_body, indent, false, out);
            }
        }
    }
}

fn emit_if(
    cond: &str,
    then_body: &[Stmt],
    else_body: &[Stmt],
    indent: usize,
    is_else_if: bool,
    out: &mut String,
) {
    let pad = "  ".repeat(indent);
    if is_else_if {
        out.push_str(&format!(" else if ({cond}) {{\n"));
    } else {
        out.push_str(&format!("{pad}if ({cond}) {{\n"));
    }
    emit_stmts(then_body, indent + 1, out);
    if else_body.is_empty() {
        out.push_str(&format!("{pad}}}\n"));
    } else if else_body.len() == 1 {
        if let Stmt::If {
            cond: c2,
            then_body: t2,
            else_body: e2,
        } = &else_body[0]
        {
            out.push_str(&format!("{pad}}}"));
            emit_if(c2, t2, e2, indent, true, out);
            return;
        }
        out.push_str(&format!("{pad}}} else {{\n"));
        emit_stmts(else_body, indent + 1, out);
        out.push_str(&format!("{pad}}}\n"));
    } else {
        out.push_str(&format!("{pad}}} else {{\n"));
        emit_stmts(else_body, indent + 1, out);
        out.push_str(&format!("{pad}}}\n"));
    }
}

fn escape_maki_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn sanitize_ident(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.as_bytes()[0].is_ascii_digit() {
        format!("obj_{trimmed}")
    } else {
        trimmed
    }
}

fn unique_ident(base: &str, used: &mut HashSet<String>, always_number: bool) -> String {
    if !always_number && !used.contains(&base.to_ascii_lowercase()) {
        used.insert(base.to_ascii_lowercase());
        return base.to_string();
    }
    let mut n = 1usize;
    loop {
        let cand = format!("{base}_{n}");
        if !used.contains(&cand.to_ascii_lowercase()) {
            used.insert(cand.to_ascii_lowercase());
            return cand;
        }
        n += 1;
    }
}

fn default_var_prefix(type_name: &str) -> String {
    match type_name.to_ascii_lowercase().as_str() {
        "int" => "i".into(),
        "string" => "str".into(),
        "float" => "f".into(),
        "double" => "d".into(),
        "boolean" => "flag".into(),
        "button" => "btn".into(),
        "togglebutton" => "toggle".into(),
        "guiobject" => "obj".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maki_compiler::compile_maki;
    use crate::project::load_template;

    #[test]
    fn decompiles_real_walkit_modern_eq_maki() {
        let proj = load_template("walkit_modern");
        let bytes = proj
            .files
            .get("scripts/eq.maki")
            .expect("walkit-modern scripts/eq.maki");
        let src = decompile_maki(bytes, "scripts/eq.maki").expect("decompile eq.maki");
        assert!(src.contains("#include \"lib/std.mi\""), "{src}");
        assert!(src.contains("System.onScriptLoaded()"), "{src}");
        assert!(src.contains("findObject(\"eq.max\")"), "{src}");
        assert!(src.contains("onLeftClick()"), "{src}");
        assert!(src.contains("setEqBand("), "{src}");
        // Decompiled output should also cleanly recompile with our MAKI compiler
        let recompiled = compile_maki(&src).expect("recompile decompiled eq.maki");
        assert!(recompiled.starts_with(b"FG"));
    }

    #[test]
    fn decompiles_compiled_if_else_and_while() {
        let m_src = r#"
#include "lib/std.mi"
Global Int counter;
Global Button btn;

System.onScriptLoaded() {
  Group g = System.getScriptGroup();
  btn = g.findObject("play");
  counter = 0;
  while (counter < 3) {
    counter = counter + 1;
  }
}

btn.onLeftClick() {
  if (counter > 1) {
    counter = 0;
  } else {
    counter = 2;
  }
}
"#;
        let bytecode = compile_maki(m_src).expect("compile");
        let dec = decompile_maki(&bytecode, "test.maki").expect("decompile");
        assert!(dec.contains("System.onScriptLoaded()"), "{dec}");
        assert!(dec.contains("while ("), "{dec}");
        assert!(dec.contains("if ("), "{dec}");
        assert!(dec.contains("} else {"), "{dec}");
        assert!(dec.contains("play.onLeftClick()"), "{dec}");
    }
}
