//! The meshora modeling language: lexer, parser and evaluator.
//!
//! ```text
//! oak  = wood(color: #b98a58)
//! top  = box(1.2, 0.04, 0.7, round: 0.01).move(0, 0.74, 0).mat(oak)
//! leg  = cylinder(0.025, 0.72).move(0.55, 0.36, 0.3).mat(oak).grain(y)
//! legs = leg.mirror(x).mirror(z)
//! export top, legs
//! ```
use crate::csg;
use crate::material::{self, Material, Param};
use crate::math::*;
use crate::mesh::*;
use crate::prim;
use crate::sdf::Shape;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub struct Error {
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "line {}:{}: {}", self.line, self.col, self.msg)
    }
}

pub(crate) fn err<T>(pos: (usize, usize), msg: impl Into<String>) -> Result<T, Error> {
    Err(Error { line: pos.0, col: pos.1, msg: msg.into() })
}

// ---------------------------------------------------------------- lexer

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Num(f64),
    Str(String),
    Color(String),
    Sym(char),
    /// `..` in `for i in 0..12`
    DotDot,
    Newline,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    t: Tok,
    pos: (usize, usize),
}

fn lex(src: &str) -> Result<Vec<Token>, Error> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let (mut line, mut col) = (1usize, 1usize);
    let mut out: Vec<Token> = Vec::new();
    let mut depth = 0i32;
    macro_rules! adv {
        () => {{
            if chars[i] == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            i += 1;
        }};
    }
    while i < chars.len() {
        let c = chars[i];
        let pos = (line, col);
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                adv!();
            }
            continue;
        }
        if c == '\n' || c == ';' {
            adv!();
            if depth > 0 {
                continue;
            }
            // continuation: the next line that holds code starts with '.' or an operator
            // (+ - & * /), or this line ends with an operator, ',', '=' or ':' (blank lines and
            // comment-only lines in between are skipped)
            let mut j = i;
            loop {
                while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t' || chars[j] == '\r' || chars[j] == '\n') {
                    j += 1;
                }
                if j + 1 < chars.len() && chars[j] == '/' && chars[j + 1] == '/' {
                    while j < chars.len() && chars[j] != '\n' {
                        j += 1;
                    }
                    continue;
                }
                break;
            }
            let at = |k: usize| chars.get(k).copied().unwrap_or('\0');
            let next_dot = at(j) == '.' && !at(j + 1).is_ascii_digit();
            let next_op = matches!(at(j), '+' | '-' | '&' | '*') || (at(j) == '/' && at(j + 1) != '/');
            let prev_op = matches!(out.last().map(|t| &t.t), Some(Tok::Sym('+' | '-' | '&' | ',' | '=' | '*' | '/' | '%' | ':')));
            if next_dot || next_op || prev_op {
                continue;
            }
            if !matches!(out.last().map(|t| &t.t), Some(Tok::Newline) | None) {
                out.push(Token { t: Tok::Newline, pos });
            }
            continue;
        }
        if c.is_whitespace() {
            adv!();
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) {
            let st = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || (chars[i] == '.' && !(i + 1 < chars.len() && chars[i + 1] == '.')) || chars[i] == 'e' || ((chars[i] == '-' || chars[i] == '+') && i > st && chars[i - 1] == 'e')) {
                adv!();
            }
            let s: String = chars[st..i].iter().collect();
            let mut v: f64 = s.parse().map_err(|_| Error { line: pos.0, col: pos.1, msg: format!("bad number '{s}'") })?;
            // unit suffixes: mm, cm, m, deg
            let st2 = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                adv!();
            }
            let suf: String = chars[st2..i].iter().collect();
            match suf.as_str() {
                "" | "m" | "deg" => {}
                "cm" => v /= 100.0,
                "mm" => v /= 1000.0,
                _ => return err(pos, format!("unknown unit '{suf}' after number (use mm, cm, m or deg)")),
            }
            out.push(Token { t: Tok::Num(v), pos });
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let st = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                adv!();
            }
            out.push(Token { t: Tok::Ident(chars[st..i].iter().collect()), pos });
            continue;
        }
        if c == '#' {
            let st = i;
            adv!();
            while i < chars.len() && chars[i].is_ascii_hexdigit() {
                adv!();
            }
            let s: String = chars[st..i].iter().collect();
            if s.len() != 4 && s.len() != 7 {
                return err(pos, format!("bad color '{s}' (use #rgb or #rrggbb)"));
            }
            out.push(Token { t: Tok::Color(s), pos });
            continue;
        }
        if c == '"' || c == '\'' {
            let q = c;
            adv!();
            let st = i;
            while i < chars.len() && chars[i] != q && chars[i] != '\n' {
                adv!();
            }
            if i >= chars.len() || chars[i] != q {
                return err(pos, "unterminated string");
            }
            let s: String = chars[st..i].iter().collect();
            adv!();
            out.push(Token { t: Tok::Str(s), pos });
            continue;
        }
        if c == '.' && i + 1 < chars.len() && chars[i + 1] == '.' {
            adv!();
            adv!();
            out.push(Token { t: Tok::DotDot, pos });
            continue;
        }
        if "()[],:=.+-*/%&".contains(c) {
            if c == '(' || c == '[' {
                depth += 1;
            }
            if c == ')' || c == ']' {
                depth -= 1;
            }
            adv!();
            out.push(Token { t: Tok::Sym(c), pos });
            continue;
        }
        return err(pos, format!("unexpected character '{c}'"));
    }
    out.push(Token { t: Tok::Newline, pos: (line, col) });
    out.push(Token { t: Tok::Eof, pos: (line, col) });
    Ok(out)
}

// ---------------------------------------------------------------- parser

#[derive(Clone, Debug)]
enum Expr {
    Num(f64),
    Str(String),
    Color(String),
    Ident(String),
    List(Vec<Node>),
    Call(String, Vec<Arg>),
    Method(Box<Node>, String, Vec<Arg>),
    Bin(char, Box<Node>, Box<Node>),
    /// `list[i]`: item i, counted from 0 (-1 = the last one)
    Index(Box<Node>, Box<Node>),
    Neg(Box<Node>),
    /// `for i in <iter>: body`; iter is a count, a list, or `a..b` (end excluded)
    For(String, Box<Node>, Option<Box<Node>>, Box<Node>),
}

#[derive(Clone, Debug)]
struct Arg {
    name: Option<String>,
    val: Node,
}

#[derive(Clone, Debug)]
struct Node {
    e: Expr,
    pos: (usize, usize),
}

#[derive(Clone, Debug)]
enum Stmt {
    Assign(String, Node),
    Export(Vec<(String, Node)>),
    Set(String, Node),
    /// `name(a, b, c: default) = body`
    Def(String, Vec<(String, Option<Node>)>, Node),
}

struct Parser {
    toks: Vec<Token>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.i].t
    }
    fn pos(&self) -> (usize, usize) {
        self.toks[self.i].pos
    }
    fn next(&mut self) -> Token {
        let t = self.toks[self.i].clone();
        if self.i < self.toks.len() - 1 {
            self.i += 1;
        }
        t
    }
    fn expect(&mut self, c: char) -> Result<(), Error> {
        if *self.peek() == Tok::Sym(c) {
            self.next();
            Ok(())
        } else {
            err(self.pos(), format!("expected '{c}' but found {}", describe(self.peek())))
        }
    }
    fn program(&mut self) -> Result<Vec<(Stmt, (usize, usize))>, Error> {
        let mut out = Vec::new();
        loop {
            while *self.peek() == Tok::Newline {
                self.next();
            }
            if *self.peek() == Tok::Eof {
                break;
            }
            let pos = self.pos();
            let s = self.stmt()?;
            out.push((s, pos));
            match self.peek() {
                Tok::Newline | Tok::Eof => {}
                t => return err(self.pos(), format!("unexpected {} (one statement per line)", describe(t))),
            }
        }
        Ok(out)
    }
    fn stmt(&mut self) -> Result<Stmt, Error> {
        let pos = self.pos();
        if let Tok::Ident(id) = self.peek().clone() {
            if id == "export" {
                self.next();
                let mut items = Vec::new();
                loop {
                    let p = self.pos();
                    // name: expr  |  expr
                    let named = matches!(self.peek(), Tok::Ident(_)) && self.toks.get(self.i + 1).map(|t| t.t == Tok::Sym(':')).unwrap_or(false);
                    if named {
                        let name = if let Tok::Ident(n) = self.next().t { n } else { unreachable!() };
                        self.next();
                        let e = self.expr()?;
                        items.push((name, e));
                    } else {
                        let e = self.expr()?;
                        let name = match &e.e {
                            Expr::Ident(n) => n.clone(),
                            _ => format!("part{}", p.0),
                        };
                        items.push((name, e));
                    }
                    if *self.peek() == Tok::Sym(',') {
                        self.next();
                        continue;
                    }
                    break;
                }
                return Ok(Stmt::Export(items));
            }
            if id == "set" {
                self.next();
                let name = match self.next().t {
                    Tok::Ident(n) => n,
                    t => return err(pos, format!("expected a setting name after 'set', found {}", describe(&t))),
                };
                if *self.peek() == Tok::Sym('=') {
                    self.next();
                }
                let e = self.expr()?;
                return Ok(Stmt::Set(name, e));
            }
            if self.toks.get(self.i + 1).map(|t| t.t == Tok::Sym('=')).unwrap_or(false) {
                self.next();
                self.next();
                let e = self.expr()?;
                return Ok(Stmt::Assign(id, e));
            }
            if self.is_def() {
                self.next();
                self.next();
                let mut params: Vec<(String, Option<Node>)> = Vec::new();
                while *self.peek() != Tok::Sym(')') {
                    let p = self.pos();
                    let pname = match self.next().t {
                        Tok::Ident(n) => n,
                        t => return err(p, format!("{id}: parameter names must be plain names like x or size, found {}", describe(&t))),
                    };
                    if params.iter().any(|(n, _)| *n == pname) {
                        return err(p, format!("{id}: parameter '{pname}' is listed twice"));
                    }
                    let def = if *self.peek() == Tok::Sym(':') {
                        self.next();
                        Some(self.expr()?)
                    } else {
                        if params.iter().any(|(_, d)| d.is_some()) {
                            return err(p, format!("{id}: '{pname}' needs a default (parameters with defaults go last)"));
                        }
                        None
                    };
                    params.push((pname, def));
                    if *self.peek() == Tok::Sym(',') {
                        self.next();
                    } else if *self.peek() != Tok::Sym(')') {
                        return err(self.pos(), format!("expected ',' or ')' in parameter list, found {}", describe(self.peek())));
                    }
                }
                self.expect(')')?;
                self.expect('=')?;
                let body = self.expr()?;
                return Ok(Stmt::Def(id, params, body));
            }
        }
        let e = self.expr()?;
        let _ = e;
        err(pos, "a line must be `name = ...`, `name(a, b) = ...` (your own shape), `export name` or `set option = value`")
    }
    /// `name(...) =` at the start of a line: a definition, not a call.
    fn is_def(&self) -> bool {
        if self.toks.get(self.i + 1).map(|t| t.t != Tok::Sym('(')).unwrap_or(true) {
            return false;
        }
        let mut d = 0i32;
        let mut k = self.i + 1;
        while let Some(t) = self.toks.get(k) {
            match t.t {
                Tok::Sym('(') => d += 1,
                Tok::Sym(')') => {
                    d -= 1;
                    if d == 0 {
                        return self.toks.get(k + 1).map(|t| t.t == Tok::Sym('=')).unwrap_or(false);
                    }
                }
                Tok::Newline | Tok::Eof => return false,
                _ => {}
            }
            k += 1;
        }
        false
    }
    fn expr(&mut self) -> Result<Node, Error> {
        let mut l = self.mul()?;
        while let Tok::Sym(c @ ('+' | '-' | '&')) = *self.peek() {
            let pos = self.pos();
            self.next();
            let r = self.mul()?;
            l = Node { e: Expr::Bin(c, Box::new(l), Box::new(r)), pos };
        }
        Ok(l)
    }
    fn mul(&mut self) -> Result<Node, Error> {
        let mut l = self.unary()?;
        while let Tok::Sym(c @ ('*' | '/' | '%')) = *self.peek() {
            let pos = self.pos();
            self.next();
            let r = self.unary()?;
            l = Node { e: Expr::Bin(c, Box::new(l), Box::new(r)), pos };
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Node, Error> {
        if *self.peek() == Tok::Sym('-') {
            let pos = self.pos();
            self.next();
            let e = self.unary()?;
            return Ok(Node { e: Expr::Neg(Box::new(e)), pos });
        }
        self.postfix()
    }
    fn postfix(&mut self) -> Result<Node, Error> {
        let mut e = self.primary()?;
        while matches!(self.peek(), Tok::Sym('.') | Tok::Sym('[')) {
            if *self.peek() == Tok::Sym('[') {
                // list[i]; a list right after another list item is a forgotten comma
                if matches!(e.e, Expr::List(_) | Expr::Num(_)) {
                    break;
                }
                let pos = self.pos();
                self.next();
                let i = self.expr()?;
                self.expect(']')?;
                e = Node { e: Expr::Index(Box::new(e), Box::new(i)), pos };
                continue;
            }
            self.next();
            let pos = self.pos();
            let name = match self.next().t {
                Tok::Ident(n) => n,
                t => return err(pos, format!("expected a method name after '.', found {}", describe(&t))),
            };
            let args = if *self.peek() == Tok::Sym('(') { self.args()? } else { Vec::new() };
            e = Node { e: Expr::Method(Box::new(e), name, args), pos };
        }
        Ok(e)
    }
    fn args(&mut self) -> Result<Vec<Arg>, Error> {
        self.expect('(')?;
        let mut out = Vec::new();
        while *self.peek() != Tok::Sym(')') {
            let named = matches!(self.peek(), Tok::Ident(_)) && self.toks.get(self.i + 1).map(|t| t.t == Tok::Sym(':')).unwrap_or(false);
            let name = if named {
                let n = if let Tok::Ident(n) = self.next().t { n } else { unreachable!() };
                self.next();
                Some(n)
            } else {
                None
            };
            let val = self.expr()?;
            out.push(Arg { name, val });
            if *self.peek() == Tok::Sym(',') {
                self.next();
            } else if *self.peek() != Tok::Sym(')') {
                return err(self.pos(), format!("expected ',' or ')' in argument list, found {}", describe(self.peek())));
            }
        }
        self.expect(')')?;
        Ok(out)
    }
    fn primary(&mut self) -> Result<Node, Error> {
        let pos = self.pos();
        let t = self.next();
        let e = match t.t {
            Tok::Num(n) => Expr::Num(n),
            Tok::Str(s) => Expr::Str(s),
            Tok::Color(s) => Expr::Color(s),
            Tok::Ident(id) if id == "for" && matches!(self.peek(), Tok::Ident(_)) => {
                let var = if let Tok::Ident(v) = self.next().t { v } else { unreachable!() };
                match self.next().t {
                    Tok::Ident(k) if k == "in" => {}
                    t => return err(pos, format!("for: expected 'in' after '{var}', found {} (write `for i in 12: ...`)", describe(&t))),
                }
                let it = self.expr()?;
                let end = if *self.peek() == Tok::DotDot {
                    self.next();
                    Some(Box::new(self.expr()?))
                } else {
                    None
                };
                if *self.peek() != Tok::Sym(':') {
                    return err(self.pos(), format!("for: expected ':' before the loop body, found {} (write `for i in 12: box(...).move(i * 0.3, 0, 0)`)", describe(self.peek())));
                }
                self.next();
                let body = self.expr()?;
                Expr::For(var, Box::new(it), end, Box::new(body))
            }
            Tok::Ident(id) => {
                if *self.peek() == Tok::Sym('(') {
                    let a = self.args()?;
                    Expr::Call(id, a)
                } else {
                    Expr::Ident(id)
                }
            }
            Tok::Sym('(') => {
                let e = self.expr()?;
                self.expect(')')?;
                return Ok(e);
            }
            Tok::Sym('[') => {
                let mut items = Vec::new();
                while *self.peek() != Tok::Sym(']') {
                    items.push(self.expr()?);
                    if *self.peek() == Tok::Sym(',') {
                        self.next();
                    } else if *self.peek() != Tok::Sym(']') {
                        return err(self.pos(), format!("expected ',' or ']' in list, found {}", describe(self.peek())));
                    }
                }
                self.expect(']')?;
                Expr::List(items)
            }
            other => return err(pos, format!("expected a value but found {}", describe(&other))),
        };
        Ok(Node { e, pos })
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Ident(s) => format!("'{s}'"),
        Tok::Num(n) => format!("number {n}"),
        Tok::Str(s) => format!("string \"{s}\""),
        Tok::Color(s) => format!("color {s}"),
        Tok::Sym(c) => format!("'{c}'"),
        Tok::DotDot => "'..'".into(),
        Tok::Newline => "end of line".into(),
        Tok::Eof => "end of file".into(),
    }
}

// ---------------------------------------------------------------- values

#[derive(Clone, Debug)]
pub enum Value {
    Num(f64),
    Str(String),
    Color([f64; 3]),
    Mesh(Rc<Mesh>),
    Mat(usize),
    List(Vec<Value>),
    Sym(String),
}

impl Value {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Value::Num(_) => "a number",
            Value::Str(_) => "a string",
            Value::Color(_) => "a color",
            Value::Mesh(_) => "a shape",
            Value::Mat(_) => "a material",
            Value::List(_) => "a list",
            Value::Sym(_) => "a name",
        }
    }
}

