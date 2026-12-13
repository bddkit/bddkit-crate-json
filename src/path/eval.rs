//! Walks a parsed path over a document. The walk carries a selection with a shape, because the
//! same bracket means different things on each: `[0]` after a filter picks from the matches,
//! after a key it indexes the array there.

use super::convert::brief;
use super::decimal::{Decimal, Grammar};
use super::parse::{Cond, Op, Plain, Rhs, Step};
use crate::{PathError, PathErrorKind};
use serde_json::Value;
use std::cmp::Ordering;

/// How many values the "found:" list of a zero-match message shows.
const FOUND_LIMIT: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// One node: after a key, an index, or a pick from matches.
    Single,
    /// The elements a filter kept.
    Matches,
    /// The fields taken from each node of a selection.
    Mapped,
    /// Nothing: a key or an index that is not there. `why` says where.
    Absent,
}

pub struct Sel<'a> {
    shape: Shape,
    pub nodes: Vec<&'a Value>,
    walked: String,
    /// For matches: the array the first filter ran on, and every condition applied since.
    base: String,
    conds: Vec<String>,
    /// Why there is nothing, when there is nothing.
    why: String,
}

pub enum Outcome<'a> {
    Nodes(Sel<'a>),
    Count(usize),
}

enum Val<'a> {
    Json(&'a Value),
    Count(usize),
}

pub fn walk<'a>(root: &'a Value, steps: &[Step]) -> Result<Outcome<'a>, PathError> {
    let mut sel = Sel::single(root);
    for step in steps {
        sel = match step {
            Step::Key(key) => sel.key(key),
            Step::Index(n) => sel.index(*n),
            Step::Filter(cond) => sel.filter(cond)?,
            Step::Count => return sel.count().map(Outcome::Count),
        };
    }
    Ok(Outcome::Nodes(sel))
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn plain_key(key: &str) -> bool {
    !key.is_empty()
        && !key.contains(['.', '[', ']', '\'', '=', '!', '<', '>', '#'])
        && key.trim() == key
}

/// The walked path without its `root.` prefix, for messages.
fn label(walked: &str) -> &str {
    walked.strip_prefix("root.").unwrap_or(walked)
}

impl<'a> Sel<'a> {
    fn single(node: &'a Value) -> Self {
        Self {
            shape: Shape::Single,
            nodes: vec![node],
            walked: "root".into(),
            base: String::new(),
            conds: Vec::new(),
            why: String::new(),
        }
    }

    fn with(shape: Shape, nodes: Vec<&'a Value>, walked: String) -> Self {
        Self {
            shape,
            nodes,
            walked,
            base: String::new(),
            conds: Vec::new(),
            why: String::new(),
        }
    }

    /// Fields taken from a selection keep the filter they came from, for the messages.
    fn mapped(
        nodes: Vec<&'a Value>,
        walked: String,
        why: String,
        base: String,
        conds: Vec<String>,
    ) -> Self {
        let mut sel = Self::with(Shape::Mapped, nodes, walked);
        sel.why = why;
        sel.base = base;
        sel.conds = conds;
        sel
    }

    fn absent(walked: String) -> Self {
        let mut sel = Self::with(Shape::Absent, Vec::new(), walked);
        sel.why = format!("path {} does not exist", sel.walked);
        sel
    }

    /// A selection of fields that holds one node is that node, as for `count` and a filter.
    /// Several nodes are ambiguous, and none is nothing.
    fn sole(mut self) -> Result<Self, PathError> {
        if self.shape != Shape::Mapped {
            return Ok(self);
        }
        match self.nodes.len() {
            0 => self.shape = Shape::Absent,
            1 => self.shape = Shape::Single,
            _ => return self.one().map(|_| self),
        }
        Ok(self)
    }

