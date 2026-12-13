//! An exact decimal number, kept as sign, significant digits and a power of ten, so that
//! comparing two numbers costs time linear in their text and never materializes an exponent.

use std::cmp::Ordering;

/// The largest written exponent: `1e1000000000` is accepted, `1e1000000001` is not.
const MAX_EXPONENT: i64 = 1_000_000_000;

/// Why a text is not a decimal: the exponent gets its own case so that a literal that has the
/// shape of a number but is out of range is not mistaken for a string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecimalError {
    NotANumber(String),
    ExponentOutOfRange(String),
}

impl std::fmt::Display for DecimalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotANumber(text) => write!(f, "{text:?} is not a number"),
            Self::ExponentOutOfRange(text) => write!(f, "the exponent of {text:?} is out of range"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decimal {
    negative: bool,
    /// Significant digits, no leading and no trailing zero; empty for zero.
    digits: Vec<u8>,
    /// The value is `digits` as an integer times ten to this power.
    exponent: i64,
}

/// Which spellings [`Decimal::parse`] takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Grammar {
    /// `-?[0-9]+`.
    Integer,
    /// `-?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?`.
    Decimal,
    /// The same, without leading zeros: what a JSON number may be.
    Json,
}

impl Decimal {
    pub fn parse(text: &str, grammar: Grammar) -> Result<Self, DecimalError> {
        let bytes = text.as_bytes();
        let fail = || DecimalError::NotANumber(text.to_string());
        let range = || DecimalError::ExponentOutOfRange(text.to_string());
        let mut i = 0;
        let negative = bytes.first() == Some(&b'-');
        i += usize::from(negative);
        let int_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        let int_part = &bytes[int_start..i];
        if int_part.is_empty()
            || (grammar == Grammar::Json && int_part[0] == b'0' && int_part.len() > 1)
        {
            return Err(fail());
        }
        let mut frac_part: &[u8] = &[];
        let mut written_exponent = 0i64;
        let mut too_big = false;
        if grammar != Grammar::Integer {
            if bytes.get(i) == Some(&b'.') {
                let start = i + 1;
                i = start;
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                frac_part = &bytes[start..i];
                if frac_part.is_empty() {
                    return Err(fail());
                }
            }
            if matches!(bytes.get(i), Some(b'e' | b'E')) {
                i += 1;
                let negative_exponent = bytes.get(i) == Some(&b'-');
                i += usize::from(matches!(bytes.get(i), Some(b'-' | b'+')));
                let start = i;
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                let digits = &text[start..i];
                if digits.is_empty() {
                    return Err(fail());
                }
                // Leading zeros are harmless, a long run of digits is not: cap before parsing.
                let significant = digits.trim_start_matches('0');
                let value: i64 = if significant.len() > 10 {
                    i64::MAX
                } else {
                    significant.parse().unwrap_or(0)
                };
                too_big = value > MAX_EXPONENT;
                written_exponent = if negative_exponent { -value } else { value };
            }
        }
        if i != bytes.len() {
            return Err(fail());
        }
        if too_big {
            return Err(range());
        }
        let mut digits: Vec<u8> = int_part.iter().chain(frac_part).map(|d| d - b'0').collect();
        let leading = digits.iter().take_while(|&&d| d == 0).count();
        digits.drain(..leading);
        let trailing = digits.iter().rev().take_while(|&&d| d == 0).count();
        digits.truncate(digits.len() - trailing);
        let frac_len = i64::try_from(frac_part.len()).map_err(|_| fail())?;
        let trailing = i64::try_from(trailing).map_err(|_| fail())?;
        let zero = digits.is_empty();
        Ok(Self {
            negative: negative && !zero,
            exponent: if zero {
                0
            } else {
                written_exponent - frac_len + trailing
            },
            digits,
        })
    }

    /// Position of the leading digit: `0.5` is 0, `5` is 1, `50` is 2.
    fn magnitude(&self) -> i64 {
        // A digit string longer than i64::MAX does not exist in memory.
        self.exponent + i64::try_from(self.digits.len()).unwrap_or(i64::MAX)
    }

    fn cmp_magnitude(&self, other: &Self) -> Ordering {
        match (self.digits.is_empty(), other.digits.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            (false, false) => {}
        }
        self.magnitude()
            .cmp(&other.magnitude())
            .then_with(|| self.digits.cmp(&other.digits))
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.negative, other.negative) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => self.cmp_magnitude(other),
            (true, true) => other.cmp_magnitude(self),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        Decimal::parse(s, Grammar::Decimal).unwrap()
    }

    #[test]
    fn equal_values_with_different_spellings_compare_equal() {
        for (a, b) in [
            ("100.10", "100.1"),
            ("10", "10.0"),
            ("1e1", "10"),
            ("-0", "0"),
            ("0.0", "0e5"),
            ("1500", "1.5e3"),
            ("007", "7"),
        ] {
            assert_eq!(d(a), d(b), "{a} {b}");
        }
    }

    #[test]
    fn order_follows_the_value() {
        let ascending = [
            "-1e5",
            "-10",
            "-0.5",
            "0",
            "0.001",
            "0.5",
            "1",
            "1.01",
            "9",
            "10",
            "1e1000000000",
        ];
        for pair in ascending.windows(2) {
            assert!(d(pair[0]) < d(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        assert!(d("1e-1000000000") > d("0"));
        assert!(d("-1e-1000000000") < d("0"));
    }

    #[test]
    fn grammar_is_enforced() {
        for bad in [
            "",
            "-",
            "1.",
            ".5",
            "+1",
            "1e",
            "1e+",
            "NaN",
            "inf",
            "1,5",
            " 1",
            "1 ",
            "0x1",
            "1e1000000001",
            "1e-99999999999999999999",
        ] {
            assert!(Decimal::parse(bad, Grammar::Decimal).is_err(), "{bad}");
        }
        assert!(Decimal::parse("007", Grammar::Json).is_err());
        assert!(Decimal::parse("1.5", Grammar::Integer).is_err());
        assert!(Decimal::parse("1e3", Grammar::Integer).is_err());
        assert!(Decimal::parse("-12", Grammar::Integer).is_ok());
    }
}