/// Result of running a script.
pub struct Scene {
    pub name: String,
    pub nodes: Vec<(String, Mesh)>,
    pub materials: Vec<Material>,
    pub texsize: usize,
    /// JPEG quality for textures (0 = lossless PNG)
    pub quality: u8,
    /// strength of baked dirt in creases and near the floor, 0 = off
    pub dirt: f64,
    /// write TANGENT attributes (viewers compute them when absent; Godot always does)
    pub tangents: bool,
    /// web profile: 16-bit geometry (KHR_mesh_quantization), meshopt compression,
    /// smaller textures, see-through glass for three.js; Godot needs the full profile
    pub web: bool,
    /// with the web profile: compress buffers with EXT_meshopt_compression
    pub meshopt: bool,
    /// remove faces buried inside other closed parts before export
    pub cull: bool,
    /// number of lower-detail copies to write next to the model (0-3)
    pub lods: usize,
    /// phone profile: write near, mid and far copies (see phone.rs)
    pub phone: bool,
    /// 1 = materials without a visible pattern share one tiny palette texture, 2 = all of them do
    pub flat: u8,
    /// pictures as KTX2 / Basis (stay compressed in graphics memory; needs a KTX2 loader)
    pub ktx2: bool,
    /// join all parts into one mesh (one draw call per material)
    pub merge: bool,
    pub warnings: Vec<String>,
    /// names of the parts triangles point to (Tri::part); index 0 is "" (unnamed)
    pub part_names: Vec<String>,
    /// write each named part as its own mesh (child node) for easy editing
    pub split: bool,
    /// how far (as a fraction of each part's size) the compact pass may move the surface
    /// while removing triangles that add no visible detail; 0 = off
    pub compact: f64,
    /// parts written as a second node that reuses another part's mesh:
    /// (copy part, source part, source-to-copy transform)
    pub instances: Vec<(u32, u32, crate::math::M4)>,
    /// moving parts (.hinge, .slide, .spin) of all nodes, inner ones before the ones that carry them
    pub joints: Vec<crate::motion::Joint>,
}

impl Scene {
    /// A copy of the scene (meshes and materials) for writing a variant of it.
    pub fn clone_shallow(&self) -> Scene {
        Scene {
            name: self.name.clone(),
            nodes: self.nodes.clone(),
            materials: self.materials.clone(),
            texsize: self.texsize,
            quality: self.quality,
            dirt: self.dirt,
            tangents: self.tangents,
            web: self.web,
            meshopt: self.meshopt,
            cull: self.cull,
            lods: 0,
            merge: self.merge,
            phone: self.phone,
            ktx2: self.ktx2,
            flat: self.flat,
            warnings: Vec::new(),
            part_names: self.part_names.clone(),
            split: self.split,
            compact: self.compact,
            instances: self.instances.clone(),
            joints: self.joints.clone(),
        }
    }
}

struct Ctx {
    vars: HashMap<String, Value>,
    materials: Vec<Material>,
    texsize: usize,
    quality: u8,
    name: String,
    dirt: f64,
    tangents: bool,
    web: bool,
    meshopt: bool,
    cull: bool,
    lods: usize,
    phone: bool,
    ktx2: bool,
    merge: bool,
    warnings: Vec<String>,
    parts: Vec<String>,
    split: bool,
    compact: f64,
    /// shapes the script defines itself: `bag(x, a: 0) = ...`
    funcs: HashMap<String, Rc<FuncDef>>,
    /// how many of them are running inside each other (stops endless recursion)
    depth: usize,
    /// moving parts made so far (ids start at 1)
    joint_count: u32,
}

struct FuncDef {
    params: Vec<(String, Option<Node>)>,
    body: Node,
}

/// Names the script cannot take for its own definitions.
const BUILTINS: &[&str] = &[
    "abs", "arc", "beam", "bezier", "blend", "box", "capsule", "circle", "cone", "cos", "cube", "cushion", "cylinder", "extrude", "group", "label", "lathe", "len", "loft",
    "max", "melt", "min", "ngon", "pillow", "pipe", "plane", "polygon", "prism", "ramp", "rect", "revolve", "ring", "rod", "round", "sin", "sphere", "spline",
    "sqrt", "stitch", "stitches", "sweep", "text", "torus", "tube", "union", "wedge", "range", "for", "in", "export", "set", "pi",
    "gear", "thread", "bolt", "screw", "nut", "washer",
];

/// Most values a `for` loop or range() may produce.
const MAX_LOOP: usize = 10_000;

fn range_values(a: f64, b: f64, step: f64, at: (usize, usize)) -> Result<Vec<Value>, Error> {
    if step == 0.0 || !step.is_finite() || !a.is_finite() || !b.is_finite() {
        return err(at, "range: the step must be a number other than 0");
    }
    let n = ((b - a) / step - 1e-9).ceil().max(0.0);
    if n > MAX_LOOP as f64 {
        return err(at, format!("range: {n} values is too many (at most {MAX_LOOP})"));
    }
    Ok((0..n as usize).map(|k| Value::Num(a + step * k as f64)).collect())
}

pub const FUNCTIONS: &[(&str, &str)] = &[
    ("box(w, h, d, round: 0, seg: auto)", "box centered at origin; round = edge radius"),
    ("sphere(r, seg: auto)", "UV sphere"),
    ("cylinder(r, h, top: r, seg: auto, caps: 1, round: 0)", "cylinder along Y; top = top radius (frustum); round = soft top/bottom edges"),
    ("cone(r, h, seg: auto)", "cone along Y, tip up"),
    ("tube(r, h, thick, seg: auto)", "hollow pipe along Y"),
    ("torus(r, thick, seg: auto, seg2: auto)", "ring in the XZ plane; thick = tube radius"),
    ("capsule(r, h, seg: auto)", "pill along Y, h = total height"),
    ("plane(w, d)", "flat quad facing up"),
    ("cushion(w, h, d, soft: 0.35, seg: 24)", "padded pillow filling a w x h x d box: seat pads, head and lumbar pillows, mattresses (soft 0.1 boxy .. 1 round)"),
    ("wedge(w, h, d)", "ramp: right-triangle prism, slope faces +Z"),
    ("prism(sides, r, h)", "flat-sided column along Y (hexagon etc.)"),
    ("extrude(points, depth, round: 0, seg: 4, smooth: 30)", "2D profile [[x,y],...] in the XY plane pushed along Z, centered; round = soft edge radius (cushions, backrests)"),
    ("lathe(points, seg: auto, angle: 360, smooth: 40)", "revolve [[radius,y],...] around Y (vases, legs, knobs)"),
    ("rect(w, h, round: 0, seg: 4)", "2D profile points of a (rounded) rectangle"),
    ("circle(r, seg: auto)", "2D profile points of a circle"),
    ("ngon(sides, r)", "2D profile points of a regular polygon"),
    ("beam(from, to, size: 0.03, round: 0)", "square bar between two 3D points: frames, X-legs, braces, rails"),
    ("rod(from, to, r: 0.015)", "round bar between two 3D points: poles, pipes, struts"),
    ("sweep(profile, path, closed: 0, twist: 0, scale: 1, smooth: 40)", "push a 2D profile along a 3D path: pipes, rails, frames, handles, cables"),
    ("loft([section, ...], [height, ...], smooth: 1)", "skin between 2D sections stacked along Y, curved through them: bottles, vases, organic shapes. Rings of 3D points (every ring with the same number of points, no heights) are joined point to point, so a section can be hollow, tilted or curved: seats, car bodies, upholstery panels"),
    ("spline(points, seg: 8, closed: 0)", "smooth curve through points (2D or 3D) for paths and profiles; rows of 4 or more numbers give a smooth table (one curve per column)"),
    ("bezier(p0, p1, p2, p3, seg: 16)", "cubic curve from p0 to p3 with two control points"),
    ("arc(r, from: 0, to: 90, seg: 12)", "2D points on a circular arc (degrees)"),
    ("text(\"Hello\", size: 0.1, depth: 0.01, align: center, spacing: 0, line: 1)", "letters and signs ($ € № ©, Latin with o' g', Cyrillic) centred on the origin facing +Z; size = capital height in m; depth 0 = flat decal; \\n for a new line"),
    ("stitches(path, every: 7mm, length: 4mm, thick: 1.2mm, closed: 0)", "a row of short thread stitches along a path (2D paths lie in the XY plane): seams on seats, leather, bags"),
    ("gear(teeth, m, thick, hole: 0, angle: 20, helix: 0, clear: 0)", "involute spur gear along Y (m = module, e.g. 2mm; tip diameter m * (teeth + 2)); hole = bore diameter; helix = helical tooth angle in degrees; clear = thinner teeth for printed play. Two gears mesh at distance m * (z1 + z2) / 2; turn the second by 180 / z2 degrees when z2 is even"),
    ("thread(d, h, pitch: ISO)", "threaded rod (ISO metric profile, coarse pitch by default) along Y"),
    ("bolt(d, length, pitch: ISO, thread: auto, head: hex)", "ISO bolt along Y, head up: d = 8mm for M8, length under the head; head: hex or socket (Allen); thread = threaded length from the tip (default: all of a short bolt, 2d + 6 mm of a long one)"),
    ("nut(d, pitch: ISO, clear: 0, h: 0.8 d)", "hex nut with an inner thread; clear: 0.2mm widens it for a 3D-printed fit"),
    ("washer(d)", "flat washer for an M-d bolt (ISO 7089 sizes)"),
    ("blend(a, b, ..., r: 2cm, cut: none, cut_r: r/2, detail: auto)", "melt closed shapes (basic ones, lofts, sweeps, cuts) into one smooth surface with soft fillets where they touch; each area keeps its part's material; cut: shapes carved out softly"),
    ("union(a, b, ...)", "true boolean union (removes hidden inner faces)"),
    ("group(a, b, ...)", "combine shapes without cutting (same as a + b)"),
    ("range(n) / range(from, to, step: 1)", "list of numbers: range(4) = [0, 1, 2, 3], range(0, 1, 0.25) = [0, 0.25, 0.5, 0.75] (end not included)"),
    ("len(list)", "how many items a list has; list[0] is the first item, list[-1] the last, a + b joins two lists"),
    ("sqrt(x) sin(deg) cos(deg) min(a,b) max(a,b) abs(x) round(x)", "math helpers; pi is defined"),
];

pub const METHODS: &[(&str, &str)] = &[
    (".move(x, y, z)", "translate (alias .at)"),
    (".rotate(x, y, z)", "rotate in degrees around X, then Y, then Z"),
    (".scale(s) / .scale(x, y, z)", "scale around the origin"),
    (".mirror(axis)", "keep the shape and add a mirrored copy across x, y or z = 0"),
    (".flip(axis)", "mirror only (no copy)"),
    (".array(count, dx, dy, dz)", "count copies, each offset by (dx, dy, dz)"),
    (".radial(count, axis: y, angle: 360)", "copies rotated around an axis through the origin"),
    (".mat(material)", "assign a material (alias .paint)"),
    (".grain(axis)", "texture direction: make wood grain / brushing run along x, y or z"),
    (".bend(angle, along: y, toward: z)", "curve the shape: points spread along one axis bend toward another (curved backrests, wrap-around wings, arches)"),
    (".taper(scale, along: y)", "narrow (or widen) the shape toward the + end of an axis: scale is the size there relative to the - end"),
    (".wrinkle(depth: 3mm, size: 8cm, seed: 1)", "soft, uneven surface: dents and folds for cushions, mattresses, bags, cloth (works on dense shapes like cushion)"),
    (".smooth(angle: 30) / .flat()", "recompute normals: smooth below angle, hard above"),
    (".cut(b) .join(b) .keep(b)", "boolean difference / union / intersection"),
    (".blend(r: 2cm)", "melt the parts of this shape into one smooth surface (see blend)"),
    (".subdivide(levels: 1)", "smooth and refine the shape (each level x4 triangles); great on rounded blocky shapes"),
    (".detail(high)", "how closely this shape alone keeps its curves when the model is made compact: low | medium | high | full (every triangle), or a number (2 = twice as fine as the rest, 0.5 = half). Give high to small round things seen up close (piping, buttons, lettering), low to big plain or hidden ones"),
    (".ground()", "move so the lowest point sits on y = 0"),
    (".center()", "move so the bounding box is centered on the origin"),
    (".fillet(r, edges: all, detail: auto)", "round every edge (outside edges and inside corners) of basic shapes, their cuts (a - b) and gears by r; like blend, made as one smooth closed surface. edges: top | bottom | left | right | front | back (edges of that face, also rims of holes in it), x | y | z (straight edges along that axis), or a list like [top, y]: only those outside edges are rounded, the rest stay sharp"),
    (".chamfer(c, edges: all)", "cut the edges flat at 45 degrees, c wide on each face; same edges: choices as .fillet; works on boxes, cylinders, tubes, extrusions, gears and their cuts; edges not picked stay sharp"),
    (".hinge(at, to: degrees, axis: y, from: 0, clip: open, time: 1)", "moving part that turns between two limits: doors, lids, levers. at = the hinge line: a side of the shape (left, right, top, bottom, front, back), two of them ([back, bottom]) or a point [x, y, z]; axis = its direction. Positive degrees turn counter-clockwise seen from the + end of the axis: a front door hinged left opens with to: -110, hinged right with to: 110, a lid hinged at the back (axis: x) with to: -100"),
    (".slide(x, y, z, clip: open, time: 1)", "moving part that slides that far from where it is built: drawers, trays, sliding doors, buttons"),
    (".spin(axis, at: center, turns: 1, clip: spin, time: 1)", "moving part that keeps turning around x, y or z through its center (or the point at:): wheels, fans, gears; time = seconds for the whole clip, turns: -1 turns the other way"),
];