    fn key(self, key: &str) -> Self {
        let walked = if plain_key(key) {
            format!("{}.{key}", self.walked)
        } else {
            format!("{}['{key}']", self.walked)
        };
        match self.shape {
            Shape::Absent => self,
            Shape::Single => match self.nodes[0].get(key) {
                Some(node) => Self::with(Shape::Single, vec![node], walked),
                None => Self::absent(walked),
            },
            Shape::Matches | Shape::Mapped => {
                let nodes: Vec<&Value> = self.nodes.iter().filter_map(|n| n.get(key)).collect();
                let why = if self.nodes.is_empty() {
                    self.why
                } else {
                    format!("no element of {} has {key}", label(&self.walked))
                };
                Self::mapped(nodes, walked, why, self.base, self.conds)
            }
        }
    }

    fn index(self, n: i64) -> Self {
        let walked = format!("{}[{n}]", self.walked);
        let pick = |len: usize| -> Option<usize> {
            if n >= 0 {
                usize::try_from(n).ok().filter(|&i| i < len)
            } else {
                len.checked_sub(usize::try_from(n.unsigned_abs()).ok()?)
            }
        };
        match self.shape {
            Shape::Absent => self,
            Shape::Single => match self.nodes[0]
                .as_array()
                .and_then(|a| pick(a.len()).map(|i| &a[i]))
            {
                Some(node) => Self::with(Shape::Single, vec![node], walked),
                None => Self::absent(walked),
            },
            Shape::Matches => match pick(self.nodes.len()) {
                Some(i) => Self::with(Shape::Single, vec![self.nodes[i]], walked),
                None => {
                    let mut sel = Self::absent(walked);
                    sel.why = format!(
                        "{} has {} matches, none at index {n}",
                        label(&self.walked),
                        self.nodes.len()
                    );
                    sel
                }
            },
            Shape::Mapped => {
                let nodes = self
                    .nodes
                    .iter()
                    .filter_map(|node| node.as_array().and_then(|a| pick(a.len()).map(|i| &a[i])))
                    .collect();
                let why = if self.nodes.is_empty() {
                    self.why
                } else {
                    format!(
                        "no element of {} has an item at index {n}",
                        label(&self.walked)
                    )
                };
                Self::mapped(nodes, walked, why, self.base, self.conds)
            }
        }
    }

    fn filter(self, cond: &Cond) -> Result<Self, PathError> {
        let this = self.sole()?;
        let from_array;
        let (elements, base, conds): (Vec<&'a Value>, String, Vec<String>) = match this.shape {
            Shape::Absent => return Ok(this),
            Shape::Mapped => unreachable!("sole() leaves no Mapped selection"),
            Shape::Single => {
                let node = this.nodes[0];
                let Some(items) = node.as_array() else {
                    return Err(PathError::new(
                        PathErrorKind::Type,
                        format!(
                            "a filter needs an array, but {} is {} {}",
                            label(&this.walked),
                            article(type_name(node)),
                            type_name(node)
                        ),
                    ));
                };
                from_array = items;
                (
                    from_array.iter().collect(),
                    label(&this.walked).to_string(),
                    Vec::new(),
                )
            }
            Shape::Matches => (this.nodes.clone(), this.base.clone(), this.conds.clone()),
        };
        let scope = if conds.is_empty() {
            None
        } else {
            Some(label(&this.walked))
        };
        let mut kept = Vec::new();
        for (i, element) in elements.iter().enumerate() {
            if cond.matches(element, i, scope)? {
                kept.push(*element);
            }
        }
        let walked = format!("{}[{}]", this.walked, cond.src);
        let mut sel = Self::with(Shape::Matches, kept, walked);
        sel.base = base;
        sel.conds = conds;
        sel.conds.push(cond.src.clone());
        if sel.nodes.is_empty() {
            sel.why = cond.zero_message(label(&this.walked), &elements, scope);
        }
        Ok(sel)
    }

