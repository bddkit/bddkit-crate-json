//! The path grammar, read character by character: brackets and quotes before dots.
//!
//! ```text
//! path    = step { "." step | bracket }        (a path may start with a bracket)
//! step    = key | "#"
//! bracket = "[" ( integer | "'" key "'" | operand op value ) "]"
//! operand = path | func "(" path ")"           (a relative path, read in each element)
//! ```

use super::convert::{Conv, Func};
use super::decimal::{Decimal, DecimalError, Grammar};
use crate::{PathError, PathErrorKind};

/// A path nested deeper than this is refused: a pathological text must not exhaust the stack.
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone)]
pub enum Step {
    Key(String),
    Index(i64),
    Filter(Box<Cond>),
    /// `#`: the length of the array before it, or the number of matches of the filter before it.
    Count,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    pub fn is_ordering(self) -> bool {
        !matches!(self, Self::Eq | Self::Ne)
    }
}

/// An unquoted or quoted literal, typed. A function reads the text instead (`conv`).
#[derive(Debug, Clone, PartialEq)]
pub enum Plain {
    Num(Decimal),
    Str(String),
    Bool(bool),
    Null,
}

#[derive(Debug, Clone)]
pub struct Cond {
    /// The text between the brackets, trimmed: what the messages quote.
    pub src: String,
    pub operand: Vec<Step>,
    /// The operand path as written, without the function.
    pub operand_src: String,
    pub op: Op,
    pub rhs: Rhs,
    /// The literal as written, without its quotes.
    pub raw: String,
}

/// The right-hand side: a typed literal, or a literal read by the function of the operand.
#[derive(Debug, Clone)]
pub enum Rhs {
    Plain(Plain),
    Conv(Func, Conv),
}

pub fn parse(path: &str) -> Result<Vec<Step>, PathError> {
    let path = path.trim();
    let body = match path.strip_prefix("root.") {
        Some(rest) => rest,
        None if path == "root" => "",
        None => path,
    };
    let mut parser = Parser {
        text: body,
        chars: body.chars().collect(),
        pos: 0,
        depth: 0,
    };
    let steps = parser.steps(Mode::Top)?;
    Ok(steps)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Top,
    /// Inside a condition: the path also ends at an operator or at `]`, or at `)` in a function.
    Operand {
        paren: bool,
    },
}

struct Parser<'a> {
    text: &'a str,
    chars: Vec<char>,
    pos: usize,
    depth: usize,
}