pub(crate) fn suggest(name: &str, options: &[&str]) -> String {
    // an option that holds the typed letters in order (rnd -> round) wins a tie
    let subseq = |o: &str| {
        let mut it = o.chars();
        o.len() > name.len() && name.chars().all(|c| it.any(|x| x == c))
    };
    let mut best = ("", (usize::MAX, 1));
    for o in options {
        let key = (edit_distance(name, o), if subseq(o) { 0 } else { 1 });
        if key < best.1 {
            best = (o, key);
        }
    }
    if best.1.0 <= 2.max(name.len() / 3) {
        format!(" Did you mean '{}'?", best.0)
    } else {
        String::new()
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let c = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + c);
        }
        prev = cur;
    }
    prev[b.len()]
}

const FN_NAMES: &[&str] = &[
    "box", "sphere", "cylinder", "cone", "tube", "torus", "capsule", "plane", "wedge", "prism", "extrude", "lathe", "rect", "circle", "ngon",
    "gear", "thread", "bolt", "screw", "nut", "washer",
    "union", "group", "blend", "sweep", "loft", "spline", "bezier", "arc", "range", "len", "sqrt", "sin", "cos", "min", "max", "abs", "round", "plain", "paint", "plastic", "wood", "leather", "fabric", "metal",
    "chrome", "concrete", "marble", "rubber", "glass", "neon", "emissive", "brick", "tiles",
];
const METHOD_NAMES: &[&str] = &[
    "move", "at", "rotate", "scale", "mirror", "flip", "array", "radial", "mat", "paint", "grain", "smooth", "flat", "cut", "join", "keep",
    "ground", "center", "subdivide", "blend", "fillet", "chamfer", "bevel", "detail", "hinge", "slide", "spin",
];

/// How to call a built-in shape (shown with its errors) and how many values it takes in order.
fn signature(name: &str) -> Option<(&'static str, usize)> {
    Some(match name {
        "box" | "cube" => ("box(w, h, d, round: r)", 5),
        "sphere" => ("sphere(r)", 2),
        "cylinder" => ("cylinder(r, h, top: r2, round: r)", 6),
        "cone" => ("cone(r, h)", 3),
        "tube" | "pipe" => ("tube(r, h, thick)", 4),
        "torus" | "ring" => ("torus(r, thick)", 4),
        "capsule" => ("capsule(r, h)", 3),
        "cushion" | "pillow" => ("cushion(w, h, d, soft: 0.35)", 5),
        "plane" => ("plane(w, d)", 2),
        "wedge" | "ramp" => ("wedge(w, h, d)", 3),
        "prism" => ("prism(sides, r, h)", 3),
        "extrude" => ("extrude(points, depth, round: r)", 5),
        "lathe" | "revolve" => ("lathe([[r, y], ...])", 4),
        "rect" => ("rect(w, h, round: r)", 4),
        "gear" => ("gear(teeth, m, thick, hole: d, helix: deg)", 7),
        "thread" => ("thread(d, h, pitch: p)", 3),
        "bolt" | "screw" => ("bolt(d, length, head: hex|socket)", 5),
        "nut" => ("nut(d, clear: 0.2mm)", 4),
        "washer" => ("washer(d)", 1),
        _ => return None,
    })
}

/// A cut keeps what it was made of, so it can still be blended and filleted.
/// What a shape is made of for blend(): its basic shapes, plus every closed piece of it that
/// is not one (loft, sweep, cut, bent or subdivided shapes) as a distance field of its own.
/// The second mesh holds what cannot be melted (open surfaces).
fn melt_pieces(m: &Mesh) -> (Vec<crate::sdf::Piece>, Mesh) {
    use crate::sdf::{Piece, Shape};
    let mut out = m.pieces.clone();
    let mut rest = Mesh::new();
    if m.tris.is_empty() {
        return (out, rest);
    }
    let (lo, hi) = m.bounds();
    let tol = (hi - lo).len() * 0.002;
    for s in crate::brep::shells(m) {
        // a group knows its basic shapes, but a loft beside them leaves no trace: find the
        // shells that lie on none of the known surfaces
        if !m.pieces.is_empty() {
            let step = (s.tris.len() / 40).max(1);
            let (mut on, mut all) = (0, 0);
            for t in s.tris.iter().step_by(step) {
                all += 1;
                on += m.pieces.iter().any(|p| p.dist(t.v[0].p).abs() < tol) as usize;
            }
            if on * 2 >= all {
                continue;
            }
        }
        match crate::solid::Solid::new(&s) {
            Some(f) => {
                let mut p = Piece::new(Shape::Solid(std::sync::Arc::new(f)));
                let mat = s.tris[0].mat;
                p.mat = mat.filter(|_| s.tris.iter().all(|t| t.mat == mat));
                out.push(p);
            }
            None => rest.merge(&s),
        }
    }
    (out, rest)
}

fn cut_pieces(a: &Mesh, b: &Mesh) -> Vec<crate::sdf::Piece> {
    use crate::sdf::{Field, Piece};
    if a.pieces.is_empty() || b.pieces.is_empty() {
        return Vec::new();
    }
    vec![Piece::new(Shape::Blend(std::sync::Arc::new(Field::new(a.pieces.clone(), b.pieces.clone(), 0.0, 0.0))))]
}

/// The same piece with its convex edges rounded by r (world meters), looking inside cuts.
fn round_piece(p: &crate::sdf::Piece, r: f64) -> crate::sdf::Piece {
    use crate::sdf::{Field, Piece};
    let rs = r / p.k.max(1e-9);
    let shape = match &*p.shape {
        Shape::Box { h, r: r0 } => Shape::Box { h: *h, r: r0.max(rs).min(h.x).min(h.y).min(h.z) },
        Shape::Cyl { r1, r2, hh, round } if (r1 - r2).abs() < 1e-12 => Shape::Cyl { r1: *r1, r2: *r2, hh: *hh, round: round.max(rs).min(*r1).min(*hh) },
        Shape::Extrude { poly, hd, round } => Shape::Extrude { poly: poly.clone(), hd: *hd, round: round.max(rs).min(*hd) },
        Shape::Blend(f) => {
            let add = f.add.iter().map(|q| round_piece(q, r * p.k)).collect();
            let cut = f.cut.iter().map(|q| round_piece(q, r * p.k)).collect();
            Shape::Blend(std::sync::Arc::new(Field::new(add, cut, f.k.max(rs), f.kc.max(rs))))
        }
        other => other.clone(),
    };
    Piece { shape: std::sync::Arc::new(shape), ..p.clone() }
}

/// The same piece with the picked edges rounded or chamfered by r (world meters).
/// `w2`: world -> the space the piece lives in; `kk`: world size of one unit there.
fn edge_piece(p: &crate::sdf::Piece, w2: &M4, picks: &[crate::sdf::Pick], r: f64, chamfer: bool, kk: f64, picked: &mut (usize, bool)) -> crate::sdf::Piece {
    use crate::sdf::{inverse, EdgeOp, Field};
    let w2s = w2.then(p.inv);
    let s2w = inverse(&w2s);
    let kp = kk * p.k;
    let rs = r / kp.max(1e-12);
    let core = p.shape.core().clone();
    let shape = match &core {
        Shape::Box { h, .. } => Some(rs.min(h.x).min(h.y).min(h.z)),
        Shape::Cyl { r1, hh, .. } => Some(rs.min(*hh).min(r1.max(1e-9))),
        Shape::Tube { t, hh, .. } => Some(rs.min(t * 0.5).min(*hh)),
        Shape::Extrude { hd, .. } => {
            picked.1 = true;
            Some(rs.min(*hd))
        }
        Shape::Blend(f) => {
            let add = f.add.iter().map(|q| edge_piece(q, &w2s, picks, r, chamfer, kp, picked)).collect();
            let nf = std::sync::Arc::new(Field::new(add, f.cut.clone(), f.k, f.kc));
            // earlier treatments stay; the field under them gets the treated pieces
            fn swap(s: &Shape, nf: &std::sync::Arc<Field>) -> std::sync::Arc<Shape> {
                std::sync::Arc::new(match s {
                    Shape::Edged { base, op } => Shape::Edged { base: swap(base, nf), op: op.clone() },
                    _ => Shape::Blend(nf.clone()),
                })
            }
            let base = swap(&p.shape, &nf);
            if f.cut.is_empty() {
                return crate::sdf::Piece { shape: base, ..p.clone() };
            }
            picked.1 = true;
            let op = EdgeOp::new(picks.to_vec(), rs, chamfer, s2w, &Shape::Blend(nf));
            return crate::sdf::Piece { shape: std::sync::Arc::new(Shape::Edged { base, op: std::sync::Arc::new(op) }), ..p.clone() };
        }
        _ => None,
    };
    match shape {
        Some(rr) => {
            let op = EdgeOp::new(picks.to_vec(), rr, chamfer, s2w, &p.shape);
            picked.0 += op.picked(&core).unwrap_or(0);
            crate::sdf::Piece { shape: std::sync::Arc::new(Shape::Edged { base: p.shape.clone(), op: std::sync::Arc::new(op) }), ..p.clone() }
        }
        None => p.clone(),
    }
}

/// Smallest earlier edge treatment inside a piece (world meters), so a re-mesh keeps it.
fn min_treat(p: &crate::sdf::Piece, kk: f64) -> f64 {
    fn walk(s: &Shape, k: f64) -> f64 {
        match s {
            Shape::Edged { base, op } => (op.r * k * if op.chamfer { 1.0 } else { 0.67 }).min(walk(base, k)),
            Shape::Blend(f) => f.add.iter().chain(f.cut.iter()).map(|q| min_treat(q, k)).fold(f64::INFINITY, f64::min),
            _ => f64::INFINITY,
        }
    }
    walk(&p.shape, kk * p.k)
}

/// `edges:` of .fillet / .chamfer: top bottom left right front back (edges of those faces,
/// also rims of holes in them), x y z (straight edges along that axis), all, or a list.
fn edge_picks(v: Option<Value>, at: (usize, usize), what: &str) -> Result<Option<Vec<crate::sdf::Pick>>, Error> {
    use crate::sdf::Pick;
    let items = match v {
        None => return Ok(None),
        Some(Value::List(l)) => l,
        Some(x) => vec![x],
    };
    let mut out = Vec::new();
    let names = ["top", "bottom", "left", "right", "front", "back", "x", "y", "z", "all"];
    for it in items {
        let s = match it {
            Value::Sym(s) | Value::Str(s) => s,
            other => return err(at, format!("{what}: edges must be names like top or [top, y], got {}", other.kind())),
        };
        let pk = match s.as_str() {
            "top" | "up" => Pick::Face(v3(0., 1., 0.)),
            "bottom" | "down" => Pick::Face(v3(0., -1., 0.)),
            "right" => Pick::Face(v3(1., 0., 0.)),
            "left" => Pick::Face(v3(-1., 0., 0.)),
            "front" => Pick::Face(v3(0., 0., 1.)),
            "back" => Pick::Face(v3(0., 0., -1.)),
            "x" => Pick::Along(v3(1., 0., 0.)),
            "y" | "vertical" => Pick::Along(v3(0., 1., 0.)),
            "z" => Pick::Along(v3(0., 0., 1.)),
            "all" => return Ok(Some(Vec::new())),
            _ => return err(at, format!("{what}: unknown edges '{s}'. Use top, bottom, left, right, front, back (edges of that face), x, y, z (edges along that axis) or all, e.g. edges: [top, y].{}", suggest(&s, &names))),
        };
        out.push(pk);
    }
    Ok(Some(out))
}

/// Evaluated call arguments with positional + named lookup.
pub(crate) struct Args {
    pub(crate) pos: Vec<Value>,
    pub(crate) named: Vec<(String, Value)>,
    pub(crate) at: (usize, usize),
    fname: String,
    used: Vec<bool>,
}

impl Args {
    pub(crate) fn get(&mut self, idx: usize, name: &str) -> Option<Value> {
        if let Some(i) = self.named.iter().position(|(n, _)| n == name) {
            self.used[i] = true;
            return Some(self.named[i].1.clone());
        }
        self.pos.get(idx).cloned()
    }
    pub(crate) fn num(&mut self, idx: usize, name: &str) -> Result<f64, Error> {
        match self.get(idx, name) {
            Some(Value::Num(n)) => Ok(n),
            Some(v) => err(self.at, format!("{}: '{name}' must be a number, got {}", self.fname, v.kind())),
            None => err(self.at, format!("{}: missing '{name}'", self.fname)),
        }
    }
    pub(crate) fn num_or(&mut self, idx: usize, name: &str, d: f64) -> Result<f64, Error> {
        match self.get(idx, name) {
            Some(Value::Num(n)) => Ok(n),
            Some(v) => err(self.at, format!("{}: '{name}' must be a number, got {}", self.fname, v.kind())),
            None => Ok(d),
        }
    }
    fn positive(&mut self, idx: usize, name: &str) -> Result<f64, Error> {
        let v = self.num(idx, name)?;
        if v <= 0.0 {
            return err(self.at, format!("{}: '{name}' must be greater than 0, got {v}", self.fname));
        }
        Ok(v)
    }
    pub(crate) fn check_named(&self, allowed: &[&str]) -> Result<(), Error> {
        for (n, _) in &self.named {
            if !allowed.contains(&n.as_str()) {
                return err(self.at, format!("{}: unknown option '{n}'. Valid: {}.{}", self.fname, allowed.join(", "), suggest(n, allowed)));
            }
        }
        Ok(())
    }
}

fn points(v: &Value, at: (usize, usize), what: &str) -> Result<Vec<[f64; 2]>, Error> {
    let list = match v {
        Value::List(l) => l,
        _ => return err(at, format!("{what}: points must be a list like [[0,0], [1,0], [0,1]]")),
    };
    let mut out = Vec::new();
    for p in list {
        match p {
            Value::List(xy) if xy.len() == 2 => match (&xy[0], &xy[1]) {
                (Value::Num(x), Value::Num(y)) => out.push([*x, *y]),
                _ => return err(at, format!("{what}: each point must be [number, number]")),
            },
            _ => return err(at, format!("{what}: each point must be [x, y]")),
        }
    }
    Ok(out)
}

/// Points as 3D (2D points get z = 0).
fn points3(v: &Value, at: (usize, usize), what: &str) -> Result<Vec<V3>, Error> {
    let list = match v {
        Value::List(l) => l,
        _ => return err(at, format!("{what}: points must be a list like [[0,0,0], [0,1,0], [1,1,0]]")),
    };
    let mut out = Vec::new();
    for p in list {
        match p {
            Value::List(c) if c.len() == 2 || c.len() == 3 => {
                let mut q = [0.0; 3];
                for (i, x) in c.iter().enumerate() {
                    match x {
                        Value::Num(n) => q[i] = *n,
                        _ => return err(at, format!("{what}: each point must hold numbers")),
                    }
                }
                out.push(v3(q[0], q[1], q[2]));
            }
            _ => return err(at, format!("{what}: each point must be [x, y] or [x, y, z]")),
        }
    }
    Ok(out)
}

fn pts3_value(p: Vec<V3>) -> Value {
    Value::List(p.into_iter().map(|q| Value::List(vec![Value::Num(q.x), Value::Num(q.y), Value::Num(q.z)])).collect())
}

fn pts_value(p: Vec<[f64; 2]>) -> Value {
    Value::List(p.into_iter().map(|q| Value::List(vec![Value::Num(q[0]), Value::Num(q[1])])).collect())
}

impl Ctx {
    /// A new part id with this name ("" = not named yet).
    fn fresh_part(&mut self, name: &str) -> u32 {
        self.parts.push(name.to_string());
        (self.parts.len() - 1) as u32
    }