    fn count(self) -> Result<usize, PathError> {
        let this = self.sole()?;
        let fail = |kind, message: String| Err(PathError::new(kind, message));
        match this.shape {
            Shape::Single => match this.nodes[0].as_array() {
                Some(items) => Ok(items.len()),
                None => fail(
                    PathErrorKind::Type,
                    format!(
                        "# counts an array, but {} is {} {}",
                        label(&this.walked),
                        article(type_name(this.nodes[0])),
                        type_name(this.nodes[0])
                    ),
                ),
            },
            Shape::Matches => Ok(this.nodes.len()),
            Shape::Mapped => unreachable!("sole() leaves no Mapped selection"),
            Shape::Absent => fail(PathErrorKind::NotFound, this.why.clone()),
        }
    }

    /// The one node of the selection, or the error that says why there is not exactly one.
    pub fn one(&self) -> Result<&'a Value, PathError> {
        match self.nodes.as_slice() {
            [node] => Ok(node),
            [] => Err(PathError::new(PathErrorKind::NotFound, self.why.clone())),
            many => {
                // Several nodes come from a filter, which always leaves its conditions here.
                let message = format!(
                    "{} elements of {} match {}; narrow the filter or use an index",
                    many.len(),
                    self.base,
                    self.conds.join(" and ")
                );
                Err(PathError::new(PathErrorKind::Ambiguous, message))
            }
        }
    }
}

fn article(type_name: &str) -> &'static str {
    if type_name == "object" || type_name == "array" {
        "an"
    } else {
        "a"
    }
}

/// "element 2", or "element 2 of a[x=1]" when the index counts within a narrowed selection.
fn element_name(index: usize, scope: Option<&str>) -> String {
    match scope {
        Some(scope) => format!("element {index} of {scope}"),
        None => format!("element {index}"),
    }
}

impl Cond {
    /// Does the element match? An element where the operand is missing matches only `!=`.
    fn matches(
        &self,
        element: &Value,
        index: usize,
        scope: Option<&str>,
    ) -> Result<bool, PathError> {
        let at = |kind, message: String| {
            PathError::new(kind, format!("{}: {message}", element_name(index, scope)))
        };
        let Some(field) = self.operand_value(element, index, scope)? else {
            return Ok(self.op == Op::Ne);
        };
        let owned;
        let value: &Value = match field {
            Val::Json(v) => v,
            Val::Count(n) => {
                owned = Value::from(n);
                &owned
            }
        };
        let ordering = match &self.rhs {
            Rhs::Conv(func, conv) => {
                let field = func
                    .read_value(value)
                    .map_err(|m| at(PathErrorKind::Type, format!("{}: {m}", self.operand_src)))?;
                field.compare(conv).ok_or_else(|| {
                    at(
                        PathErrorKind::Type,
                        format!("{} cannot be compared with {}", self.operand_src, self.raw),
                    )
                })?
            }
            Rhs::Plain(plain) => match self.plain_order(value, plain) {
                Ok(Some(ordering)) => ordering,
                // Different types or a null: not equal, and not ordered.
                Ok(None) => return Ok(self.op == Op::Ne),
                Err(message) => return Err(at(PathErrorKind::Type, message)),
            },
        };
        Ok(match self.op {
            Op::Eq => ordering == Ordering::Equal,
            Op::Ne => ordering != Ordering::Equal,
            Op::Lt => ordering == Ordering::Less,
            Op::Le => ordering != Ordering::Greater,
            Op::Gt => ordering == Ordering::Greater,
            Op::Ge => ordering != Ordering::Less,
        })
    }

    /// How the field compares with the literal, `None` when they cannot be compared and are
    /// simply not equal (`=`) or not in the range (the ordering operators skip null).
    fn plain_order(&self, value: &Value, plain: &Plain) -> Result<Option<Ordering>, String> {
        let same = match (value, plain) {
            (Value::Number(n), Plain::Num(d)) => Decimal::parse(&n.to_string(), Grammar::Decimal)
                .ok()
                .map(|v| v.cmp(d)),
            (Value::String(s), Plain::Str(t)) => Some(s.as_str().cmp(t.as_str())),
            (Value::Bool(a), Plain::Bool(b)) => Some(a.cmp(b)),
            (Value::Null, Plain::Null) => Some(Ordering::Equal),
            _ => None,
        };
        if same.is_some() || !self.op.is_ordering() || value.is_null() {
            return Ok(same);
        }
        let side = match plain {
            Plain::Num(_) => "number",
            Plain::Str(_) => "string",
            Plain::Bool(_) => "boolean",
            Plain::Null => "null",
        };
        let hint = if matches!(
            (value, plain),
            (Value::String(_), Plain::Num(_)) | (Value::Number(_), Plain::Str(_))
        ) {
            format!("; use decimal({}) to compare as numbers", self.operand_src)
        } else {
            String::new()
        };
        Err(format!(
            "cannot order {} = {} ({}) against {} ({side}){hint}",
            self.operand_src,
            brief(value),
            type_name(value),
            self.raw
        ))
    }

