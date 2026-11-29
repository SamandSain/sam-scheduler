//! The Project Checker's evaluator: runs the standard check definitions (the SELECT statements in project_checker_compat.tsv) over a
//! project's XER view. It supports the subset of SQL the 271 checks use: comma and (left outer) joins, WHERE with AND / OR / NOT,
//! comparisons, arithmetic, IS [NOT] NULL, [NOT] IN (list or subquery), [NOT] EXISTS, scalar subqueries, CASE, upper,
//! count / sum / min / max, GROUP BY and HAVING. Empty XER values are SQL nulls; a table or column the XER view does not
//! carry reads as no rows / null. A statement outside that subset is "not evaluated" (None), never reported as OK.
use sam_exchange::{Table, XerDocument};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;

type Val = Option<String>;
type Row<'a> = Option<&'a Vec<String>>;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    Num(String),
    Str(String),
    Sym(String),
}

fn tokenize(sql: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = sql.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '\'' {
            let mut s = String::new();
            i += 1;
            loop {
                if i >= c.len() {
                    return Err("unterminated string".into());
                }
                if c[i] == '\'' {
                    if i + 1 < c.len() && c[i + 1] == '\'' {
                        s.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                s.push(c[i]);
                i += 1;
            }
            out.push(Tok::Str(s));
        } else if ch.is_ascii_digit() {
            let start = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Num(c[start..i].iter().collect()));
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.' || c[i] == '$') {
                i += 1;
            }
            out.push(Tok::Word(c[start..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if matches!(two.as_str(), "<>" | "!=" | ">=" | "<=") {
                out.push(Tok::Sym(two));
                i += 2;
            } else if "=<>+-*/(),".contains(ch) {
                out.push(Tok::Sym(ch.to_string()));
                i += 1;
            } else {
                return Err(format!("unexpected character {ch}"));
            }
        }
    }
    Ok(out)
}

#[derive(Debug)]
enum Expr {
    Null,
    Str(String),
    Num(f64),
    Col(Option<String>, String),
    Cmp(Box<Expr>, String, Box<Expr>),
    Arith(Box<Expr>, char, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    IsNull(Box<Expr>, bool),
    InList(Box<Expr>, Vec<Expr>, bool),
    InSelect(Box<Expr>, Box<Select>, bool),
    Exists(Box<Select>),
    Scalar(Box<Select>),
    Func(String, Option<Box<Expr>>),
    Case(Vec<(Expr, Expr)>, Option<Box<Expr>>),
}

#[derive(Debug)]
struct TableRef {
    table: String,
    alias: String,
    on: Option<Expr>,
    left: bool,
}

#[derive(Debug)]
struct Select {
    items: Vec<(Expr, String)>,
    from: Vec<TableRef>,
    where_: Option<Expr>,
    group: Vec<Expr>,
    having: Option<Expr>,
}

const KEYWORDS: [&str; 15] = ["from", "where", "group", "having", "order", "and", "or", "not", "is", "in", "join", "left", "inner", "outer", "on"];

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn kw(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Tok::Word(w)) if w.eq_ignore_ascii_case(word))
    }
    fn sym(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Sym(x)) if x == s)
    }
    fn eat_kw(&mut self, word: &str) -> bool {
        if self.kw(word) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn eat_sym(&mut self, s: &str) -> bool {
        if self.sym(s) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn need_kw(&mut self, word: &str) -> Result<(), String> {
        if self.eat_kw(word) { Ok(()) } else { Err(format!("expected {word}")) }
    }
    fn need_sym(&mut self, s: &str) -> Result<(), String> {
        if self.eat_sym(s) { Ok(()) } else { Err(format!("expected {s}")) }
    }
    fn word(&mut self) -> Result<String, String> {
        match self.toks.get(self.at).cloned() {
            Some(Tok::Word(w)) => {
                self.at += 1;
                Ok(w)
            }
            _ => Err("expected a name".into()),
        }
    }
    /// A bare word that is not a keyword (a table or column alias).
    fn alias(&mut self) -> Option<String> {
        if let Some(Tok::Word(w)) = self.peek() {
            if !KEYWORDS.iter().any(|k| w.eq_ignore_ascii_case(k)) && !w.eq_ignore_ascii_case("select") {
                let w = w.clone();
                self.at += 1;
                return Some(w);
            }
        }
        None
    }

    fn select(&mut self) -> Result<Select, String> {
        self.need_kw("select")?;
        let mut items = Vec::new();
        if self.eat_sym("*") {
            // select *: no columns
        } else {
            loop {
                let e = self.expr()?;
                let header = match self.alias() {
                    Some(a) => a,
                    None => match &e {
                        Expr::Col(_, c) => c.to_uppercase(),
                        Expr::Func(f, _) => f.to_lowercase(),
                        _ => String::new(),
                    },
                };
                items.push((e, header));
                if !self.eat_sym(",") {
                    break;
                }
            }
        }
        self.need_kw("from")?;
        let mut from = Vec::new();
        let table = self.word()?;
        let alias = self.alias().unwrap_or_else(|| table.clone());
        from.push(TableRef { table: table.to_lowercase(), alias: alias.to_lowercase(), on: None, left: false });
        loop {
            let mut left = false;
            let mut on = None;
            if self.eat_sym(",") {
                // a plain table in the list
            } else if self.eat_kw("left") {
                left = true;
                self.eat_kw("outer");
                self.need_kw("join")?;
            } else if self.eat_kw("inner") {
                self.need_kw("join")?;
            } else if !self.eat_kw("join") {
                break;
            }
            let table = self.word()?;
            let alias = self.alias().unwrap_or_else(|| table.clone());
            if self.eat_kw("on") {
                on = Some(self.expr()?);
            }
            from.push(TableRef { table: table.to_lowercase(), alias: alias.to_lowercase(), on, left });
        }
        self.finish(items, from)
    }

    fn finish(&mut self, items: Vec<(Expr, String)>, from: Vec<TableRef>) -> Result<Select, String> {
        let where_ = if self.eat_kw("where") { Some(self.expr()?) } else { None };
        let mut group = Vec::new();
        if self.eat_kw("group") {
            self.need_kw("by")?;
            loop {
                group.push(self.expr()?);
                if !self.eat_sym(",") {
                    break;
                }
            }
        }
        let having = if self.eat_kw("having") { Some(self.expr()?) } else { None };
        Ok(Select { items, from, where_, group, having })
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut left = self.and()?;
        while self.eat_kw("or") {
            let right = self.and()?;
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn and(&mut self) -> Result<Expr, String> {
        let mut left = self.not()?;
        while self.eat_kw("and") {
            let right = self.not()?;
            left = Expr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn not(&mut self) -> Result<Expr, String> {
        if self.kw("not") {
            self.at += 1;
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.predicate()
    }
    fn predicate(&mut self) -> Result<Expr, String> {
        let left = self.additive()?;
        if let Some(Tok::Sym(s)) = self.peek().cloned() {
            if matches!(s.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=") {
                self.at += 1;
                let right = self.additive()?;
                return Ok(Expr::Cmp(Box::new(left), s, Box::new(right)));
            }
        }
        if self.eat_kw("is") {
            let negate = self.eat_kw("not");
            self.need_kw("null")?;
            return Ok(Expr::IsNull(Box::new(left), negate));
        }
        let negate = self.kw("not");
        let save = self.at;
        if negate {
            self.at += 1;
        }
        if self.eat_kw("in") {
            self.need_sym("(")?;
            if self.kw("select") {
                let s = self.select()?;
                self.need_sym(")")?;
                return Ok(Expr::InSelect(Box::new(left), Box::new(s), negate));
            }
            let mut list = Vec::new();
            loop {
                list.push(self.additive()?);
                if !self.eat_sym(",") {
                    break;
                }
            }
            self.need_sym(")")?;
            return Ok(Expr::InList(Box::new(left), list, negate));
        }
        self.at = save;
        Ok(left)
    }
    fn additive(&mut self) -> Result<Expr, String> {
        let mut left = self.term()?;
        loop {
            let op = if self.sym("+") {
                '+'
            } else if self.sym("-") {
                '-'
            } else {
                break;
            };
            self.at += 1;
            let right = self.term()?;
            left = Expr::Arith(Box::new(left), op, Box::new(right));
        }
        Ok(left)
    }
    fn term(&mut self) -> Result<Expr, String> {
        let mut left = self.primary()?;
        loop {
            let op = if self.sym("*") {
                '*'
            } else if self.sym("/") {
                '/'
            } else {
                break;
            };
            self.at += 1;
            let right = self.primary()?;
            left = Expr::Arith(Box::new(left), op, Box::new(right));
        }
        Ok(left)
    }
    fn primary(&mut self) -> Result<Expr, String> {
        match self.toks.get(self.at).cloned() {
            Some(Tok::Str(s)) => {
                self.at += 1;
                Ok(Expr::Str(s))
            }
            Some(Tok::Num(n)) => {
                self.at += 1;
                n.parse::<f64>().map(Expr::Num).map_err(|_| "bad number".to_owned())
            }
            Some(Tok::Sym(s)) if s == "-" => {
                self.at += 1;
                let e = self.primary()?;
                Ok(Expr::Arith(Box::new(Expr::Num(0.0)), '-', Box::new(e)))
            }
            Some(Tok::Sym(s)) if s == "(" => {
                self.at += 1;
                if self.kw("select") {
                    let s = self.select()?;
                    self.need_sym(")")?;
                    return Ok(Expr::Scalar(Box::new(s)));
                }
                let e = self.expr()?;
                self.need_sym(")")?;
                Ok(e)
            }
            Some(Tok::Word(w)) => {
                let lw = w.to_lowercase();
                self.at += 1;
                match lw.as_str() {
                    "null" => Ok(Expr::Null),
                    "exists" => {
                        self.need_sym("(")?;
                        let s = self.select()?;
                        self.need_sym(")")?;
                        Ok(Expr::Exists(Box::new(s)))
                    }
                    "case" => {
                        let mut arms = Vec::new();
                        let mut other = None;
                        loop {
                            if self.eat_kw("when") {
                                let cond = self.expr()?;
                                self.need_kw("then")?;
                                let value = self.expr()?;
                                arms.push((cond, value));
                            } else if self.eat_kw("else") {
                                other = Some(Box::new(self.expr()?));
                            } else {
                                self.need_kw("end")?;
                                break;
                            }
                        }
                        Ok(Expr::Case(arms, other))
                    }
                    _ if self.sym("(") => {
                        self.at += 1;
                        let arg = if self.eat_sym("*") { None } else { Some(Box::new(self.expr()?)) };
                        self.need_sym(")")?;
                        Ok(Expr::Func(lw, arg))
                    }
                    _ => match lw.rsplit_once('.') {
                        Some((q, c)) => Ok(Expr::Col(Some(q.to_owned()), c.to_owned())),
                        None => Ok(Expr::Col(None, lw)),
                    },
                }
            }
            _ => Err("unexpected end of statement".into()),
        }
    }
}

struct Bind<'a> {
    alias: String,
    name: String,
    table: Option<&'a Table>,
    row: Row<'a>,
}

#[derive(Clone)]
struct Frame<'a> {
    base: usize,
    combos: Vec<Vec<Row<'a>>>,
}

struct Ctx<'a> {
    doc: &'a XerDocument,
    index: RefCell<HashMap<(String, String), HashMap<String, Vec<usize>>>>,
    groups: RefCell<Vec<Frame<'a>>>,
}

fn number(s: &str) -> Option<f64> {
    let first = s.trim().chars().next()?;
    if !(first.is_ascii_digit() || first == '-' || first == '.') {
        return None;
    }
    s.trim().parse::<f64>().ok()
}

fn order(a: &str, b: &str) -> Ordering {
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        _ => a.cmp(b),
    }
}

fn compare(a: &Val, op: &str, b: &Val) -> Option<bool> {
    let (a, b) = (a.as_ref()?, b.as_ref()?);
    let o = order(a, b);
    Some(match op {
        "=" => o == Ordering::Equal,
        "<>" | "!=" => o != Ordering::Equal,
        "<" => o == Ordering::Less,
        ">" => o == Ordering::Greater,
        "<=" => o != Ordering::Greater,
        _ => o != Ordering::Less,
    })
}

fn show(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

fn truth(v: Option<bool>) -> Val {
    v.map(|b| if b { "1".to_owned() } else { "0".to_owned() })
}

fn is_aggregate(e: &Expr) -> bool {
    match e {
        Expr::Func(f, _) => matches!(f.as_str(), "count" | "sum" | "min" | "max"),
        Expr::Cmp(a, _, b) | Expr::Arith(a, _, b) | Expr::And(a, b) | Expr::Or(a, b) => is_aggregate(a) || is_aggregate(b),
        Expr::Not(a) | Expr::IsNull(a, _) => is_aggregate(a),
        Expr::Case(arms, other) => arms.iter().any(|(c, v)| is_aggregate(c) || is_aggregate(v)) || other.as_ref().is_some_and(|o| is_aggregate(o)),
        _ => false,
    }
}

/// Every expression under `e`, including those inside subqueries.
fn walk<'e>(e: &'e Expr, f: &mut dyn FnMut(&'e Expr)) {
    f(e);
    match e {
        Expr::Cmp(a, _, b) | Expr::Arith(a, _, b) | Expr::And(a, b) | Expr::Or(a, b) => {
            walk(a, f);
            walk(b, f);
        }
        Expr::Not(a) | Expr::IsNull(a, _) => walk(a, f),
        Expr::InList(a, list, _) => {
            walk(a, f);
            for x in list {
                walk(x, f);
            }
        }
        Expr::InSelect(a, s, _) => {
            walk(a, f);
            walk_select(s, f);
        }
        Expr::Exists(s) | Expr::Scalar(s) => walk_select(s, f),
        Expr::Func(_, Some(a)) => walk(a, f),
        Expr::Case(arms, other) => {
            for (c, v) in arms {
                walk(c, f);
                walk(v, f);
            }
            if let Some(o) = other {
                walk(o, f);
            }
        }
        _ => {}
    }
}
fn walk_select<'e>(s: &'e Select, f: &mut dyn FnMut(&'e Expr)) {
    for (e, _) in &s.items {
        walk(e, f);
    }
    for r in &s.from {
        if let Some(on) = &r.on {
            walk(on, f);
        }
    }
    if let Some(w) = &s.where_ {
        walk(w, f);
    }
    for g in &s.group {
        walk(g, f);
    }
    if let Some(h) = &s.having {
        walk(h, f);
    }
}
fn conjuncts<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    if let Expr::And(a, b) = e {
        conjuncts(a, out);
        conjuncts(b, out);
    } else {
        out.push(e);
    }
}

impl<'a> Ctx<'a> {
    fn table(&self, name: &str) -> Option<&'a Table> {
        self.doc.table(&name.to_uppercase()).ok()
    }

    fn col(&self, q: &Option<String>, c: &str, env: &[Bind<'a>]) -> Val {
        for b in env.iter().rev() {
            if let Some(q) = q {
                if b.alias != *q && b.name != *q {
                    continue;
                }
            }
            let Some(t) = b.table else { continue };
            match t.fields.iter().position(|f| f.eq_ignore_ascii_case(c)) {
                Some(i) => return b.row.and_then(|r| r.get(i)).filter(|s| !s.is_empty()).cloned(),
                None if q.is_some() => return None,
                None => {}
            }
        }
        None
    }

    fn eval(&self, e: &Expr, env: &mut Vec<Bind<'a>>) -> Val {
        match e {
            Expr::Null => None,
            Expr::Str(s) => Some(s.clone()),
            Expr::Num(n) => Some(show(*n)),
            Expr::Col(q, c) => self.col(q, c, env),
            Expr::Arith(a, op, b) => {
                let x = number(&self.eval(a, env)?)?;
                let y = number(&self.eval(b, env)?)?;
                Some(show(match op {
                    '+' => x + y,
                    '-' => x - y,
                    '*' => x * y,
                    _ => {
                        if y == 0.0 {
                            return None;
                        }
                        x / y
                    }
                }))
            }
            Expr::Case(arms, other) => {
                for (cond, value) in arms {
                    if self.truth(cond, env) == Some(true) {
                        return self.eval(value, env);
                    }
                }
                match other {
                    Some(o) => self.eval(o, env),
                    None => None,
                }
            }
            Expr::Scalar(s) => self.run(s, env).into_iter().next().and_then(|r| r.into_iter().next()).flatten(),
            Expr::Func(f, arg) => match f.as_str() {
                "upper" => arg.as_ref().and_then(|a| self.eval(a, env)).map(|s| s.to_uppercase()),
                "count" | "sum" | "min" | "max" => self.aggregate(f, arg.as_deref(), env),
                _ => None,
            },
            _ => truth(self.truth(e, env)),
        }
    }

    fn aggregate(&self, f: &str, arg: Option<&Expr>, env: &mut Vec<Bind<'a>>) -> Val {
        let frame = self.groups.borrow().last().cloned()?;
        let mut values: Vec<String> = Vec::new();
        let mut rows = 0usize;
        for combo in &frame.combos {
            for (i, row) in combo.iter().enumerate() {
                env[frame.base + i].row = *row;
            }
            rows += 1;
            if let Some(a) = arg {
                if let Some(v) = self.eval(a, env) {
                    values.push(v);
                }
            }
        }
        if let Some(first) = frame.combos.first() {
            for (i, row) in first.iter().enumerate() {
                env[frame.base + i].row = *row;
            }
        }
        match f {
            "count" => {
                let n = if arg.is_none() { rows } else { values.len() };
                Some(n.to_string())
            }
            "sum" => {
                let nums: Vec<f64> = values.iter().filter_map(|v| number(v)).collect();
                if nums.is_empty() { None } else { Some(show(nums.iter().sum())) }
            }
            "min" => values.into_iter().min_by(|a, b| order(a, b)),
            _ => values.into_iter().max_by(|a, b| order(a, b)),
        }
    }

    fn truth(&self, e: &Expr, env: &mut Vec<Bind<'a>>) -> Option<bool> {
        match e {
            Expr::And(a, b) => match self.truth(a, env) {
                Some(false) => Some(false),
                x => match (x, self.truth(b, env)) {
                    (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                },
            },
            Expr::Or(a, b) => match self.truth(a, env) {
                Some(true) => Some(true),
                x => match (x, self.truth(b, env)) {
                    (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                },
            },
            Expr::Not(a) => self.truth(a, env).map(|b| !b),
            Expr::Cmp(a, op, b) => {
                let x = self.eval(a, env);
                let y = self.eval(b, env);
                compare(&x, op, &y)
            }
            Expr::IsNull(a, negate) => Some(self.eval(a, env).is_none() != *negate),
            Expr::InList(a, list, negate) => {
                let x = self.eval(a, env);
                let mut candidates = Vec::new();
                for l in list {
                    candidates.push(self.eval(l, env));
                }
                Self::membership(&x, &candidates, *negate)
            }
            Expr::InSelect(a, s, negate) => {
                let x = self.eval(a, env);
                let candidates: Vec<Val> = self.run(s, env).into_iter().map(|r| r.into_iter().next().flatten()).collect();
                Self::membership(&x, &candidates, *negate)
            }
            Expr::Exists(s) => Some(!self.run(s, env).is_empty()),
            Expr::Str(_) | Expr::Num(_) | Expr::Col(..) | Expr::Null | Expr::Arith(..) | Expr::Scalar(_) | Expr::Func(..) | Expr::Case(..) => {
                self.eval(e, env).map(|v| v != "0" && !v.is_empty())
            }
        }
    }

    fn membership(x: &Val, candidates: &[Val], negate: bool) -> Option<bool> {
        let x = x.as_ref()?;
        let mut unknown = false;
        for c in candidates {
            match c {
                Some(c) if order(x, c) == Ordering::Equal => return Some(!negate),
                Some(_) => {}
                None => unknown = true,
            }
        }
        if unknown { None } else { Some(negate) }
    }

    /// The highest FROM position the expression reads (None when it reads only outer rows).
    fn level(&self, e: &Expr, sel: &Select, tables: &[Option<&'a Table>]) -> Option<usize> {
        let mut top: Option<usize> = None;
        walk(e, &mut |x| {
            if let Expr::Col(q, c) = x {
                let at = match q {
                    Some(q) => sel.from.iter().position(|r| r.alias == *q || r.table == *q),
                    None => tables.iter().position(|t| t.is_some_and(|t| t.fields.iter().any(|f| f.eq_ignore_ascii_case(c)))),
                };
                if let Some(at) = at {
                    top = Some(top.map_or(at, |t| t.max(at)));
                }
            }
        });
        top
    }

    /// An equality `this.col = <something bound earlier>` that can find the rows of FROM position `at` by index.
    fn lookup<'e>(&self, conj: &[(usize, &'e Expr)], sel: &Select, tables: &[Option<&'a Table>], at: usize) -> Option<(String, &'e Expr)> {
        for (_, e) in conj {
            let Expr::Cmp(a, op, b) = e else { continue };
            if op != "=" {
                continue;
            }
            for (mine, other) in [(a, b), (b, a)] {
                let Expr::Col(q, c) = &**mine else { continue };
                let belongs = match q {
                    Some(q) => sel.from[at].alias == *q || sel.from[at].table == *q,
                    None => tables[at].is_some_and(|t| t.fields.iter().any(|f| f.eq_ignore_ascii_case(c))) && !tables[..at].iter().any(|t| t.is_some_and(|t| t.fields.iter().any(|f| f.eq_ignore_ascii_case(c)))),
                };
                if belongs && tables[at].is_some_and(|t| t.fields.iter().any(|f| f.eq_ignore_ascii_case(c))) && self.level(other, sel, tables).map_or(true, |l| l < at) {
                    // the other side must not read this table
                    let mut reads_me = false;
                    walk(other, &mut |x| {
                        if let Expr::Col(Some(oq), _) = x {
                            if *oq == sel.from[at].alias || *oq == sel.from[at].table {
                                reads_me = true;
                            }
                        }
                    });
                    if !reads_me {
                        return Some((c.clone(), &**other));
                    }
                }
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn enumerate(&self, sel: &Select, conj: &[(usize, &Expr)], tables: &[Option<&'a Table>], at: usize, base: usize, env: &mut Vec<Bind<'a>>, out: &mut Vec<Vec<Row<'a>>>) {
        if at == sel.from.len() {
            out.push((0..sel.from.len()).map(|i| env[base + i].row).collect());
            return;
        }
        let mut candidates: Vec<&'a Vec<String>> = Vec::new();
        if let Some(t) = tables[at] {
            match self.lookup(conj, sel, tables, at) {
                Some((col, other)) => {
                    let key = self.eval(other, env);
                    if let (Some(key), Some(ci)) = (key, t.fields.iter().position(|f| f.eq_ignore_ascii_case(&col))) {
                        let name = (sel.from[at].table.clone(), col.clone());
                        let mut index = self.index.borrow_mut();
                        let map = index.entry(name).or_insert_with(|| {
                            let mut m: HashMap<String, Vec<usize>> = HashMap::new();
                            for (n, r) in t.rows.iter().enumerate() {
                                if let Some(v) = r.get(ci).filter(|v| !v.is_empty()) {
                                    m.entry(v.clone()).or_default().push(n);
                                    // numeric spellings of one number meet in one bucket
                                    if let Some(x) = number(v) {
                                        let canon = show(x);
                                        if canon != *v {
                                            m.entry(canon).or_default().push(n);
                                        }
                                    }
                                }
                            }
                            m
                        });
                        let canon = number(&key).map(show).unwrap_or_else(|| key.clone());
                        if let Some(list) = map.get(&canon).or_else(|| map.get(&key)) {
                            candidates = list.iter().map(|n| &t.rows[*n]).collect();
                        }
                    }
                }
                None => candidates = t.rows.iter().collect(),
            }
        }
        let mut matched = false;
        for row in candidates {
            env[base + at].row = Some(row);
            if self.ready(conj, at, env, true) {
                matched = true;
                if self.ready(conj, at, env, false) {
                    self.enumerate(sel, conj, tables, at + 1, base, env, out);
                }
            }
        }
        if !matched && sel.from[at].left {
            env[base + at].row = None;
            if self.ready(conj, at, env, false) {
                self.enumerate(sel, conj, tables, at + 1, base, env, out);
            }
        }
        env[base + at].row = None;
    }

    /// The conjuncts that become decidable at FROM position `at` (join conditions when `on_only`, the rest otherwise).
    fn ready(&self, conj: &[(usize, &Expr)], at: usize, env: &mut Vec<Bind<'a>>, on_only: bool) -> bool {
        // conjuncts of join conditions carry the level in the high bits
        for (tag, e) in conj {
            let (level, is_on) = (tag & 0xffff, tag & 0x10000 != 0);
            if level == at && is_on == on_only && self.truth(e, env) != Some(true) {
                return false;
            }
        }
        true
    }

    fn run(&self, sel: &Select, env: &mut Vec<Bind<'a>>) -> Vec<Vec<Val>> {
        let base = env.len();
        let tables: Vec<Option<&'a Table>> = sel.from.iter().map(|r| self.table(&r.table)).collect();
        for (r, t) in sel.from.iter().zip(&tables) {
            env.push(Bind { alias: r.alias.clone(), name: r.table.clone(), table: *t, row: None });
        }
        let mut conj: Vec<(usize, &Expr)> = Vec::new();
        for (i, r) in sel.from.iter().enumerate() {
            if let Some(on) = &r.on {
                let mut parts = Vec::new();
                conjuncts(on, &mut parts);
                for p in parts {
                    conj.push((i | 0x10000, p));
                }
            }
        }
        if let Some(w) = &sel.where_ {
            let mut parts = Vec::new();
            conjuncts(w, &mut parts);
            for p in parts {
                conj.push((self.level(p, sel, &tables).unwrap_or(0), p));
            }
        }
        // a join condition is decided at its own position
        let plain: Vec<(usize, &Expr)> = conj.iter().map(|(t, e)| (*t, *e)).collect();
        let mut combos: Vec<Vec<Row<'a>>> = Vec::new();
        self.enumerate_with(sel, &plain, &tables, base, env, &mut combos);

        let aggregate = !sel.group.is_empty() || sel.having.is_some() || sel.items.iter().any(|(e, _)| is_aggregate(e));
        let mut result: Vec<Vec<Val>> = Vec::new();
        if !aggregate {
            for combo in &combos {
                for (i, row) in combo.iter().enumerate() {
                    env[base + i].row = *row;
                }
                let row: Vec<Val> = sel.items.iter().map(|(e, _)| self.eval(e, env)).collect();
                result.push(row);
            }
        } else {
            let mut groups: Vec<(Vec<Val>, Vec<Vec<Row<'a>>>)> = Vec::new();
            for combo in combos {
                for (i, row) in combo.iter().enumerate() {
                    env[base + i].row = *row;
                }
                let key: Vec<Val> = sel.group.iter().map(|g| self.eval(g, env)).collect();
                match groups.iter_mut().find(|g| g.0 == key) {
                    Some(g) => g.1.push(combo),
                    None => groups.push((key, vec![combo])),
                }
            }
            if sel.group.is_empty() && groups.is_empty() {
                groups.push((Vec::new(), Vec::new()));
            }
            groups.sort_by(|a, b| {
                for (x, y) in a.0.iter().zip(&b.0) {
                    let o = match (x, y) {
                        (None, None) => Ordering::Equal,
                        (None, Some(_)) => Ordering::Less,
                        (Some(_), None) => Ordering::Greater,
                        (Some(x), Some(y)) => order(x, y),
                    };
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                Ordering::Equal
            });
            for (_, members) in groups {
                match members.first() {
                    Some(first) => {
                        for (i, row) in first.iter().enumerate() {
                            env[base + i].row = *row;
                        }
                    }
                    None => {
                        for i in 0..sel.from.len() {
                            env[base + i].row = None;
                        }
                    }
                }
                self.groups.borrow_mut().push(Frame { base, combos: members });
                let keep = match &sel.having {
                    Some(h) => self.truth(h, env) == Some(true),
                    None => true,
                };
                if keep {
                    let row: Vec<Val> = sel.items.iter().map(|(e, _)| self.eval(e, env)).collect();
                    result.push(row);
                }
                self.groups.borrow_mut().pop();
            }
        }
        env.truncate(base);
        result
    }

    fn enumerate_with(&self, sel: &Select, conj: &[(usize, &Expr)], tables: &[Option<&'a Table>], base: usize, env: &mut Vec<Bind<'a>>, out: &mut Vec<Vec<Row<'a>>>) {
        if sel.from.is_empty() {
            return;
        }
        self.enumerate(sel, conj, tables, 0, base, env, out);
    }
}

/// Run one check's statement (its `{IDS}` already replaced) over the project's XER view.
/// Returns the column names and the violation rows, or None when the statement is outside the supported subset.
pub fn run(sql: &str, doc: &XerDocument) -> Option<(Vec<String>, Vec<Vec<Option<String>>>)> {
    let toks = tokenize(sql).ok()?;
    let mut p = Parser { toks, at: 0 };
    let sel = p.select().ok()?;
    if p.at != p.toks.len() {
        return None;
    }
    let ctx = Ctx { doc, index: RefCell::new(HashMap::new()), groups: RefCell::new(Vec::new()) };
    let mut env: Vec<Bind> = Vec::new();
    let rows = ctx.run(&sel, &mut env);
    Some((sel.items.iter().map(|(_, h)| h.clone()).collect(), rows))
}