    /// A copy (mirror, array, radial) is its own part: give its triangles new part ids.
    fn copy_parts(&mut self, mut m: Mesh) -> Mesh {
        let mut map: HashMap<u32, u32> = HashMap::new();
        for t in m.tris.iter_mut() {
            let id = match map.get(&t.part) {
                Some(&id) => id,
                None => {
                    let nm = self.parts[t.part as usize].clone();
                    let id = self.fresh_part(&nm);
                    map.insert(t.part, id);
                    id
                }
            };
            t.part = id;
        }
        if !m.joints.is_empty() {
            let mut ids: HashMap<u32, u32> = HashMap::new();
            for j in m.joints.iter_mut() {
                self.joint_count += 1;
                ids.insert(j.id, self.joint_count);
                j.id = self.joint_count;
                j.parts = j.parts.iter().filter_map(|p| map.get(p).copied()).collect();
            }
            for j in m.joints.iter_mut() {
                j.parent = j.parent.and_then(|p| ids.get(&p).copied());
            }
        }
        m
    }

    /// `a + b`. The same moving shape used twice becomes two moving parts.
    fn add(&mut self, a: &mut Mesh, b: &Mesh) {
        if b.joints.iter().any(|j| a.joints.iter().any(|k| k.id == j.id)) {
            let c = self.copy_parts(b.clone());
            a.merge(&c);
        } else {
            a.merge(b);
        }
    }

    /// Cuts, blends and bends make one new surface, so what moves on its own must come later.
    fn no_joints(&self, m: &Mesh, at: (usize, usize), what: &str) -> Result<(), Error> {
        match m.joints.first() {
            None => Ok(()),
            Some(j) => err(at, format!("{what}: this shape already has a moving part ({} on line {}), which would be lost. Shape it first, then add .{}(...) at the end", j.kind.method(), j.line, j.kind.method())),
        }
    }

    /// Make the shape a moving part. Moving parts already inside it are carried along.
    fn joint(&mut self, m: &Mesh, mut j: crate::motion::Joint) -> Mesh {
        let mut r = self.copy_parts(m.clone());
        self.joint_count += 1;
        j.id = self.joint_count;
        let inner: std::collections::HashSet<u32> = r.joints.iter().flat_map(|k| k.parts.iter().copied()).collect();
        for t in &r.tris {
            if !inner.contains(&t.part) && !j.parts.contains(&t.part) {
                j.parts.push(t.part);
            }
        }
        for k in r.joints.iter_mut().filter(|k| k.parent.is_none()) {
            k.parent = Some(j.id);
        }
        r.joints.push(j);
        r
    }

    /// Parts that have no name yet take the name of the variable (or export item) they are given.
    fn name_parts(&mut self, m: Rc<Mesh>, name: &str) -> Rc<Mesh> {
        if !m.tris.iter().any(|t| self.parts[t.part as usize].is_empty()) && !m.joints.iter().any(|j| j.name.is_empty()) {
            return m;
        }
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut out = (*m).clone();
        for j in out.joints.iter_mut().filter(|j| j.name.is_empty()) {
            j.name = name.to_string();
        }
        for t in out.tris.iter_mut() {
            if !self.parts[t.part as usize].is_empty() {
                continue;
            }
            let id = match map.get(&t.part) {
                Some(&id) => id,
                None => {
                    let id = self.fresh_part(name);
                    map.insert(t.part, id);
                    id
                }
            };
            t.part = id;
        }
        for p in out.joints.iter_mut().flat_map(|j| j.parts.iter_mut()) {
            *p = map.get(p).copied().unwrap_or(*p);
        }
        Rc::new(out)
    }

