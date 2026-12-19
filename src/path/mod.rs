//! Paths into a JSON document, and the grammar behind them. See the README for the grammar.

mod convert;
mod decimal;
mod eval;
mod parse;

use crate::{PathError, PathErrorKind};
use eval::Outcome;
use parse::Step;
use serde_json::Value;

/// Checks the whole syntax of a path without a document, the literals of conversion functions
/// included.
pub fn validate(path: &str) -> Result<(), PathError> {
    parse::parse(path).map(|_| ())
}

fn nodes<'a>(root: &'a Value, path: &str) -> Result<eval::Sel<'a>, PathError> {
    match eval::walk(root, &parse::parse(path)?)? {
        Outcome::Nodes(sel) => Ok(sel),
        Outcome::Count(_) => Err(PathError::new(
            PathErrorKind::Type,
            format!("{path:?} ends in #, which is a number and not a node; use path::count"),
        )),
    }
}

/// The nodes a path selects: zero or more. A key or an index that is not there selects nothing.
pub fn select<'a>(root: &'a Value, path: &str) -> Result<Vec<&'a Value>, PathError> {
    nodes(root, path).map(|sel| sel.nodes)
}

/// The one node a path selects. Zero is [`PathErrorKind::NotFound`] and several are
/// [`PathErrorKind::Ambiguous`].
pub fn read<'a>(root: &'a Value, path: &str) -> Result<&'a Value, PathError> {
    nodes(root, path)?.one()
}

/// Whether a path ends in the `#` step, a count and not a node. `#` is a step only as a whole
/// segment: `skills.c#` and `['#']` end in a key. A path that does not parse ends in nothing.
#[must_use]
pub fn ends_in_count(path: &str) -> bool {
    parse::parse(path).is_ok_and(|steps| matches!(steps.last(), Some(Step::Count)))
}

/// How many elements a path selects, by the rule of `#`: the length of the array a key or an
/// index leads to, the number of matches of a filter. A trailing `#` is accepted and means the
/// same.
pub fn count(root: &Value, path: &str) -> Result<usize, PathError> {
    let mut steps = parse::parse(path)?;
    if !matches!(steps.last(), Some(Step::Count)) {
        steps.push(Step::Count);
    }
    let Outcome::Count(n) = eval::walk(root, &steps)? else {
        unreachable!("a path that ends in # walks to a count");
    };
    Ok(n)
}