impl Parser<'_> {
    fn error(&self, pos: usize, message: &str) -> PathError {
        PathError::new(
            PathErrorKind::Syntax,
            format!("{message} at position {pos} in {:?}", self.text),
        )
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn enter(&mut self) -> Result<(), PathError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error(self.pos, "path nested too deeply"));
        }
        Ok(())
    }

    fn steps(&mut self, mode: Mode) -> Result<Vec<Step>, PathError> {
        let mut steps = Vec::new();
        let mut after_bracket = false;
        while let Some(c) = self.peek() {
            if c == '.' {
                self.pos += 1;
                after_bracket = false;
            } else if c == '[' {
                let step = self.bracket()?;
                self.push(&mut steps, step)?;
                after_bracket = true;
            } else if c == ']' {
                if mode == Mode::Top {
                    return Err(
                        self.error(self.pos, "unexpected ']'; write a key with a ] as ['a]b']")
                    );
                }
                break;
            } else if (mode == (Mode::Operand { paren: true }) && c == ')')
                || (matches!(mode, Mode::Operand { .. }) && matches!(c, '=' | '!' | '<' | '>'))
            {
                break;
            } else if c.is_whitespace() && matches!(mode, Mode::Operand { .. }) {
                self.skip_spaces();
                let at_end = matches!(self.peek(), None | Some(']' | '=' | '!' | '<' | '>'))
                    || (self.peek() == Some(')') && mode == (Mode::Operand { paren: true }));
                if !at_end && after_bracket {
                    return Err(self.error(self.pos, "expected '.', '[' or an operator after ']'"));
                }
            } else if after_bracket {
                return Err(self.error(self.pos, "expected '.' or '[' after ']'"));
            } else if let Some(step) = self.key(mode)? {
                self.push(&mut steps, step)?;
            }
        }
        if matches!(mode, Mode::Operand { .. }) && self.peek().is_none() {
            return Err(self.error(self.pos, "unclosed bracket"));
        }
        Ok(steps)
    }

    fn push(&self, steps: &mut Vec<Step>, step: Step) -> Result<(), PathError> {
        if matches!(steps.last(), Some(Step::Count)) {
            return Err(self.error(
                self.pos,
                "'#' must be the last step of a path; write a key named # as ['#']",
            ));
        }
        steps.push(step);
        Ok(())
    }

    /// A bare key. Empty text (`a..b`, a trailing dot) is no step, as it never was.
    fn key(&mut self, mode: Mode) -> Result<Option<Step>, PathError> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            let ends = match mode {
                Mode::Top => matches!(c, '.' | '[' | ']'),
                Mode::Operand { paren } => {
                    matches!(c, '.' | '[' | ']' | '=' | '!' | '<' | '>') || (paren && c == ')')
                }
            };
            if ends {
                break;
            }
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let text = text.trim();
        if matches!(mode, Mode::Operand { .. }) && text.contains(['(', ')']) {
            return Err(self.error(
                start,
                "'(' and ')' are not allowed in an unquoted key; write ['...'] for a key that has them, or int(field), float(field), decimal(field), string(field), bool(field), datetime(field), date(field) for a conversion",
            ));
        }
        Ok(match text {
            "" => None,
            "#" => Some(Step::Count),
            _ => Some(Step::Key(text.to_string())),
        })
    }

    /// No `'` followed by `]` closes the quote at `open`. If a `'` stands before the first `]`,
    /// the text after it is what does not continue the path; otherwise the quote is never closed.
    fn unclosed_quote(&self, open: usize) -> PathError {
        let first_bracket = (open + 1..self.chars.len()).find(|&i| self.chars[i] == ']');
        let last_quote =
            first_bracket.and_then(|end| (open + 1..end).rev().find(|&i| self.chars[i] == '\''));
        match last_quote {
            Some(quote) => self.error(
                quote + 1,
                "a quoted value ends at a ' followed by ']'; this text does not continue the path",
            ),
            None => self.error(open, "unclosed quote"),
        }
    }

    /// `pos` is at `[`; on return it is after the matching `]`.
    fn bracket(&mut self) -> Result<Step, PathError> {
        self.enter()?;
        let open = self.pos;
        self.pos += 1;
        self.skip_spaces();
        if self.peek() == Some('?') {
            return Err(self.error(
                self.pos,
                "a JSONPath filter ?() is not supported; write a condition such as [name=value]",
            ));
        }
        let step = if self.peek() == Some('\'') {
            self.quoted_key()?
        } else if let Some(index) = self.index() {
            Step::Index(index?)
        } else {
            self.filter(open)?
        };
        self.depth -= 1;
        Ok(step)
    }

    fn quoted_key(&mut self) -> Result<Step, PathError> {
        let start = self.pos + 1;
        let close = self
            .quote_end(start)
            .ok_or_else(|| self.unclosed_quote(self.pos))?;
        let key: String = self.chars[start..close].iter().collect();
        self.pos = self.after_quote(close);
        Ok(Step::Key(key))
    }

    /// The first `'` at or after `from` that is followed, after optional spaces, by `]`.
    fn quote_end(&self, from: usize) -> Option<usize> {
        (from..self.chars.len()).find(|&i| self.chars[i] == '\'' && self.closes_after(i))
    }

    fn closes_after(&self, quote: usize) -> bool {
        self.chars[quote + 1..].iter().find(|c| !c.is_whitespace()) == Some(&']')
    }

    /// The position after the `]` that follows the quote at `quote`.
    fn after_quote(&self, quote: usize) -> usize {
        let mut i = quote + 1;
        while self.chars[i] != ']' {
            i += 1;
        }
        i + 1
    }

    /// `-?[0-9]+` then `]`. `None` when the bracket is not an index.
    fn index(&mut self) -> Option<Result<i64, PathError>> {
        let start = self.pos;
        let mut i = start + usize::from(self.chars.get(start) == Some(&'-'));
        let digits = i;
        while self.chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        if i == digits {
            return None;
        }
        let end = i;
        while self.chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        if self.chars.get(i) != Some(&']') {
            return None;
        }
        self.pos = i + 1;
        let text: String = self.chars[start..end].iter().collect();
        Some(
            text.parse::<i64>()
                .map_err(|_| self.error(start, "index out of range")),
        )
    }

    fn filter(&mut self, open: usize) -> Result<Step, PathError> {
        let (func, operand, operand_src) = self.operand()?;
        if self.peek().is_none() {
            return Err(self.error(self.pos, "unclosed bracket"));
        }
        if self.peek() == Some(']') {
            return Err(self.error(
                self.pos,
                "a bracket holds an index, a quoted key or a condition such as [name=value]; expected a comparison operator (=, !=, <, <=, >, >=)",
            ));
        }
        if operand.is_empty() {
            return Err(self.error(self.pos, "expected a field name before the operator"));
        }
        let op = self.operator()?;
        self.skip_spaces();
        let value_at = self.pos;
        let (raw, quoted) = self.value()?;
        let src: String = self.chars[open + 1..self.pos - 1].iter().collect();
        let rhs = self.literal(func, op, &raw, quoted, value_at)?;
        Ok(Step::Filter(Box::new(Cond {
            src: src.trim().to_string(),
            operand,
            operand_src,
            op,
            rhs,
            raw,
        })))
    }

    fn operand(&mut self) -> Result<(Option<Func>, Vec<Step>, String), PathError> {
        self.skip_spaces();
        let start = self.pos;
        let name: String = self.chars[start..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        let call = !name.is_empty() && self.chars.get(start + name.len()) == Some(&'(');
        if !call {
            let steps = self.steps(Mode::Operand { paren: false })?;
            return Ok((None, steps, self.slice(start)));
        }
        let func = Func::parse(&name)
            .ok_or_else(|| self.error(start, &format!("unknown function {name}(); the functions are int, float, decimal, string, bool, datetime and date")))?;
        self.enter()?;
        self.pos = start + name.len() + 1;
        let inner = self.pos;
        let steps = self.steps(Mode::Operand { paren: true })?;
        if self.peek() != Some(')') {
            return Err(self.error(self.pos, "expected ')' to close the function"));
        }
        let src = self.slice(inner);
        self.pos += 1;
        self.depth -= 1;
        self.skip_spaces();
        Ok((Some(func), steps, src))
    }

    fn slice(&self, from: usize) -> String {
        self.chars[from..self.pos]
            .iter()
            .collect::<String>()
            .trim()
            .to_string()
    }

    fn operator(&mut self) -> Result<Op, PathError> {
        self.skip_spaces();
        let two: String = self.chars[self.pos..].iter().take(2).collect();
        let (op, len) = match (two.as_str(), self.peek()) {
            ("!=", _) => (Op::Ne, 2),
            ("<=", _) => (Op::Le, 2),
            (">=", _) => (Op::Ge, 2),
            (_, Some('=')) => (Op::Eq, 1),
            (_, Some('<')) => (Op::Lt, 1),
            (_, Some('>')) => (Op::Gt, 1),
            _ => {
                return Err(self.error(
                    self.pos,
                    "expected a comparison operator (=, !=, <, <=, >, >=)",
                ));
            }
        };
        self.pos += len;
        Ok(op)
    }

    /// The text of the value and whether it was quoted. Consumes the closing `]`.
    fn value(&mut self) -> Result<(String, bool), PathError> {
        if self.peek() == Some('\'') {
            let start = self.pos + 1;
            let close = self
                .quote_end(start)
                .ok_or_else(|| self.unclosed_quote(self.pos))?;
            let raw = self.chars[start..close].iter().collect();
            self.pos = self.after_quote(close);
            return Ok((raw, true));
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| c != ']') {
            self.pos += 1;
        }
        if self.peek().is_none() {
            return Err(self.error(self.pos, "unclosed bracket"));
        }
        let raw: String = self.chars[start..self.pos].iter().collect();
        self.pos += 1;
        let raw = raw.trim().to_string();
        if raw.is_empty() {
            return Err(self.error(
                start,
                "empty value; write '' for an empty string (is a variable empty?)",
            ));
        }
        Ok((raw, false))
    }

    fn literal(
        &self,
        func: Option<Func>,
        op: Op,
        raw: &str,
        quoted: bool,
        at: usize,
    ) -> Result<Rhs, PathError> {
        if let Some(func) = func {
            let conv = func.read_literal(raw).map_err(|m| self.error(at, &m))?;
            return Ok(Rhs::Conv(func, conv));
        }
        let plain = if quoted {
            Plain::Str(raw.to_string())
        } else {
            match raw {
                "true" => Plain::Bool(true),
                "false" => Plain::Bool(false),
                "null" => Plain::Null,
                _ => match Decimal::parse(raw, Grammar::Json) {
                    Ok(number) => Plain::Num(number),
                    Err(e @ DecimalError::ExponentOutOfRange(_)) => {
                        return Err(self.error(at, &e.to_string()));
                    }
                    Err(DecimalError::NotANumber(_)) => Plain::Str(raw.to_string()),
                },
            }
        };
        if op.is_ordering() && matches!(plain, Plain::Bool(_) | Plain::Null) {
            return Err(self.error(at, "ordering (<, <=, >, >=) needs a number or a string"));
        }
        Ok(Rhs::Plain(plain))
    }
}