    fn eval(&mut self, n: &Node) -> Result<Value, Error> {
        match &n.e {
            Expr::Num(x) => Ok(Value::Num(*x)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Color(s) => material::parse_hex(s).map(Value::Color).ok_or(Error { line: n.pos.0, col: n.pos.1, msg: format!("bad color {s}") }),
            Expr::Ident(id) => {
                if let Some(v) = self.vars.get(id) {
                    return Ok(v.clone());
                }
                if id == "pi" {
                    return Ok(Value::Num(std::f64::consts::PI));
                }
                Ok(Value::Sym(id.clone()))
            }
            Expr::List(items) => {
                let mut out = Vec::new();
                for it in items {
                    out.push(self.eval(it)?);
                }
                Ok(Value::List(out))
            }
            Expr::Neg(e) => match self.eval(e)? {
                Value::Num(x) => Ok(Value::Num(-x)),
                v => err(n.pos, format!("cannot negate {}", v.kind())),
            },
            Expr::Index(l, i) => {
                let (l, i) = (self.eval(l)?, self.eval(i)?);
                match (l, i) {
                    (Value::List(l), Value::Num(x)) => {
                        let len = l.len() as f64;
                        let k = if x < 0.0 { x + len } else { x };
                        if k.fract() != 0.0 || k < 0.0 || k >= len {
                            return err(n.pos, format!("list index {x} is outside the list: it has {} items, use 0 to {} (or -1 for the last)", l.len(), l.len().saturating_sub(1)));
                        }
                        Ok(l[k as usize].clone())
                    }
                    (Value::List(_), i) => err(n.pos, format!("a list index must be a whole number, got {}", i.kind())),
                    (l, _) => err(n.pos, format!("[ ] picks an item from a list, but this is {}", l.kind())),
                }
            }
            Expr::Bin(op, a, b) => {
                let va = self.eval(a)?;
                let vb = self.eval(b)?;
                self.binop(*op, va, vb, n.pos)
            }
            Expr::Call(name, args) => {
                if let Some(f) = self.funcs.get(name).cloned() {
                    return self.call_user(name, &f, args, n.pos);
                }
                let a = self.eval_args(name, args, n.pos)?;
                if let Some((sig, max)) = signature(name) {
                    if a.pos.len() > max {
                        return err(n.pos, format!("{name}: takes at most {max} values, got {}. Use: {sig}", a.pos.len()));
                    }
                    return self.call(name, a).map_err(|mut e| {
                        if !e.msg.contains("Use:") && e.msg.starts_with(name) {
                            let m = e.msg.trim_end();
                            e.msg = if m.ends_with('.') || m.ends_with('?') { format!("{m} Use: {sig}") } else { format!("{m}. Use: {sig}") };
                        }
                        e
                    });
                }
                self.call(name, a)
            }
            Expr::For(var, it, end, body) => {
                let items: Vec<Value> = match end {
                    Some(e) => {
                        let (a, b) = (self.eval(it)?, self.eval(e)?);
                        match (a, b) {
                            (Value::Num(a), Value::Num(b)) => range_values(a, b, 1.0, n.pos)?,
                            (a, b) => return err(n.pos, format!("for: both ends of a..b must be numbers, got {} and {}", a.kind(), b.kind())),
                        }
                    }
                    None => match self.eval(it)? {
                        Value::Num(x) if x >= 0.0 && x.fract() == 0.0 => range_values(0.0, x, 1.0, n.pos)?,
                        Value::Num(x) => return err(n.pos, format!("for: a count must be a whole number 0 or more, got {x} (for i in 12: ..., for i in 1..13: ..., or for a in [0, 45, 90]: ...)")),
                        Value::List(l) => l,
                        Value::Sym(s) => {
                            let names: Vec<&str> = self.vars.keys().map(|k| k.as_str()).collect();
                            return err(n.pos, format!("for: unknown name '{s}'.{}", suggest(&s, &names)));
                        }
                        v => return err(n.pos, format!("for: loop over a count (12), a range (0..12) or a list ([0, 45, 90]), not {}", v.kind())),
                    },
                };
                if items.len() > MAX_LOOP {
                    return err(n.pos, format!("for: {} rounds is too many (at most {MAX_LOOP})", items.len()));
                }
                let saved = self.vars.remove(var);
                let mut vals = Vec::with_capacity(items.len());
                let mut fail = None;
                for v in items {
                    self.vars.insert(var.clone(), v);
                    match self.eval(body) {
                        Ok(Value::Sym(s)) => {
                            let names: Vec<&str> = self.vars.keys().map(|k| k.as_str()).collect();
                            fail = Some(Error { line: body.pos.0, col: body.pos.1, msg: format!("unknown name '{s}'.{}", suggest(&s, &names)) });
                            break;
                        }
                        Ok(r) => vals.push(r),
                        Err(e) => {
                            fail = Some(e);
                            break;
                        }
                    }
                }
                match saved {
                    Some(v) => self.vars.insert(var.clone(), v),
                    None => self.vars.remove(var),
                };
                if let Some(e) = fail {
                    return Err(e);
                }
                if !vals.is_empty() && vals.iter().all(|v| matches!(v, Value::Mesh(_))) {
                    // shapes: one group, each round its own part (named name_1, name_2, ...)
                    let mut r = Mesh::new();
                    for (k, v) in vals.into_iter().enumerate() {
                        if let Value::Mesh(m) = v {
                            let c = if k == 0 { (*m).clone() } else { self.copy_parts((*m).clone()) };
                            r.merge(&c);
                        }
                    }
                    return Ok(Value::Mesh(Rc::new(r)));
                }
                Ok(Value::List(vals))
            }
            Expr::Method(obj, name, args) => {
                let o = self.eval(obj)?;
                let a = if matches!(name.as_str(), "hinge" | "slide" | "spin") {
                    self.eval_args(name, &self.plain_names(args), n.pos)?
                } else {
                    self.eval_args(name, args, n.pos)?
                };
                self.method(o, name, a)
            }
        }
    }

    /// Run a shape the script defined: bind its parameters, evaluate its body, put the
    /// names it hid back.
    fn call_user(&mut self, name: &str, f: &FuncDef, args: &[Arg], at: (usize, usize)) -> Result<Value, Error> {
        if self.depth >= 64 {
            return err(at, format!("{name}: calls itself too deeply (more than 64 levels)"));
        }
        let a = self.eval_args(name, args, at)?;
        let sig = format!(
            "{name}({})",
            f.params.iter().map(|(p, d)| if d.is_some() { format!("{p}: ...") } else { p.clone() }).collect::<Vec<_>>().join(", ")
        );
        if a.pos.len() > f.params.len() {
            return err(at, format!("{name}: takes {} value{}, got {} ({sig})", f.params.len(), if f.params.len() == 1 { "" } else { "s" }, a.pos.len()));
        }
        let pnames: Vec<&str> = f.params.iter().map(|(p, _)| p.as_str()).collect();
        for (k, _) in &a.named {
            if !pnames.contains(&k.as_str()) {
                return err(at, format!("{name}: unknown option '{k}' ({sig}).{}", suggest(k, &pnames)));
            }
        }
        let saved: Vec<(String, Option<Value>)> = f.params.iter().map(|(p, _)| (p.clone(), self.vars.get(p).cloned())).collect();
        self.depth += 1;
        let mut res = Ok(Value::Num(0.0));
        for (i, (p, def)) in f.params.iter().enumerate() {
            let v = match a.named.iter().find(|(k, _)| k == p) {
                Some((_, v)) => Ok(v.clone()),
                None => match (a.pos.get(i), def) {
                    (Some(v), _) => Ok(v.clone()),
                    (None, Some(d)) => self.eval(d),
                    (None, None) => err(at, format!("{name}: missing '{p}' ({sig})")),
                },
            };
            match v {
                Ok(v) => {
                    self.vars.insert(p.clone(), v);
                }
                Err(e) => {
                    res = Err(e);
                    break;
                }
            }
        }
        if res.is_ok() {
            res = self.eval(&f.body).map_err(|mut e| {
                if e.line != at.0 {
                    e.msg = format!("{} (inside {name}, used on line {})", e.msg, at.0);
                }
                e
            });
        }
        self.depth -= 1;
        for (p, v) in saved {
            match v {
                Some(v) => self.vars.insert(p, v),
                None => self.vars.remove(&p),
            };
        }
        res
    }

    /// Arguments of a moving part: `top`, `x` or a clip name stay plain words even when the
    /// script has a shape or material of that name (`top = box(...)` is common).
    fn plain_names(&self, args: &[Arg]) -> Vec<Arg> {
        let plain = |n: &Node| match &n.e {
            Expr::Ident(id) if matches!(self.vars.get(id), Some(Value::Mesh(_) | Value::Mat(_))) => Node { e: Expr::Str(id.clone()), pos: n.pos },
            _ => n.clone(),
        };
        args.iter()
            .map(|a| {
                let val = match &a.val.e {
                    Expr::List(l) => Node { e: Expr::List(l.iter().map(plain).collect()), pos: a.val.pos },
                    _ => plain(&a.val),
                };
                Arg { name: a.name.clone(), val }
            })
            .collect()
    }

    fn eval_args(&mut self, name: &str, args: &[Arg], at: (usize, usize)) -> Result<Args, Error> {
        let mut pos = Vec::new();
        let mut named = Vec::new();
        for a in args {
            let v = self.eval(&a.val)?;
            match &a.name {
                Some(n) => named.push((n.clone(), v)),
                None => {
                    if !named.is_empty() {
                        return err(a.val.pos, format!("{name}: positional arguments must come before named ones"));
                    }
                    pos.push(v)
                }
            }
        }
        let used = vec![false; named.len()];
        Ok(Args { pos, named, at, fname: name.to_string(), used })
    }

    fn want_mesh(&self, v: Value, at: (usize, usize), what: &str) -> Result<Rc<Mesh>, Error> {
        match v {
            Value::Mesh(m) => Ok(m),
            Value::Sym(s) => {
                let names: Vec<&str> = self.vars.keys().map(|k| k.as_str()).collect();
                err(at, format!("{what}: unknown name '{s}'.{}", suggest(&s, &names)))
            }
            other => err(at, format!("{what}: expected a shape, got {}", other.kind())),
        }
    }

    fn binop(&mut self, op: char, a: Value, b: Value, at: (usize, usize)) -> Result<Value, Error> {
        match (op, &a, &b) {
            ('+', Value::Num(x), Value::Num(y)) => Ok(Value::Num(x + y)),
            ('-', Value::Num(x), Value::Num(y)) => Ok(Value::Num(x - y)),
            ('*', Value::Num(x), Value::Num(y)) => Ok(Value::Num(x * y)),
            ('%', Value::Num(x), Value::Num(y)) => {
                if *y == 0.0 {
                    err(at, "% by zero (the right side of % must not be 0)")
                } else {
                    Ok(Value::Num(x.rem_euclid(*y)))
                }
            }
            ('/', Value::Num(x), Value::Num(y)) => {
                if *y == 0.0 {
                    err(at, "division by zero")
                } else {
                    Ok(Value::Num(x / y))
                }
            }
            ('+', Value::List(x), Value::List(y)) => Ok(Value::List(x.iter().chain(y.iter()).cloned().collect())),
            ('+', Value::Mesh(_), _) | ('-', Value::Mesh(_), _) | ('&', Value::Mesh(_), _) => {
                let ma = self.want_mesh(a, at, "left side")?;
                let mb = self.want_mesh(b, at, "right side")?;
                Ok(Value::Mesh(Rc::new(match op {
                    '+' => {
                        let mut m = (*ma).clone();
                        self.add(&mut m, &mb);
                        m
                    }
                    _ => {
                        self.no_joints(&ma, at, if op == '-' { "cut (a - b)" } else { "overlap (a & b)" })?;
                        let mut r = if op == '-' { csg::subtract(&ma, &mb) } else { csg::intersect(&ma, &mb) };
                        if op == '-' {
                            r.pieces = cut_pieces(&ma, &mb);
                        }
                        // faces made by the cutter belong to the part that was cut
                        let mut count: HashMap<u32, usize> = HashMap::new();
                        for t in &ma.tris {
                            *count.entry(t.part).or_default() += 1;
                        }
                        if let Some((&main, _)) = count.iter().max_by_key(|(p, n)| (**n, std::cmp::Reverse(**p))) {
                            for t in r.tris.iter_mut() {
                                if !count.contains_key(&t.part) {
                                    t.part = main;
                                }
                            }
                        }
                        r
                    }
                })))
            }
            (_, Value::Sym(s), _) | (_, _, Value::Sym(s)) => {
                let names: Vec<&str> = self.vars.keys().map(|k| k.as_str()).collect();
                err(at, format!("unknown name '{s}'.{}", suggest(s, &names)))
            }
            _ => err(at, format!("cannot use '{op}' between {} and {}", a.kind(), b.kind())),
        }
    }

    fn call(&mut self, name: &str, mut a: Args) -> Result<Value, Error> {
        let at = a.at;
        let mesh = |m: Mesh| Ok(Value::Mesh(Rc::new(m)));
        let segs = |x: f64| x.round().clamp(3.0, 512.0) as usize;
        // automatic circle resolution: small parts get fewer segments
        let auto = |r: f64| ((8.0 + r.abs() * 160.0) / 4.0).round().clamp(3.0, 12.0) * 4.0;
        match name {
            "box" | "cube" => {
                a.check_named(&["w", "h", "d", "round", "seg", "size"])?;
                let (w, h, d) = if let Some(Value::List(s)) = a.get(99, "size") {
                    let f = |i: usize| match s.get(i) {
                        Some(Value::Num(n)) => *n,
                        _ => 1.0,
                    };
                    (f(0), f(1), f(2))
                } else if a.pos.len() == 1 && a.named.iter().all(|(n, _)| n != "h") {
                    let s = a.positive(0, "w")?;
                    (s, s, s)
                } else {
                    (a.positive(0, "w")?, a.positive(1, "h")?, a.positive(2, "d")?)
                };
                let r = a.num_or(3, "round", 0.0)?;
                let auto_seg = if r < 0.006 { 2.0 } else if r < 0.025 { 3.0 } else { 4.0 };
                let seg = a.num_or(4, "seg", auto_seg)?.round().clamp(1.0, 32.0) as usize;
                let sh = Shape::Box { h: v3(w / 2.0, h / 2.0, d / 2.0), r };
                mesh(if r > 0.0 { prim::rounded_box(w, h, d, r, seg) } else { prim::cuboid(w, h, d) }.with_shape(sh))
            }
            "sphere" => {
                a.check_named(&["r", "seg"])?;
                let r = a.positive(0, "r")?;
                let s = segs(a.num_or(1, "seg", auto(r) + 8.0)?);
                mesh(prim::wrap_uv(prim::sphere(r, s), prim::Wrap::Sphere, r).with_shape(Shape::Sphere { r }))
            }
            "cylinder" => {
                a.check_named(&["r", "h", "top", "seg", "caps", "round"])?;
                let r = a.num(0, "r")?;
                let h = a.positive(1, "h")?;
                let top = a.num_or(2, "top", r)?;
                let s = segs(a.num_or(3, "seg", auto(r.max(top)))?);
                let caps = a.num_or(4, "caps", 1.0)? > 0.0;
                let round = a.num_or(5, "round", 0.0)?;
                if round > 0.0 {
                    if (top - r).abs() > 1e-9 {
                        return err(at, "cylinder: round works only when top equals r");
                    }
                    return mesh(prim::rounded_cylinder(r, h, round, s).with_shape(Shape::Cyl { r1: r, r2: r, hh: h / 2.0, round }));
                }
                let m = prim::wrap_uv(prim::cylinder(r, top, h, s, caps), prim::Wrap::Cylinder, r.max(top));
                mesh(if caps { m.with_shape(Shape::Cyl { r1: r, r2: top, hh: h / 2.0, round: 0.0 }) } else { m })
            }
            "cone" => {
                a.check_named(&["r", "h", "seg"])?;
                let r = a.positive(0, "r")?;
                let h = a.positive(1, "h")?;
                let s = segs(a.num_or(2, "seg", auto(r))?);
                mesh(prim::wrap_uv(prim::cylinder(r, 0.0, h, s, true), prim::Wrap::Cylinder, r).with_shape(Shape::Cyl { r1: r, r2: 0.0, hh: h / 2.0, round: 0.0 }))
            }
            "tube" | "pipe" => {
                a.check_named(&["r", "h", "thick", "seg"])?;
                let r = a.positive(0, "r")?;
                let h = a.positive(1, "h")?;
                let t = a.positive(2, "thick")?;
                let s = segs(a.num_or(3, "seg", auto(r))?);
                mesh(prim::wrap_uv(prim::tube(r, h, t, s), prim::Wrap::Cylinder, r).with_shape(Shape::Tube { r, hh: h / 2.0, t }))
            }
            "torus" | "ring" => {
                a.check_named(&["r", "thick", "seg", "seg2"])?;
                let r = a.positive(0, "r")?;
                let t = a.positive(1, "thick")?;
                let s = segs(a.num_or(2, "seg", auto(r) + 8.0)?);
                let s2 = segs(a.num_or(3, "seg2", auto(t))?);
                mesh(prim::torus(r, t, s, s2).with_shape(Shape::Torus { big: r, small: t }))
            }
            "capsule" => {
                a.check_named(&["r", "h", "seg"])?;
                let r = a.positive(0, "r")?;
                let h = a.positive(1, "h")?;
                let s = segs(a.num_or(2, "seg", auto(r))?);
                mesh(prim::wrap_uv(prim::capsule(r, h, s), prim::Wrap::Cylinder, r).with_shape(Shape::Capsule { r, half: (h / 2.0 - r).max(0.0) }))
            }
            "plane" => {
                a.check_named(&["w", "d"])?;
                let w = a.positive(0, "w")?;
                let d = a.positive(1, "d")?;
                mesh(prim::plane(w, d))
            }
            "wedge" | "ramp" => {
                a.check_named(&["w", "h", "d"])?;
                mesh(prim::wedge(a.positive(0, "w")?, a.positive(1, "h")?, a.positive(2, "d")?))
            }
            "prism" => {
                a.check_named(&["sides", "r", "h"])?;
                let sides = a.num(0, "sides")?.round().max(3.0) as usize;
                mesh(prim::prism(sides, a.positive(1, "r")?, a.positive(2, "h")?))
            }
            "extrude" => {
                a.check_named(&["points", "depth", "round", "seg", "smooth"])?;
                let p = a.get(0, "points").ok_or(Error { line: at.0, col: at.1, msg: "extrude: missing points".into() })?;
                let p = points(&p, at, "extrude")?;
                let d = a.positive(1, "depth")?;
                let r = a.num_or(2, "round", 0.0)?;
                let seg = a.num_or(3, "seg", 4.0)?.round().clamp(1.0, 32.0) as usize;
                let sm = a.num_or(4, "smooth", 30.0)?;
                let sh = Shape::Extrude { poly: crate::prim::dedup_points(&p), hd: d / 2.0, round: r.min(d / 2.0) };
                prim::extrude_round(&p, d, r, seg, sm).map(|m| Value::Mesh(Rc::new(m.with_shape(sh)))).map_err(|e| Error { line: at.0, col: at.1, msg: e })
            }
            "lathe" | "revolve" => {
                a.check_named(&["points", "seg", "angle", "smooth"])?;
                let p = a.get(0, "points").ok_or(Error { line: at.0, col: at.1, msg: "lathe: missing points".into() })?;
                let p = points(&p, at, "lathe")?;
                if p.iter().any(|q| q[0] < 0.0) {
                    return err(at, "lathe: radius (first number of each point) must be >= 0");
                }
                let rmax = p.iter().fold(0.0f64, |m, q| m.max(q[0]));
                let s = segs(a.num_or(1, "seg", auto(rmax))?);
                let ang = a.num_or(2, "angle", 360.0)?;
                let sm = a.num_or(3, "smooth", 40.0)?;
                let mut prof = p.clone();
                if let (Some(f), Some(l)) = (p.first().copied(), p.last().copied()) {
                    prof.push([0.0, l[1]]);
                    prof.insert(0, [0.0, f[1]]);
                }
                prim::lathe(&p, s, ang, sm).map(|m| Value::Mesh(Rc::new(if ang >= 359.999 { prim::wrap_uv(m, prim::Wrap::Cylinder, rmax).with_shape(Shape::Lathe { poly: prof }) } else { m }))).map_err(|e| Error { line: at.0, col: at.1, msg: e })
            }
            "rect" => {
                a.check_named(&["w", "h", "round", "seg"])?;
                let w = a.positive(0, "w")?;
                let h = a.positive(1, "h")?;
                let r = a.num_or(2, "round", 0.0)?.min(w / 2.0).min(h / 2.0);
                let seg = a.num_or(3, "seg", 4.0)?.round().max(1.0) as usize;
                let (x, y) = (w / 2.0, h / 2.0);
                if r <= 0.0 {
                    return Ok(pts_value(vec![[-x, -y], [x, -y], [x, y], [-x, y]]));
                }
                let mut p = Vec::new();
                let corners = [(x - r, -y + r, -90.0), (x - r, y - r, 0.0), (-x + r, y - r, 90.0), (-x + r, -y + r, 180.0)];
                for (cx, cy, a0) in corners {
                    for k in 0..=seg {
                        let ang = (a0 + 90.0 * k as f64 / seg as f64).to_radians();
                        p.push([cx + r * ang.cos(), cy + r * ang.sin()]);
                    }
                }
                Ok(pts_value(p))
            }
            "circle" => {
                a.check_named(&["r", "seg"])?;
                let r = a.positive(0, "r")?;
                let s = segs(a.num_or(1, "seg", auto(r))?);
                Ok(pts_value(prim::regular_polygon(s, r)))
            }
            "ngon" | "polygon" => {
                a.check_named(&["sides", "r"])?;
                let n = a.num(0, "sides")?.round().max(3.0) as usize;
                Ok(pts_value(prim::regular_polygon(n, a.positive(1, "r")?)))
            }
            "beam" | "rod" => {
                let is_rod = name == "rod";
                a.check_named(if is_rod { &["from", "to", "r", "seg"] } else { &["from", "to", "size", "round"] })?;
                let ends = |a: &mut Args, i: usize, n: &str| -> Result<V3, Error> {
                    let v = a.get(i, n).ok_or(Error { line: at.0, col: at.1, msg: format!("{name}: missing {n} point, e.g. {name}([0, 0, 0], [1, 1, 0], 0.03)") })?;
                    let p = points3(&Value::List(vec![v]), at, name)?;
                    Ok(p[0])
                };
                let p0 = ends(&mut a, 0, "from")?;
                let p1 = ends(&mut a, 1, "to")?;
                let d = p1 - p0;
                let len = d.len();
                if len < 1e-9 {
                    return err(at, &format!("{name}: from and to are the same point"));
                }
                let base = if is_rod {
                    let r = a.num_or(2, "r", 0.015)?;
                    let s = segs(a.num_or(3, "seg", auto(r))?);
                    prim::wrap_uv(prim::cylinder(r, r, len, s, true), prim::Wrap::Cylinder, r).with_shape(Shape::Cyl { r1: r, r2: r, hh: len / 2.0, round: 0.0 })
                } else {
                    let w = a.num_or(2, "size", 0.03)?;
                    let r = a.num_or(3, "round", 0.0)?.min(w * 0.49);
                    if r > 0.0 { prim::rounded_box(w, len, w, r, 3) } else { prim::cuboid(w, len, w) }.with_shape(Shape::Box { h: v3(w / 2.0, len / 2.0, w / 2.0), r })
                };
                let dir = d * (1.0 / len);
                let up = V3 { x: 0.0, y: 1.0, z: 0.0 };
                let axis = up.cross(dir);
                let rot = if axis.len() < 1e-9 {
                    if dir.y < 0.0 { M4::rot_x(180.0) } else { M4::identity() }
                } else {
                    M4::rot_axis(axis.norm(), up.dot(dir).clamp(-1.0, 1.0).acos().to_degrees())
                };
                let mid = (p0 + p1) * 0.5;
                mesh(base.transformed(&rot.then(M4::translate(mid))))
            }
            "text" | "label" => {
                a.check_named(&["text", "size", "depth", "align", "spacing", "line"])?;
                let t = match a.get(0, "text") {
                    Some(Value::Str(s)) => s,
                    Some(Value::Num(n)) => format!("{n}"),
                    _ => return err(at, "text: first argument is the text in quotes, e.g. text(\"SALE\", size: 0.1)"),
                };
                let align = match a.get(3, "align") {
                    None => 0,
                    Some(Value::Sym(s)) | Some(Value::Str(s)) => match s.as_str() {
                        "left" => -1,
                        "right" => 1,
                        "center" | "centre" | "middle" => 0,
                        _ => return err(at, "text: align is left, center or right"),
                    },
                    _ => return err(at, "text: align is left, center or right"),
                };
                let o = crate::text::TextOpts {
                    size: a.num_or(1, "size", 0.1)?.max(0.001),
                    depth: a.num_or(2, "depth", 0.01)?.max(0.0),
                    align,
                    spacing: a.num_or(4, "spacing", 0.0)?,
                    line: a.num_or(5, "line", 1.0)?.max(0.3),
                };
                let t = t.replace("\\n", "\n");
                crate::text::text(&t, &o).map(|m| Value::Mesh(Rc::new(m))).map_err(|e| Error { line: at.0, col: at.1, msg: e })
            }
            "stitches" | "stitch" => {
                a.check_named(&["path", "every", "length", "thick", "closed"])?;
                let path = a.get(0, "path").ok_or(Error { line: at.0, col: at.1, msg: "stitches: missing path, e.g. stitches(rect(0.4, 0.4, round: 0.05), closed: 1)".into() })?;
                let mut pts = points3(&path, at, "stitches path")?;
                let every = a.num_or(1, "every", 0.007)?.max(0.001);
                let len = a.num_or(2, "length", 0.004)?.max(0.0005).min(every);
                let thick = a.num_or(3, "thick", 0.0012)?.max(0.0002);
                let closed = a.num_or(4, "closed", 0.0)? > 0.0;
                if pts.len() < 2 {
                    return err(at, "stitches: the path needs at least 2 points");
                }
                if closed {
                    pts.push(pts[0]);
                }
                // plane normal of the path (Newell), used as the stitches' "up"
                let mut pn = V3::ZERO;
                for i in 0..pts.len() {
                    let (c, d) = (pts[i], pts[(i + 1) % pts.len()]);
                    pn = pn + v3((c.y - d.y) * (c.z + d.z), (c.z - d.z) * (c.x + d.x), (c.x - d.x) * (c.y + d.y));
                }
                let pn = if pn.len() < 1e-9 { v3(0., 1., 0.) } else { pn.norm() };
                // each stitch is a low ridge (4 triangles): light enough for hundreds of them
                let base = {
                    let (hl, hw, h) = (len / 2.0, thick / 2.0, thick * 0.35);
                    let mut b = Mesh::new();
                    let (l0, l1) = (v3(-hl, 0.0, -hw), v3(hl, 0.0, -hw));
                    let (r0, r1) = (v3(-hl, 0.0, hw), v3(hl, 0.0, hw));
                    let (c0, c1) = (v3(-hl * 0.8, h, 0.0), v3(hl * 0.8, h, 0.0));
                    let nl = v3(0.0, hw, -h).norm();
                    let nr = v3(0.0, hw, h).norm();
                    let vv = |p: V3, n: V3| {
                        let mut v = crate::mesh::Vertex::new(p, n);
                        v.uv = [p.x * 50.0, p.z * 50.0];
                        v
                    };
                    b.quad(vv(l0, nl), vv(c0, nl), vv(c1, nl), vv(l1, nl));
                    b.quad(vv(r1, nr), vv(c1, nr), vv(c0, nr), vv(r0, nr));
                    b
                };
                let mut outm = Mesh::new();
                let mut carry = every * 0.5;
                for w in pts.windows(2) {
                    let (p0, p1) = (w[0], w[1]);
                    let seg = (p1 - p0).len();
                    if seg < 1e-9 {
                        continue;
                    }
                    let t = (p1 - p0) * (1.0 / seg);
                    let mut up = pn - t * t.dot(pn);
                    if up.len() < 1e-6 {
                        up = if t.y.abs() < 0.9 { v3(0., 1., 0.) } else { v3(1., 0., 0.) };
                        up = up - t * t.dot(up);
                    }
                    let up = up.norm();
                    let side = t.cross(up);
                    let mut d = carry;
                    while d <= seg {
                        let c = p0 + t * d;
                        let rot = M4 { m: [[t.x, up.x, side.x, c.x], [t.y, up.y, side.y, c.y], [t.z, up.z, side.z, c.z]] };
                        outm.merge(&base.transformed(&rot));
                        d += every;
                    }
                    carry = d - seg;
                }
                if outm.tris.len() > 600_000 {
                    return err(at, "stitches: too many stitches; use a larger `every`");
                }
                mesh(outm)
            }
            "cushion" | "pillow" => {
                a.check_named(&["w", "h", "d", "soft", "seg"])?;
                let (w, h, d) = (a.positive(0, "w")?, a.positive(1, "h")?, a.positive(2, "d")?);
                let soft = a.num_or(3, "soft", 0.35)?;
                let seg = a.num_or(4, "seg", 24.0)?.round().clamp(8.0, 96.0) as usize;
                mesh(prim::cushion(w, h, d, soft, seg).with_shape(Shape::Super { a: v3(w / 2.0, h / 2.0, d / 2.0), e: soft.clamp(0.05, 1.0) }))
            }
            "gear" => {
                a.check_named(&["teeth", "m", "thick", "hole", "angle", "helix", "clear"])?;
                let z = a.num(0, "teeth")?.round();
                if !(4.0..=400.0).contains(&z) {
                    return err(at, format!("gear: teeth must be 4 to 400, got {z}"));
                }
                let md = a.positive(1, "m")?;
                let th = a.positive(2, "thick")?;
                if md > 0.1 {
                    return err(at, format!("gear: m (module) is in meters, got {md}; a 2 mm module is m: 2mm"));
                }
                let hole = a.num_or(3, "hole", 0.0)?;
                let pa = a.num_or(4, "angle", 20.0)?.clamp(10.0, 35.0);
                let helix = a.num_or(5, "helix", 0.0)?.clamp(-60.0, 60.0);
                let clear = a.num_or(6, "clear", 0.0)?.max(0.0);
                let rf = md * z / 2.0 - 1.25 * md;
                if hole >= 2.0 * rf * 0.95 {
                    return err(at, format!("gear: hole {:.1} mm is wider than the gear body ({:.1} mm)", hole * 1000.0, 2.0 * rf * 1000.0));
                }
                let mut g = crate::mech::gear(z as usize, md, th, hole, pa, helix, clear);
                if helix.abs() < 1e-9 {
                    use crate::sdf::{Field, Piece};
                    let poly = crate::mech::gear_outline(z as usize, md, pa, clear);
                    let mut body = Piece::new(Shape::Extrude { poly, hd: th / 2.0, round: 0.0 });
                    body.inv = M4 { m: [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, -1.0, 0.0], [0.0, 1.0, 0.0, 0.0]] };
                    g.pieces = if hole > 0.0 {
                        let c = Piece::new(Shape::Cyl { r1: hole / 2.0, r2: hole / 2.0, hh: th, round: 0.0 });
                        vec![Piece::new(Shape::Blend(std::sync::Arc::new(Field::new(vec![body], vec![c], 0.0, 0.0))))]
                    } else {
                        vec![body]
                    };
                }
                mesh(g)
            }
            "thread" | "bolt" | "screw" | "nut" | "washer" => {
                let d = a.positive(0, "d")?;
                if d > 0.2 {
                    return err(at, format!("{name}: d is in meters, got {d}; an M8 {name} is {name}(8mm{})", if name == "bolt" || name == "screw" || name == "thread" { ", 30mm" } else { "" }));
                }
                match name {
                    "thread" => {
                        a.check_named(&["d", "h", "pitch"])?;
                        let h = a.positive(1, "h")?;
                        let p = a.num_or(2, "pitch", crate::mech::coarse_pitch(d))?.max(d * 0.02);
                        mesh(crate::mech::thread_rod(d, h, p))
                    }
                    "bolt" | "screw" => {
                        a.check_named(&["d", "length", "pitch", "thread", "head"])?;
                        let l = a.positive(1, "length")?;
                        let p = a.num_or(2, "pitch", crate::mech::coarse_pitch(d))?.max(d * 0.02);
                        // ISO 4014: thread length 2d + 6 mm, fully threaded when short
                        let b = if l <= 2.0 * d + 0.012 { l } else { 2.0 * d + 0.006 };
                        let b = a.num_or(3, "thread", b)?;
                        let head = match a.get(4, "head") {
                            None => crate::mech::Head::Hex,
                            Some(Value::Sym(s)) | Some(Value::Str(s)) => match s.as_str() {
                                "hex" => crate::mech::Head::Hex,
                                "socket" | "allen" | "cap" => crate::mech::Head::Socket,
                                _ => return err(at, format!("{name}: head must be hex or socket, got '{s}'")),
                            },
                            Some(v) => return err(at, format!("{name}: head must be hex or socket, got {}", v.kind())),
                        };
                        mesh(crate::mech::bolt(d, l, p, b, head))
                    }
                    "nut" => {
                        a.check_named(&["d", "pitch", "clear", "h"])?;
                        let p = a.num_or(1, "pitch", crate::mech::coarse_pitch(d))?.max(d * 0.02);
                        let c = a.num_or(2, "clear", 0.0)?.max(0.0);
                        let h = a.num_or(3, "h", 0.8 * d)?;
                        mesh(crate::mech::nut(d, p, c, h))
                    }
                    _ => {
                        a.check_named(&["d"])?;
                        // ISO 7089: hole d + 0.4..1 mm, outside 2 d, thickness 0.2 d
                        let (r_in, r_out, h) = (d / 2.0 + (0.0002 + d * 0.025), d, (0.2 * d).max(0.0003));
                        let t = r_out - r_in;
                        let s = segs(auto(r_out));
                        mesh(prim::wrap_uv(prim::tube(r_out, h, t, s), prim::Wrap::Cylinder, r_out).with_shape(Shape::Tube { r: r_out, hh: h / 2.0, t }))
                    }
                }
            }
            "blend" | "melt" => {
                a.check_named(&["r", "cut", "cut_r", "detail"])?;
                let r = match a.named.iter().find(|(n, _)| n == "r") { Some((_, Value::Num(x))) => *x, _ => 0.02 };
                let rc = match a.named.iter().find(|(n, _)| n == "cut_r") { Some((_, Value::Num(x))) => *x, _ => r * 0.5 };
                let cell = match a.named.iter().find(|(n, _)| n == "detail") { Some((_, Value::Num(x))) => Some(*x), _ => None };
                let mut cuts = Vec::new();
                if let Some(c) = a.named.iter().find(|(n, _)| n == "cut").map(|x| x.1.clone()) {
                    match c {
                        Value::List(l) => {
                            for v in l {
                                cuts.push(self.want_mesh(v, at, "blend cut")?);
                            }
                        }
                        v => cuts.push(self.want_mesh(v, at, "blend cut")?),
                    }
                }
                let mut parts = Vec::new();
                for v in a.pos.clone() {
                    parts.push(self.want_mesh(v, at, "blend")?);
                }
                if parts.is_empty() {
                    return err(at, "blend: give the shapes to melt together, e.g. blend(seat, back, r: 3cm)");
                }
                mesh(self.blend(parts, cuts, r, rc, cell, at)?)
            }
            "sweep" => {
                a.check_named(&["profile", "path", "closed", "twist", "scale", "smooth", "caps"])?;
                let prof = a.get(0, "profile").ok_or(Error { line: at.0, col: at.1, msg: "sweep: missing profile (2D points, e.g. circle(0.02))".into() })?;
                let prof = points(&prof, at, "sweep profile")?;
                let path = a.get(1, "path").ok_or(Error { line: at.0, col: at.1, msg: "sweep: missing path (3D points, e.g. spline([[0,0,0],[0,1,0],[1,1,0]]))".into() })?;
                let path = points3(&path, at, "sweep path")?;
                let o = crate::sweep::SweepOpts {
                    closed: a.num_or(2, "closed", 0.0)? > 0.0,
                    twist: a.num_or(3, "twist", 0.0)?,
                    scale_end: a.num_or(4, "scale", 1.0)?,
                    smooth: a.num_or(5, "smooth", 40.0)?,
                    caps: a.num_or(6, "caps", 1.0)? > 0.0,
                };
                crate::sweep::sweep(&prof, &path, &o).map(|m| Value::Mesh(Rc::new(m))).map_err(|e| Error { line: at.0, col: at.1, msg: e })
            }
            "loft" => {
                a.check_named(&["sections", "heights", "caps", "smooth"])?;
                let secs = match a.get(0, "sections") {
                    Some(Value::List(l)) => l,
                    _ => return err(at, "loft: first argument is a list of 2D sections, e.g. [circle(0.2), rect(0.3, 0.3)]"),
                };
                // rings of 3D points: skinned as given, point i to point i
                let is3d = matches!(secs.first(), Some(Value::List(r)) if matches!(r.first(), Some(Value::List(p)) if p.len() == 3));
                if is3d {
                    let mut rings = Vec::new();
                    for s in &secs {
                        rings.push(points3(s, at, "loft ring")?);
                    }
                    let caps = a.num_or(2, "caps", 1.0)? > 0.0;
                    return crate::sweep::skin(&rings, caps).map(|m| Value::Mesh(Rc::new(m))).map_err(|e| Error { line: at.0, col: at.1, msg: e });
                }
                let mut sections = Vec::new();
                for s in &secs {
                    sections.push(points(s, at, "loft section")?);
                }
                let hs = match a.get(1, "heights") {
                    Some(Value::List(l)) => l,
                    _ => return err(at, "loft: second argument is a list of heights, one per section, e.g. [0, 0.5, 1]"),
                };
                let mut heights = Vec::new();
                for h in &hs {
                    match h {
                        Value::Num(n) => heights.push(*n),
                        _ => return err(at, "loft: heights must be numbers"),
                    }
                }
                let caps = a.num_or(2, "caps", 1.0)? > 0.0;
                let smooth = a.num_or(3, "smooth", 1.0)? > 0.0;
                crate::sweep::loft(&sections, &heights, caps, smooth).map(|m| Value::Mesh(Rc::new(m))).map_err(|e| Error { line: at.0, col: at.1, msg: e })
            }
            "spline" => {
                a.check_named(&["points", "seg", "closed"])?;
                let p = a.get(0, "points").ok_or(Error { line: at.0, col: at.1, msg: "spline: missing points".into() })?;
                // rows of 4 or more numbers: each column is curved on its own (tables of sizes)
                if let Value::List(l) = &p {
                    if let Some(Value::List(r0)) = l.first() {
                        if r0.len() > 3 {
                            let seg = a.num_or(1, "seg", 8.0)?.round().clamp(1.0, 64.0) as usize;
                            let closed = a.num_or(2, "closed", 0.0)? > 0.0;
                            let mut rows: Vec<Vec<f64>> = Vec::new();
                            for r in l {
                                match r {
                                    Value::List(c) if c.len() == r0.len() && c.iter().all(|x| matches!(x, Value::Num(_))) => {
                                        rows.push(c.iter().map(|x| if let Value::Num(n) = x { *n } else { 0.0 }).collect())
                                    }
                                    _ => return err(at, format!("spline: every row must hold {} numbers, like the first one", r0.len())),
                                }
                            }
                            let cols: Vec<Vec<V3>> = (0..r0.len()).map(|c| {
                                let col: Vec<V3> = rows.iter().map(|r| v3(r[c], 0.0, 0.0)).collect();
                                crate::sweep::spline(&col, seg, closed)
                            }).collect();
                            return Ok(Value::List((0..cols[0].len()).map(|i| Value::List(cols.iter().map(|c| Value::Num(c[i].x)).collect())).collect()));
                        }
                    }
                }
                let flat = matches!(&p, Value::List(l) if l.first().map(|q| matches!(q, Value::List(c) if c.len() == 2)).unwrap_or(false));
                let p = points3(&p, at, "spline")?;
                let seg = a.num_or(1, "seg", 8.0)?.round().clamp(1.0, 64.0) as usize;
                let closed = a.num_or(2, "closed", 0.0)? > 0.0;
                let out = crate::sweep::spline(&p, seg, closed);
                Ok(if flat { pts_value(out.iter().map(|q| [q.x, q.y]).collect()) } else { pts3_value(out) })
            }
            "bezier" => {
                a.check_named(&["seg"])?;
                if a.pos.len() != 4 {
                    return err(at, "bezier: give 4 points: start, control 1, control 2, end");
                }
                let all = points3(&Value::List(a.pos.clone()), at, "bezier")?;
                let seg = a.num_or(4, "seg", 16.0)?.round().clamp(2.0, 128.0) as usize;
                Ok(pts3_value(crate::sweep::bezier([all[0], all[1], all[2], all[3]], seg)))
            }
            "arc" => {
                a.check_named(&["r", "from", "to", "seg"])?;
                let r = a.positive(0, "r")?;
                let from = a.num_or(1, "from", 0.0)?;
                let to = a.num_or(2, "to", 90.0)?;
                let seg = a.num_or(3, "seg", 12.0)?.round().clamp(1.0, 256.0) as usize;
                Ok(pts_value((0..=seg).map(|i| {
                    let t = (from + (to - from) * i as f64 / seg as f64).to_radians();
                    [r * t.cos(), r * t.sin()]
                }).collect()))
            }
            "range" => {
                a.check_named(&["from", "to", "step"])?;
                let r = if a.pos.len() == 1 && a.named.is_empty() {
                    range_values(0.0, a.num(0, "to")?, 1.0, at)?
                } else {
                    let (from, to, step) = (a.num(0, "from")?, a.num(1, "to")?, a.num_or(2, "step", 1.0)?);
                    range_values(from, to, step, at)?
                };
                Ok(Value::List(r))
            }
            "union" | "group" => {
                let mut acc: Option<Mesh> = None;
                for v in a.pos.clone() {
                    let m = self.want_mesh(v, at, name)?;
                    acc = Some(match acc {
                        None => (*m).clone(),
                        Some(prev) => {
                            if name == "union" {
                                self.no_joints(&prev, at, "union")?;
                                self.no_joints(&m, at, "union")?;
                                csg::union(&prev, &m)
                            } else {
                                let mut p = prev;
                                self.add(&mut p, &m);
                                p
                            }
                        }
                    });
                }
                acc.map(|m| Value::Mesh(Rc::new(m))).ok_or(Error { line: at.0, col: at.1, msg: format!("{name}: needs at least one shape") })
            }
            "sqrt" | "sin" | "cos" | "abs" | "round" => {
                let x = a.num(0, "x")?;
                Ok(Value::Num(match name {
                    "sqrt" => x.max(0.0).sqrt(),
                    "sin" => x.to_radians().sin(),
                    "cos" => x.to_radians().cos(),
                    "abs" => x.abs(),
                    _ => x.round(),
                }))
            }
            "len" => match a.pos.first() {
                Some(Value::List(l)) => Ok(Value::Num(l.len() as f64)),
                _ => err(at, "len: give one list, e.g. len([1, 2, 3]) = 3"),
            },
            "min" | "max" => {
                let x = a.num(0, "a")?;
                let y = a.num(1, "b")?;
                Ok(Value::Num(if name == "min" { x.min(y) } else { x.max(y) }))
            }
            _ => {
                let pname = if name == "paint" { "plain" } else if name == "emissive" { "neon" } else { name };
                if let Some(mut m) = Material::preset(pname) {
                    if let Some(v) = a.pos.first() {
                        match v {
                            Value::Color(c) => m.color = *c,
                            Value::Sym(s) | Value::Str(s) => {
                                m.color = material::named_color(s).ok_or(Error { line: at.0, col: at.1, msg: format!("{name}: unknown color '{s}'") })?
                            }
                            other => return err(at, format!("{name}: first argument should be a color, got {}", other.kind())),
                        }
                    }
                    for (k, v) in a.named.clone() {
                        let p = match v {
                            Value::Num(n) => Param::Num(n),
                            Value::Color(c) => Param::Color(c),
                            Value::Sym(s) | Value::Str(s) => Param::Text(s),
                            other => return err(at, format!("{name}: '{k}' cannot be {}", other.kind())),
                        };
                        m.apply(&k, &p).map_err(|e| Error { line: at.0, col: at.1, msg: format!("{name}: {e}") })?;
                    }
                    if a.pos.first().is_some() {
                        m.user_color = true;
                    }
                    if let Some(w) = m.resolve_photo() {
                        self.warnings.push(format!("line {}: {name}: {w}", at.0));
                    }
                    self.materials.push(m);
                    return Ok(Value::Mat(self.materials.len() - 1));
                }
                if self.vars.contains_key(name) {
                    return err(at, format!("'{name}' is a variable, not a function (remove the parentheses)"));
                }
                let mut names: Vec<&str> = FN_NAMES.to_vec();
                names.extend(self.funcs.keys().map(|k| k.as_str()));
                err(at, format!("unknown function '{name}'.{}", suggest(name, &names)))
            }
        }
    }