    fn operand_value<'a>(
        &self,
        element: &'a Value,
        index: usize,
        scope: Option<&str>,
    ) -> Result<Option<Val<'a>>, PathError> {
        let name = || element_name(index, scope);
        match walk(element, &self.operand) {
            Ok(Outcome::Count(n)) => Ok(Some(Val::Count(n))),
            Ok(Outcome::Nodes(sel)) => match sel.nodes.as_slice() {
                [] => Ok(None),
                [node] => Ok(Some(Val::Json(node))),
                many => Err(PathError::new(
                    PathErrorKind::Ambiguous,
                    format!(
                        "{}: {} selects {} nodes; a condition needs one",
                        name(),
                        self.operand_src,
                        many.len()
                    ),
                )),
            },
            // `#` on a field the element does not have: the element has no value.
            Err(e) if e.kind() == PathErrorKind::NotFound => Ok(None),
            Err(e) => Err(PathError::new(e.kind(), format!("{}: {e}", name()))),
        }
    }

    fn zero_message(&self, array: &str, elements: &[&Value], scope: Option<&str>) -> String {
        let head = format!("no element of {array} has {}", self.src);
        if elements.is_empty() {
            return format!("{head} (the array is empty)");
        }
        let mut found: Vec<String> = elements
            .iter()
            .take(FOUND_LIMIT)
            .enumerate()
            .map(|(i, element)| match self.operand_value(element, i, scope) {
                Ok(Some(Val::Json(Value::String(s)))) => s.clone(),
                Ok(Some(Val::Json(v))) => brief(v),
                Ok(Some(Val::Count(n))) => n.to_string(),
                _ => "<missing>".into(),
            })
            .collect();
        if elements.len() > FOUND_LIMIT {
            found.push("…".into());
        }
        format!(
            "{head} (found: {}){}",
            found.join(", "),
            self.type_hint(elements, scope)
        )
    }

    /// `=` across types is false; say so when an element holds the same text as another type.
    fn type_hint(&self, elements: &[&Value], scope: Option<&str>) -> String {
        let Rhs::Plain(plain) = &self.rhs else {
            return String::new();
        };
        if self.op != Op::Eq {
            return String::new();
        }
        for (i, element) in elements.iter().enumerate() {
            let Ok(Some(Val::Json(value))) = self.operand_value(element, i, scope) else {
                continue;
            };
            let (kind, write) = match (value, plain) {
                (Value::String(s), Plain::Num(_) | Plain::Bool(_) | Plain::Null)
                    if *s == self.raw =>
                {
                    ("string", format!("'{}'", self.raw))
                }
                (Value::Number(_) | Value::Bool(_) | Value::Null, Plain::Str(raw))
                    if text_is(value, raw) =>
                {
                    (type_name(value), raw.clone())
                }
                _ => continue,
            };
            let shown = value.to_string();
            let as_what = if value.is_null() {
                shown
            } else {
                format!("the {kind} {shown}")
            };
            return format!(
                "; {} has {} as {as_what}; write [{}={write}]",
                element_name(i, scope),
                self.operand_src,
                self.operand_src
            );
        }
        String::new()
    }
}

fn text_is(value: &Value, text: &str) -> bool {
    // Not `*value == text`: that compares a string value, not the JSON text of a number.
    value.to_string().as_str() == text
}
