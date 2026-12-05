//! Exact decimal comparisons, as the size rules make them with `Brick\Math\BigNumber`: a number
//! is read from its text (sign, digits, fraction, exponent) and compared without rounding.

use std::cmp::Ordering;

/// A decimal: `digits × 10^exponent`, the digits without leading or trailing zeros (none for 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Decimal {
    negative: bool,
    digits: Vec<u8>,
    exponent: i64,
}

/// The largest exponent a number may carry, so a hostile `1e999999999` can't allocate.
const MAX_EXPONENT: i64 = 100_000;

impl Decimal {
    /// `BigNumber::of($text)`: `[+-]digits[.digits][e[+-]digits]`, with digits on at least one
    /// side of the point; `None` (a `NumberFormatException`) for anything else.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let mut at = 0;
        let negative = match bytes.first() {
            Some(b'-') => {
                at += 1;
                true
            }
            Some(b'+') => {
                at += 1;
                false
            }
            _ => false,
        };
        let integral_start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        let integral = text.get(integral_start..at)?;
        let mut fraction = "";
        if bytes.get(at) == Some(&b'.') {
            at += 1;
            let start = at;
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            fraction = text.get(start..at)?;
        }
        if integral.is_empty() && fraction.is_empty() {
            return None;
        }
        let mut exponent = 0_i64;
        if matches!(bytes.get(at), Some(b'e' | b'E')) {
            at += 1;
            let start = at;
            if matches!(bytes.get(at), Some(b'+' | b'-')) {
                at += 1;
            }
            let digits_start = at;
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            if at == digits_start {
                return None;
            }
            exponent = text.get(start..at)?.parse::<i64>().ok()?;
            if exponent.abs() > MAX_EXPONENT {
                return None;
            }
        }
        if at != bytes.len() {
            return None;
        }
        let mut digits: Vec<u8> = integral
            .bytes()
            .chain(fraction.bytes())
            .map(|byte| byte - b'0')
            .collect();
        exponent -= i64::try_from(fraction.len()).ok()?;
        let leading = digits.iter().take_while(|digit| **digit == 0).count();
        digits.drain(..leading);
        while digits.last() == Some(&0) {
            digits.pop();
            exponent += 1;
        }
        if digits.is_empty() {
            return Some(Self::zero());
        }
        Some(Self {
            negative,
            digits,
            exponent,
        })
    }

    /// An integer.
    #[cfg(test)]
    pub(crate) fn from_int(value: i64) -> Self {
        Self::parse(&value.to_string()).unwrap_or_else(Self::zero)
    }

    const fn zero() -> Self {
        Self {
            negative: false,
            digits: Vec::new(),
            exponent: 0,
        }
    }

    /// Whether it is zero.
    pub(crate) fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// The magnitude's order: the position of its leading digit.
    fn magnitude(&self) -> i64 {
        i64::try_from(self.digits.len()).unwrap_or(i64::MAX) + self.exponent
    }

    fn cmp_magnitude(&self, other: &Self) -> Ordering {
        self.magnitude()
            .cmp(&other.magnitude())
            .then_with(|| self.digits.cmp(&other.digits))
    }

    /// The digits of an integer `self × 10^-scale`, when that is whole.
    fn scaled(&self, scale: i64) -> Option<Vec<u8>> {
        let zeros = usize::try_from(self.exponent - scale).ok()?;
        let mut digits = self.digits.clone();
        digits.extend(std::iter::repeat_n(0, zeros));
        Some(digits)
    }

    /// Whether `self` is a whole multiple of `divisor` (neither may be zero).
    pub(crate) fn is_multiple_of(&self, divisor: &Self) -> bool {
        let scale = self.exponent.min(divisor.exponent);
        let (Some(numerator), Some(denominator)) = (self.scaled(scale), divisor.scaled(scale)) else {
            return false;
        };
        let mut remainder: Vec<u8> = Vec::new();
        for digit in numerator {
            remainder.push(digit);
            trim_leading(&mut remainder);
            while compare_digits(&remainder, &denominator) != Ordering::Less {
                subtract(&mut remainder, &denominator);
            }
        }
        remainder.is_empty()
    }
}

fn trim_leading(digits: &mut Vec<u8>) {
    let leading = digits.iter().take_while(|digit| **digit == 0).count();
    digits.drain(..leading);
}

fn compare_digits(left: &[u8], right: &[u8]) -> Ordering {
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

/// `left -= right`, for `left >= right`, both without leading zeros.
fn subtract(left: &mut Vec<u8>, right: &[u8]) {
    let mut borrow = 0_u8;
    let offset = left.len() - right.len();
    for index in (0..left.len()).rev() {
        let subtrahend = index
            .checked_sub(offset)
            .and_then(|at| right.get(at))
            .copied()
            .unwrap_or(0)
            + borrow;
        if let Some(digit) = left.get_mut(index) {
            if *digit >= subtrahend {
                *digit -= subtrahend;
                borrow = 0;
            } else {
                *digit = *digit + 10 - subtrahend;
                borrow = 1;
            }
        }
    }
    trim_leading(left);
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.is_zero(), other.is_zero()) {
            (true, true) => return Ordering::Equal,
            (true, false) => {
                return if other.negative {
                    Ordering::Greater
                } else {
                    Ordering::Less
                };
            }
            (false, true) => {
                return if self.negative {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            (false, false) => {}
        }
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

    fn number(text: &str) -> Decimal {
        Decimal::parse(text).unwrap()
    }

    #[test]
    fn parses_and_compares() {
        assert_eq!(number("1e3"), number("1000"));
        assert_eq!(number("1000.000"), number("1e3"));
        assert!(number(".5") < number("1"));
        assert_eq!(number("5."), number("5"));
        assert_eq!(number("-0"), number("0"));
        assert!(number("-2") < number("-1"));
        assert!(number("-1") < number("0"));
        assert!(number("0") < number("0.0001"));
        assert!(number("0") > number("-3"));
        assert!(number("12") > number("9.99"));
        assert_eq!(number("+7"), Decimal::from_int(7));
        assert_eq!(Decimal::from_int(-7), number("-7.0"));
        for junk in ["", ".", "abc", "1e", "1x", "1e1000000", " 1", "--1"] {
            assert!(Decimal::parse(junk).is_none(), "{junk}");
        }
    }

    #[test]
    fn divides() {
        assert!(number("10").is_multiple_of(&number("2.5")));
        assert!(!number("10").is_multiple_of(&number("3")));
        assert!(number("0.3").is_multiple_of(&number("0.1")));
        assert!(!number("1e30").is_multiple_of(&number("7e2")));
        assert!(number("1e30").is_multiple_of(&number("4e2")));
        assert!(number("123456789123456789").is_multiple_of(&number("3")));
        assert!(number("-9").is_multiple_of(&number("3")));
    }
}