    fn axis(&self, v: Option<Value>, at: (usize, usize), what: &str) -> Result<usize, Error> {
        match v {
            Some(Value::Sym(s)) | Some(Value::Str(s)) => axis_index(&s).ok_or(Error { line: at.0, col: at.1, msg: format!("{what}: axis must be x, y or z, got '{s}'") }),
            Some(other) => err(at, format!("{what}: axis must be x, y or z, got {}", other.kind())),
            None => err(at, format!("{what}: missing axis (x, y or z)")),
        }
    }

    /// Melt basic shapes into one smooth surface (soft fillets of radius r where they meet).
    fn blend(&mut self, parts: Vec<Rc<Mesh>>, cuts: Vec<Rc<Mesh>>, r: f64, rc: f64, cell: Option<f64>, at: (usize, usize)) -> Result<Mesh, Error> {
        self.blend_tol(parts, cuts, r, rc, cell, at, 0.18)
    }

    /// `tol`: how far simplification may move the surface, in grid cells.
    fn blend_tol(&mut self, parts: Vec<Rc<Mesh>>, cuts: Vec<Rc<Mesh>>, r: f64, rc: f64, cell: Option<f64>, at: (usize, usize), tol: f64) -> Result<Mesh, Error> {
        use crate::sdf::{Field, Piece};
        let mut add: Vec<Piece> = Vec::new();
        let mut rest = Mesh::new();
        for m in &parts {
            self.no_joints(m, at, "blend")?;
            let (p, r) = melt_pieces(m);
            add.extend(p);
            rest.merge(&r);
        }
        if !rest.tris.is_empty() {
            self.warnings.push(format!("line {}: blend: a part with an open surface (a hole or a single sheet) is added as it is, not melted", at.0));
        }
        let mut cut: Vec<Piece> = Vec::new();
        for m in &cuts {
            let (p, r) = melt_pieces(m);
            if !r.tris.is_empty() || p.is_empty() {
                return err(at, "blend cut: the shape must be closed (no holes or single sheets)");
            }
            cut.extend(p);
        }
        if add.is_empty() {
            return err(at, "blend: needs closed shapes (basic shapes, loft, sweep, cuts); an open surface cannot be melted");
        }
        let f = Field::new(add, cut, r.max(0.0), rc.max(0.0));
        let (lo, hi) = f.bounds();
        let ext = (hi - lo).x.max((hi - lo).y).max((hi - lo).z).max(1e-3);
        let thin = f.add.iter().map(|p| p.thinnest()).fold(f64::INFINITY, f64::min);
        let detail = (self.texsize as f64 / 512.0).sqrt();
        let h = match cell {
            Some(c) if c > 0.0 => c.max(ext / 600.0),
            // 0.9: 85 cells across and half the thinnest part (was 110 and 1/2.5): the same
            // look after simplification (checked side by side), about 1.7x fewer field reads
            _ => (ext / (85.0 * detail)).min(thin / 2.0).max(ext / (320.0 * detail)).max(0.0005),
        };
        let dbg = std::env::var_os("MESHORA_DEBUG").is_some();
        let t0 = crate::par::Tick::now();
        let mut m = crate::sdf::mesh(&f, h, 1);
        let t1 = t0.ms();
        crate::sdf::paint(&f, &mut m);
        let t2 = t0.ms();
        let n0 = m.tris.len();
        if m.tris.len() > 2000 {
            m = crate::optimize::simplify_fast(&m, 0.08, h * tol);
        }
        let t3 = t0.ms();
        crate::sdf::finish(&f, &mut m, h, 1);
        if dbg {
            eprintln!("blend: cell {:.1} mm, mesh {t1:.0} ms ({n0} tris), paint {:.0} ms, simplify {:.0} ms ({} tris), finish {:.0} ms", h * 1000.0, t2 - t1, t3 - t2, m.tris.len(), t0.ms() - t3);
        }
        let mut out = Mesh::new();
        out.tris = m.tris;
        out.pieces = vec![Piece::new(Shape::Blend(std::sync::Arc::new(f)))];
        out.merge(&rest);
        Ok(out)
    }

