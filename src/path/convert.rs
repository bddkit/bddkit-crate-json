//! The conversion functions of a condition: `int(…)`, `float(…)`, `decimal(…)`, `string(…)`,
//! `bool(…)`, `datetime(…)` and `date(…)`. The field of each element and the literal on the other
//! side go through the same function, then the two are compared as the converted type.

use super::decimal::{Decimal, Grammar};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::fmt::temporal::DateTimeParser;
use serde_json::Value;
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Int,
    Float,
    Decimal,
    String,
    Bool,
    Datetime,
    Date,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Conv {
    Decimal(Decimal),
    Float(f64),
    Str(String),
    Bool(bool),
    Instant(Timestamp),
    Date(Date),
}

impl Conv {
    /// Both sides come from the same function, so the variants match. `None` means they do not,
    /// or that a float is not a number: never "equal".
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Decimal(a), Self::Decimal(b)) => Some(a.cmp(b)),
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(b),
            (Self::Str(a), Self::Str(b)) => Some(a.cmp(b)),
            (Self::Bool(a), Self::Bool(b)) => Some(a.cmp(b)),
            (Self::Instant(a), Self::Instant(b)) => Some(a.cmp(b)),
            (Self::Date(a), Self::Date(b)) => Some(a.cmp(b)),
            _ => None,
        }
    }
}

impl Func {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "int" => Self::Int,
            "float" => Self::Float,
            "decimal" => Self::Decimal,
            "string" => Self::String,
            "bool" => Self::Bool,
            "datetime" => Self::Datetime,
            "date" => Self::Date,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Float => "float",
            Self::Decimal => "decimal",
            Self::String => "string",
            Self::Bool => "bool",
            Self::Datetime => "datetime",
            Self::Date => "date",
        }
    }

    fn expects(self) -> &'static str {
        match self {
            Self::Int => "a JSON integer or a string of digits",
            Self::Float => "a number or a numeric string",
            Self::Decimal => "a number or a decimal string such as 100.10 or -1.5e3",
            Self::String => "a string, a number, a boolean or null",
            Self::Bool => "true, false, \"true\" or \"false\"",
            Self::Datetime => "an RFC 3339 date-time with an offset",
            Self::Date => "a date or a date-time",
        }
    }

    /// Converts the field of an element.
    pub fn read_value(self, value: &Value) -> Result<Conv, String> {
        let converted = match (self, value) {
            (Self::Int, Value::Number(n)) if n.is_i64() || n.is_u64() => {
                Decimal::parse(&n.to_string(), Grammar::Integer)
                    .map(Conv::Decimal)
                    .map_err(|e| e.to_string())
            }
            (Self::Float, Value::Number(n)) => n.as_f64().map(Conv::Float).ok_or_else(String::new),
            (Self::Decimal, Value::Number(n)) => Decimal::parse(&n.to_string(), Grammar::Decimal)
                .map(Conv::Decimal)
                .map_err(|e| e.to_string()),
            (Self::String, Value::Number(n)) => Ok(Conv::Str(n.to_string())),
            (Self::String, Value::Bool(b)) => Ok(Conv::Str(b.to_string())),
            (Self::String, Value::Null) => Ok(Conv::Str("null".into())),
            (Self::Bool, Value::Bool(b)) => Ok(Conv::Bool(*b)),
            (_, Value::String(s)) => self.read_text(s, false),
            _ => Err(String::new()),
        };
        converted.map_err(|_| {
            format!(
                "{} cannot be read by {}(): expected {}",
                brief(value),
                self.name(),
                self.expects()
            )
        })
    }

    /// Converts the literal of a condition. A date-only literal of `datetime` is the start of
    /// that day in UTC, and a literal of `date` has no time.
    pub fn read_literal(self, text: &str) -> Result<Conv, String> {
        self.read_text(text, true).map_err(|_| {
            format!(
                "the value {text:?} cannot be read by {}(): expected {}",
                self.name(),
                self.expects()
            )
        })
    }

    fn read_text(self, text: &str, literal: bool) -> Result<Conv, String> {
        let bad = String::new;
        match self {
            Self::Int => Decimal::parse(text, Grammar::Integer)
                .map(Conv::Decimal)
                .map_err(|e| e.to_string()),
            Self::Decimal => Decimal::parse(text, Grammar::Decimal)
                .map(Conv::Decimal)
                .map_err(|e| e.to_string()),
            Self::Float => {
                Decimal::parse(text, Grammar::Decimal).map_err(|e| e.to_string())?;
                text.parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite())
                    .map(Conv::Float)
                    .ok_or_else(bad)
            }
            Self::String => Ok(Conv::Str(text.to_string())),
            Self::Bool => match text {
                "true" => Ok(Conv::Bool(true)),
                "false" => Ok(Conv::Bool(false)),
                _ => Err(bad()),
            },
            Self::Datetime => {
                let pieces = DateTimeParser::new()
                    .parse_pieces(text)
                    .map_err(|_| bad())?;
                if literal && pieces.time().is_none() && pieces.offset().is_none() {
                    let midnight = format!("{}T00:00:00Z", pieces.date());
                    return midnight.parse().map(Conv::Instant).map_err(|_| bad());
                }
                text.parse().map(Conv::Instant).map_err(|_| bad())
            }
            Self::Date => {
                let pieces = DateTimeParser::new()
                    .parse_pieces(text)
                    .map_err(|_| bad())?;
                if literal && (pieces.time().is_some() || pieces.offset().is_some()) {
                    return Err(bad());
                }
                Ok(Conv::Date(pieces.date()))
            }
        }
    }
}

/// A value for an error message: short and recognizable.
pub fn brief(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(40) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}