    /// Round or chamfer the picked edges; edges not picked stay sharp.
    fn edge_treat(&mut self, m: &Mesh, r: f64, picks: Vec<crate::sdf::Pick>, chamfer: bool, cell: Option<f64>, at: (usize, usize)) -> Result<Mesh, Error> {
        use crate::sdf::{Field, Piece};
        let what = if chamfer { ".chamfer" } else { ".fillet" };
        let mut picked = (0usize, false);
        let add: Vec<Piece> = m.pieces.iter().map(|p| edge_piece(p, &M4::identity(), &picks, r, chamfer, 1.0, &mut picked)).collect();
        if picked.0 == 0 && !picked.1 {
            self.warnings.push(format!("line {}: {what}: no edges matched{}; nothing was changed", at.0, if picks.is_empty() { " (spheres, capsules, cushions and lathes have no sharp edges)" } else { " the edges you picked (top means edges of a face that points up, x/y/z edges along that axis)" }));
        }
        let f = Field::new(add, Vec::new(), 0.0, 0.0);
        // exact rings of points when the shape allows it (boxes, cylinders, tubes,
        // extrusions and gears, joined and cut); otherwise mesh the field
        let exact = if std::env::var_os("MESHORA_FIELD_EDGES").is_none() { crate::brep::edge_treat(&m.pieces, &picks, r, chamfer) } else { None };
        let mm = match exact {
            Some(b) => b,
            None => self.edge_field(&f, r, chamfer, cell),
        };
        let part = m.tris.first().map(|t| t.part).unwrap_or(0);
        let fine = f.add.iter().map(|p| min_treat(p, 1.0)).fold(r, f64::min) * 0.02;
        let mut mm = mm;
        for t in mm.tris.iter_mut() {
            t.part = part;
            t.fine = fine as f32;
        }
        let mut out = Mesh::new();
        out.tris = mm.tris;
        out.pieces = vec![Piece::new(Shape::Blend(std::sync::Arc::new(f)))];
        Ok(out)
    }

    fn edge_field(&self, f: &crate::sdf::Field, r: f64, chamfer: bool, cell: Option<f64>) -> Mesh {
        let (lo, hi) = f.bounds();
        let ext = (hi - lo).x.max((hi - lo).y).max((hi - lo).z).max(1e-3);
        let thin = f.add.iter().map(|p| p.thinnest()).fold(f64::INFINITY, f64::min);
        let detail = (self.texsize as f64 / 512.0).sqrt();
        let h = match cell {
            Some(c) if c > 0.0 => c.max(ext / 600.0),
            // flat faces and sharp edges come out exact at any cell size; the cells only
            // need to be small enough for the rounds, chamfers and curved walls
            _ => (if chamfer { r / 2.0 } else { r / 3.0 }).min(f.add.iter().map(|p| min_treat(p, 1.0) / 2.0).fold(f64::INFINITY, f64::min)).min(thin / 2.5).min(ext / (40.0 * detail)).max(ext / (300.0 * detail)).max(0.0002),
        };
        let mut mm = crate::sdf::mesh_sharp(f, h);
        crate::sdf::paint(f, &mut mm);
        if mm.tris.len() > 2000 {
            mm = crate::optimize::simplify_fast(&mm, 0.08, h * 0.05);
        }
        crate::sdf::finish_sharp(f, &mut mm, h, 1);
        mm
    }

    fn method(&mut self, obj: Value, name: &str, mut a: Args) -> Result<Value, Error> {
        let at = a.at;
        if let Value::Mat(_) = obj {
            return err(at, format!(".{name}: materials have no methods; set options inside the call, e.g. wood(color: #aa7744, rough: 0.5)"));
        }
        let m = self.want_mesh(obj, at, &format!(".{name}"))?;
        let out = |m: Mesh| Ok(Value::Mesh(Rc::new(m)));
        if matches!(name, "bend" | "taper" | "wrinkle" | "subdivide" | "subd" | "cut" | "subtract" | "join" | "keep" | "intersect" | "blend" | "melt" | "fillet" | "chamfer" | "bevel") {
            self.no_joints(&m, at, &format!(".{name}"))?;
        }
        match name {
            "move" | "at" | "translate" => {
                a.check_named(&["x", "y", "z"])?;
                let t = v3(a.num_or(0, "x", 0.0)?, a.num_or(1, "y", 0.0)?, a.num_or(2, "z", 0.0)?);
                out(m.transformed(&M4::translate(t)))
            }
            "rotate" | "rot" => {
                a.check_named(&["x", "y", "z"])?;
                let (rx, ry, rz) = (a.num_or(0, "x", 0.0)?, a.num_or(1, "y", 0.0)?, a.num_or(2, "z", 0.0)?);
                let r = M4::rot_x(rx).then(M4::rot_y(ry)).then(M4::rot_z(rz));
                out(m.transformed(&r))
            }
            "scale" => {
                a.check_named(&["x", "y", "z"])?;
                let s = if a.pos.len() == 1 && a.named.is_empty() {
                    let s = a.num(0, "s")?;
                    v3(s, s, s)
                } else {
                    v3(a.num_or(0, "x", 1.0)?, a.num_or(1, "y", 1.0)?, a.num_or(2, "z", 1.0)?)
                };
                if s.x == 0.0 || s.y == 0.0 || s.z == 0.0 {
                    return err(at, ".scale: factors must not be 0");
                }
                out(m.transformed(&M4::scale(s)))
            }
            "mirror" | "flip" => {
                let ax = self.axis(a.get(0, "axis"), at, name)?;
                let mut s = v3(1., 1., 1.);
                s.set(ax, -1.0);
                let mirrored = m.transformed(&M4::scale(s));
                if name == "flip" {
                    out(mirrored)
                } else if mirrored.tris.is_empty() {
                    out((*m).clone())
                } else {
                    let mut r = (*m).clone();
                    let mirrored = self.copy_parts(mirrored);
                    r.merge(&mirrored);
                    out(r)
                }
            }
            "bend" => {
                a.check_named(&["angle", "along", "toward"])?;
                let ang = a.num(0, "angle")?;
                let al = match a.get(1, "along") { None => 1, v => self.axis(v, at, "bend")? };
                let tw = match a.get(2, "toward") { None => if al == 2 { 1 } else { 2 }, v => self.axis(v, at, "bend")? };
                if al == tw {
                    return err(at, ".bend: along and toward must be different axes, e.g. .bend(20, along: y, toward: z)");
                }
                if ang.abs() < 1e-9 {
                    return out((*m).clone());
                }
                let (lo, hi) = m.bounds();
                let (s0, s1) = (lo.get(al), hi.get(al));
                let len = (s1 - s0).max(1e-9);
                let r = len / ang.to_radians();
                let mid = 0.5 * (s0 + s1);
                let pieces = (ang.abs() / 3.0).ceil().clamp(4.0, 64.0) as usize;
                let mut o = m.slice(al, pieces);
                o.pieces.clear();
                for t in o.tris.iter_mut() {
                    for v in t.v.iter_mut() {
                        let (s, d) = (v.p.get(al) - mid, v.p.get(tw));
                        let ph = s / r;
                        let k = (r - d) / r;
                        v.p.set(al, mid + (r - d) * ph.sin());
                        v.p.set(tw, r - (r - d) * ph.cos());
                        let (ns, nd) = (v.n.get(al) / if k.abs() < 1e-9 { 1e-9 } else { k }, v.n.get(tw));
                        v.n.set(al, ns * ph.cos() - nd * ph.sin());
                        v.n.set(tw, ns * ph.sin() + nd * ph.cos());
                        v.n = v.n.norm();
                    }
                }
                out(o)
            }
            "taper" => {
                a.check_named(&["scale", "along"])?;
                let sc = a.num(0, "scale")?;
                if sc <= 0.0 {
                    return err(at, ".taper: scale must be above 0 (1 keeps the size, 0.5 halves it at the + end)");
                }
                let al = match a.get(1, "along") { None => 1, v => self.axis(v, at, "taper")? };
                let (lo, hi) = m.bounds();
                let len = (hi.get(al) - lo.get(al)).max(1e-9);
                let c = (lo + hi) * 0.5;
                let mut o = (*m).clone();
                o.pieces.clear();
                for t in o.tris.iter_mut() {
                    for v in t.v.iter_mut() {
                        let f = 1.0 + (sc - 1.0) * (v.p.get(al) - lo.get(al)) / len;
                        let df = (sc - 1.0) / len;
                        let mut ny = v.n.get(al);
                        for ax in 0..3 {
                            if ax != al {
                                let x = v.p.get(ax) - c.get(ax);
                                ny -= x * df / f * v.n.get(ax);
                                v.p.set(ax, c.get(ax) + x * f);
                                v.n.set(ax, v.n.get(ax) / f);
                            }
                        }
                        v.n.set(al, ny);
                        v.n = v.n.norm();
                    }
                }
                out(o)
            }
            "array" => {
                a.check_named(&["count", "x", "y", "z"])?;
                let n = a.num(0, "count")?.round().clamp(1.0, 1000.0) as usize;
                let d = v3(a.num_or(1, "x", 0.0)?, a.num_or(2, "y", 0.0)?, a.num_or(3, "z", 0.0)?);
                let mut r = Mesh::new();
                for i in 0..n {
                    let c = m.transformed(&M4::translate(d * i as f64));
                    let c = if i == 0 { c } else { self.copy_parts(c) };
                    r.merge(&c);
                }
                out(r)
            }
            "radial" => {
                a.check_named(&["count", "axis", "angle"])?;
                let n = a.num(0, "count")?.round().clamp(1.0, 1000.0) as usize;
                let ax = match a.get(1, "axis") {
                    None => 1,
                    v => self.axis(v, at, "radial")?,
                };
                let ang = a.num_or(2, "angle", 360.0)?;
                let step = if (ang - 360.0).abs() < 1e-9 { ang / n as f64 } else { ang / (n.max(2) - 1) as f64 };
                let mut axis = V3::ZERO;
                axis.set(ax, 1.0);
                let mut r = Mesh::new();
                for i in 0..n {
                    let c = m.transformed(&M4::rot_axis(axis, step * i as f64));
                    let c = if i == 0 { c } else { self.copy_parts(c) };
                    r.merge(&c);
                }
                out(r)
            }
            "mat" | "paint" | "material" => match a.get(0, "material") {
                Some(Value::Mat(i)) => {
                    let mut r = (*m).clone();
                    r.set_material(i, false);
                    out(r)
                }
                Some(Value::Sym(s)) => {
                    let mats: Vec<&str> = self.vars.iter().filter(|(_, v)| matches!(v, Value::Mat(_))).map(|(k, _)| k.as_str()).collect();
                    err(at, format!(".mat: unknown material '{s}'.{} Define it first, e.g. {s} = wood(color: #aa7744)", suggest(&s, &mats)))
                }
                Some(Value::Color(c)) => {
                    let mut mm = Material::preset("plain").unwrap();
                    mm.color = c;
                    self.materials.push(mm);
                    let mut r = (*m).clone();
                    r.set_material(self.materials.len() - 1, false);
                    out(r)
                }
                Some(other) => err(at, format!(".mat: expected a material, got {}", other.kind())),
                None => err(at, ".mat: missing material"),
            },
            "grain" | "uv" => {
                let ax = self.axis(a.get(0, "axis"), at, "grain")?;
                let mut r = (*m).clone();
                r.reproject_uv(ax);
                out(r)
            }
            "wrinkle" => {
                a.check_named(&["depth", "size", "seed"])?;
                let depth = a.num_or(0, "depth", 0.003)?;
                let size = a.num_or(1, "size", 0.08)?.max(0.005);
                let seed = a.num_or(2, "seed", 1.0)? as i64;
                // a handful of random plane waves gives soft, non-repeating folds
                let waves: Vec<(V3, f64, f64)> = (0..7)
                    .map(|i| {
                        let r = |k: i64| crate::noise::rnd(seed * 31 + i, k, 0x5eed);
                        let d = v3(r(1) * 2.0 - 1.0, r(2) * 2.0 - 1.0, r(3) * 2.0 - 1.0).norm();
                        let f = (0.6 + r(4) * 1.4) / size;
                        (d * f, r(5) * std::f64::consts::TAU, 1.0 / (1.0 + i as f64 * 0.35))
                    })
                    .collect();
                let norm: f64 = waves.iter().map(|w| w.2).sum();
                let mut r = (*m).clone();
                r.pieces.clear();
                for t in r.tris.iter_mut() {
                    for v in t.v.iter_mut() {
                        let h: f64 = waves.iter().map(|(k, ph, amp)| amp * (k.dot(v.p) + ph).sin()).sum::<f64>() / norm;
                        v.p = v.p + v.n * (h * depth);
                    }
                    t.fine = (depth.abs() * 0.12) as f32;
                }
                r.smooth(75.0);
                out(r)
            }
            "smooth" => {
                let ang = a.num_or(0, "angle", 30.0)?;
                let mut r = (*m).clone();
                r.smooth(ang);
                out(r)
            }
            "flat" => {
                let mut r = (*m).clone();
                r.smooth(0.0);
                out(r)
            }
            "cut" | "subtract" | "join" | "keep" | "intersect" => {
                let mut acc = (*m).clone();
                for v in a.pos.clone() {
                    let b = self.want_mesh(v, at, name)?;
                    acc = match name {
                        "cut" | "subtract" => {
                            let mut r = csg::subtract(&acc, &b);
                            r.pieces = cut_pieces(&acc, &b);
                            r
                        }
                        "join" => csg::union(&acc, &b),
                        _ => csg::intersect(&acc, &b),
                    };
                }
                out(acc)
            }
            "blend" | "melt" => {
                a.check_named(&["r", "detail"])?;
                let r = a.num_or(0, "r", 0.02)?;
                let cell = match a.get(1, "detail") { Some(Value::Num(x)) => Some(x), _ => None };
                out(self.blend(vec![m], Vec::new(), r, r * 0.5, cell, at)?)
            }
            "fillet" | "chamfer" | "bevel" => {
                let chamfer = name != "fillet";
                let what = if chamfer { ".chamfer" } else { ".fillet" };
                a.check_named(&["r", "size", "edges", "detail"])?;
                let r = a.num_or(0, if chamfer { "size" } else { "r" }, if chamfer { 0.001 } else { 0.003 })?;
                let r = if chamfer { a.num_or(0, "r", r)? } else { a.num_or(0, "size", r)? };
                if r <= 0.0 {
                    return err(at, format!("{what}: size must be greater than 0, e.g. {what}(2mm)"));
                }
                if m.pieces.is_empty() {
                    return err(at, format!("{what} works on basic shapes, their cuts (a - b) and gears; this shape was bent, swept, threaded or is text. Round single shapes with round: instead, e.g. box(1, 1, 1, round: 2mm)"));
                }
                // second value: edges (a name or list) or, as before, detail (a number)
                let second = a.get(1, "edges");
                let (picks, cell) = match second {
                    Some(Value::Num(x)) if a.named.iter().all(|(n, _)| n != "edges") => (None, Some(x)),
                    v => (edge_picks(v, at, what)?, match a.get(99, "detail") { Some(Value::Num(x)) => Some(x), _ => None }),
                };
                if chamfer || picks.as_ref().map(|p| !p.is_empty()).unwrap_or(false) {
                    return out(self.edge_treat(&m, r, picks.unwrap_or_default(), chamfer, cell, at)?);
                }
                let src = Mesh { pieces: m.pieces.iter().map(|p| round_piece(p, r)).collect(), ..Mesh::new() };
                let mut res = self.blend_tol(vec![Rc::new(src)], Vec::new(), r, r, cell, at, 0.05)?;
                // the rounded copy belongs to the same part and keeps its material
                let part = m.tris.first().map(|t| t.part).unwrap_or(0);
                for t in res.tris.iter_mut() {
                    t.part = part;
                    t.fine = (r * 0.02) as f32;
                }
                out(res)
            }
            "subdivide" | "subd" => {
                let n = a.num_or(0, "levels", 1.0)?.round().clamp(1.0, 4.0) as usize;
                let tris = m.tris.len() * 4usize.pow(n as u32);
                if tris > 400_000 {
                    return err(at, format!(".subdivide: {n} levels would make {tris} triangles; use fewer levels"));
                }
                out(crate::sweep::subdivide(&m, n))
            }
            "detail" => {
                a.check_named(&["level"])?;
                let d = match a.get(0, "level") {
                    Some(Value::Num(n)) if n > 0.0 => n.clamp(0.1, 20.0) as f32,
                    Some(Value::Sym(s)) | Some(Value::Str(s)) => match s.as_str() {
                        "low" => 0.5,
                        "medium" => 1.0,
                        "high" => 2.0,
                        "full" | "all" => f32::INFINITY,
                        _ => return err(at, ".detail: use low, medium, high, full or a number (2 = twice as fine as the rest)"),
                    },
                    _ => return err(at, ".detail: use low, medium, high, full or a number (2 = twice as fine as the rest)"),
                };
                let mut r = (*m).clone();
                // like .mat, what a shape inside already says stays
                r.tris.iter_mut().filter(|t| t.detail == 0.0).for_each(|t| t.detail = d);
                out(r)
            }
            "hinge" | "slide" | "spin" => {
                let j = crate::motion::parse(name, &mut a, &m)?;
                out(self.joint(&m, j))
            }
            "ground" => {
                let (lo, _) = m.bounds();
                out(m.transformed(&M4::translate(v3(0.0, -lo.y, 0.0))))
            }
            "center" => {
                let (lo, hi) = m.bounds();
                out(m.transformed(&M4::translate(-(lo + hi) * 0.5)))
            }
            "animate" | "animation" | "anim" | "joint" | "pivot" | "open" | "turn" | "axis" => err(at, format!("unknown method '.{name}'. Moving parts: .hinge(left, to: -110) turns (doors, lids), .slide(0, 0, 0.3) pulls out (drawers), .spin(x) goes round (wheels, fans)")),
            _ => err(at, format!("unknown method '.{name}'.{}", suggest(name, METHOD_NAMES))),
        }
    }
}

pub fn run(src: &str) -> Result<Scene, Error> {
    let toks = lex(src)?;
    let mut p = Parser { toks, i: 0 };
    let prog = p.program()?;
    let mut cx = Ctx { vars: HashMap::new(), materials: Vec::new(), texsize: 512, quality: 85, name: "model".into(), dirt: 0.6, tangents: false, web: false, meshopt: true, cull: true, lods: 0, phone: false, ktx2: false, merge: false, warnings: Vec::new(), parts: vec![String::new()], split: true, compact: 2.0, funcs: HashMap::new(), depth: 0, joint_count: 0 };
    let mut nodes: Vec<(String, Mesh)> = Vec::new();
    let mut last_mesh: Option<String> = None;
    for (st, pos) in prog {
        match st {
            Stmt::Assign(name, e) => {
                if ["export", "set", "pi", "for", "in"].contains(&name.as_str()) {
                    return err(pos, format!("'{name}' is reserved"));
                }
                let v = cx.eval(&e)?;
                if let Value::Sym(s) = &v {
                    let names: Vec<&str> = cx.vars.keys().map(|k| k.as_str()).collect();
                    return err(e.pos, format!("unknown name '{s}'.{}", suggest(s, &names)));
                }
                if let Value::Mat(i) = v {
                    cx.materials[i].name = name.clone();
                }
                let v = match v {
                    Value::Mesh(m) => {
                        last_mesh = Some(name.clone());
                        Value::Mesh(cx.name_parts(m, &name))
                    }
                    v => v,
                };
                cx.vars.insert(name, v);
            }
            Stmt::Def(name, params, body) => {
                if BUILTINS.contains(&name.as_str()) || crate::material::PRESETS.iter().any(|(p, _)| *p == name) {
                    return err(pos, format!("'{name}' is a built-in name; give your shape another name, e.g. my_{name}"));
                }
                cx.funcs.insert(name, Rc::new(FuncDef { params, body }));
            }
            Stmt::Set(name, e) => {
                let v = cx.eval(&e)?;
                match (name.as_str(), v) {
                    ("texsize" | "texture", Value::Num(n)) => {
                        let n = n as usize;
                        if ![64, 128, 256, 512, 1024, 2048].contains(&n) {
                            return err(pos, "texsize must be 64, 128, 256, 512, 1024 or 2048");
                        }
                        cx.texsize = n;
                    }
                    ("name", Value::Str(s)) | ("name", Value::Sym(s)) => cx.name = s,
                    ("dirt", Value::Num(n)) => cx.dirt = n.clamp(0.0, 1.0),
                    ("tangents", Value::Num(n)) => cx.tangents = n > 0.0,
                    ("tangents", Value::Sym(s)) | ("tangents", Value::Str(s)) => cx.tangents = matches!(s.as_str(), "on" | "yes" | "true"),
                    ("profile", Value::Sym(s)) | ("profile", Value::Str(s)) => match s.as_str() {
                        "web" => cx.web = true,
                        "phone" | "mobile" => cx.phone = true,
                        "full" | "godot" => (cx.web, cx.phone) = (false, false),
                        _ => return err(pos, "profile must be web, phone or full"),
                    },
                    ("lod", Value::Num(n)) | ("lods", Value::Num(n)) => cx.lods = (n.max(0.0) as usize).min(3),
                    ("merge", Value::Num(n)) => cx.merge = n > 0.0,
                    ("merge", Value::Sym(s)) | ("merge", Value::Str(s)) => cx.merge = matches!(s.as_str(), "on" | "yes" | "true"),
                    ("parts", Value::Num(n)) => cx.split = n > 0.0,
                    ("parts", Value::Sym(s)) | ("parts", Value::Str(s)) => cx.split = matches!(s.as_str(), "on" | "yes" | "true" | "split"),
                    ("compact", Value::Num(n)) => cx.compact = n.clamp(0.0, 4.0),
                    ("compact", Value::Sym(s)) | ("compact", Value::Str(s)) => {
                        cx.compact = match s.as_str() {
                            "off" | "no" | "false" => 0.0,
                            "low" | "light" => 1.0,
                            "on" | "yes" | "true" | "medium" => 2.0,
                            "high" | "strong" => 3.0,
                            _ => return err(pos, "compact must be off, low, medium or high"),
                        }
                    }
                    ("textures", Value::Sym(s)) | ("textures", Value::Str(s)) => match s.as_str() {
                        "ktx2" => cx.ktx2 = true,
                        "jpeg" | "jpg" => cx.ktx2 = false,
                        _ => return err(pos, "textures must be jpeg or ktx2"),
                    },
                    ("cull", Value::Num(n)) => cx.cull = n > 0.0,
                    ("cull", Value::Sym(s)) | ("cull", Value::Str(s)) => cx.cull = matches!(s.as_str(), "on" | "yes" | "true"),
                    ("meshopt", Value::Num(n)) => cx.meshopt = n > 0.0,
                    ("meshopt", Value::Sym(s)) | ("meshopt", Value::Str(s)) => cx.meshopt = matches!(s.as_str(), "on" | "yes" | "true"),
                    ("quality", Value::Sym(s)) | ("quality", Value::Str(s)) => match s.as_str() {
                        "low" => {
                            cx.texsize = 256;
                            cx.quality = 78;
                        }
                        "medium" => {
                            cx.texsize = 512;
                            cx.quality = 85;
                        }
                        "high" => {
                            cx.texsize = 1024;
                            cx.quality = 92;
                        }
                        "lossless" => {
                            cx.quality = 0;
                        }
                        _ => return err(pos, "quality must be low, medium, high or lossless"),
                    },
                    (n, _) => return err(pos, format!("unknown setting '{n}' (settings: quality, texsize, name, dirt, tangents, profile, meshopt, cull, lod, merge, parts, compact, textures)")),
                }
            }
            Stmt::Export(items) => {
                for (name, e) in items {
                    let v = cx.eval(&e)?;
                    let m = cx.want_mesh(v, e.pos, "export")?;
                    let m = cx.name_parts(m, &name);
                    if m.tris.is_empty() {
                        cx.warnings.push(format!("line {}: '{name}' is empty (a cut may have removed everything)", e.pos.0));
                    }
                    // the same moving shape exported twice: two moving parts
                    let known = |j: &crate::motion::Joint| nodes.iter().any(|(_, n): &(String, Mesh)| n.joints.iter().any(|k| k.id == j.id));
                    let m = if m.joints.iter().any(known) { cx.copy_parts((*m).clone()) } else { (*m).clone() };
                    nodes.push((name, m));
                }
            }
        }
    }
    if nodes.is_empty() {
        match last_mesh {
            Some(n) => {
                if let Some(Value::Mesh(m)) = cx.vars.get(&n) {
                    cx.warnings.push(format!("no `export` line; exporting the last shape '{n}'"));
                    nodes.push((n.clone(), (**m).clone()));
                }
            }
            None => return err((1, 1), "nothing to export: define a shape and add `export name`"),
        }
    }
    for (n, m) in &nodes {
        if m.tris.iter().any(|t| t.mat.is_none()) {
            cx.warnings.push(format!("'{n}' has parts without a material (they export as plain grey); use .mat(...)"));
        }
    }
    let joints = nodes.iter().flat_map(|(_, m)| m.joints.iter().cloned()).collect();
    Ok(Scene { name: cx.name, nodes, joints, materials: cx.materials, texsize: cx.texsize, quality: cx.quality, dirt: cx.dirt, tangents: cx.tangents, web: cx.web, meshopt: cx.meshopt, cull: cx.cull, lods: cx.lods, phone: cx.phone, ktx2: cx.ktx2, flat: 0, merge: cx.merge, warnings: cx.warnings, part_names: cx.parts, split: cx.split, compact: cx.compact, instances: Vec::new() })
}
