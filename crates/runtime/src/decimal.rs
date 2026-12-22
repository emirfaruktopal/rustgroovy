//! Decimal numbers with the semantics of `java.math.BigDecimal`.

use std::cmp::Ordering;
use std::fmt;

use num_bigint::{BigInt, Sign};

/// Why a decimal operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimalError {
    /// Java throws an `ArithmeticException` with this message.
    Arithmetic(&'static str),
    /// The result would have more digits than this implementation allows.
    TooLarge,
}

use DecimalError::{Arithmetic, TooLarge};

/// The constants of `java.math.RoundingMode`, whose places are the numbers of
/// `BigDecimal.ROUND_UP` and so on.
pub const ROUNDING_MODES: [&str; 8] = [
    "UP",
    "DOWN",
    "CEILING",
    "FLOOR",
    "HALF_UP",
    "HALF_DOWN",
    "HALF_EVEN",
    "UNNECESSARY",
];

/// The number `unscaled * 10^-scale`.
///
/// Numbers of equal value can have different scales, such as `1.0` and `1.00`.
/// Those are not equal according to `==`, only according to
/// [`compare`](Self::compare).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigDecimal {
    unscaled: BigInt,
    scale: i32,
}

/// The limits that keep a huge exponent from using up all memory. Java has no
/// such limit and runs out of memory instead.
const MAX_DIGITS: i64 = 50_000_000;

impl BigDecimal {
    /// Creates `unscaled * 10^-scale`.
    pub fn new(unscaled: impl Into<BigInt>, scale: i32) -> Self {
        Self {
            unscaled: unscaled.into(),
            scale,
        }
    }

    /// Parses what Java's constructor accepts: digits, a point, an exponent.
    pub fn parse(text: &str) -> Option<Self> {
        let (number, exponent) = match text.split_once(['e', 'E']) {
            Some((number, exponent)) => (number, exponent.parse::<i64>().ok()?),
            None => (text, 0),
        };
        let (sign, number) = match number.as_bytes().first()? {
            b'-' => ("-", &number[1..]),
            b'+' => ("", &number[1..]),
            _ => ("", number),
        };
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        let digits = format!("{whole}{fraction}");
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let scale = i64::try_from(fraction.len()).ok()? - exponent;
        Some(Self {
            unscaled: format!("{sign}{digits}").parse().ok()?,
            scale: i32::try_from(scale).ok()?,
        })
    }

    /// The digits after the decimal point. Negative for `1E+3`.
    pub fn scale(&self) -> i32 {
        self.scale
    }

    /// The number without its scale.
    pub fn unscaled(&self) -> &BigInt {
        &self.unscaled
    }

    /// The number of digits of the unscaled value.
    pub fn precision(&self) -> usize {
        digit_count(&self.unscaled)
    }

    /// -1, 0 or 1.
    pub fn signum(&self) -> i32 {
        match self.unscaled.sign() {
            Sign::Minus => -1,
            Sign::NoSign => 0,
            Sign::Plus => 1,
        }
    }

    /// `-self`
    pub fn negate(&self) -> Self {
        Self::new(-&self.unscaled, self.scale)
    }

    /// The absolute value.
    pub fn abs(&self) -> Self {
        if self.signum() < 0 {
            self.negate()
        } else {
            self.clone()
        }
    }

    /// Both unscaled values at the larger scale of the two.
    fn align(&self, other: &Self) -> Result<(BigInt, BigInt, i32), DecimalError> {
        let scale = self.scale.max(other.scale);
        Ok((self.unscaled_at(scale)?, other.unscaled_at(scale)?, scale))
    }

    /// The unscaled value for a scale that is not smaller.
    fn unscaled_at(&self, scale: i32) -> Result<BigInt, DecimalError> {
        Ok(&self.unscaled * ten_to(i64::from(scale) - i64::from(self.scale))?)
    }

    /// `self + other`
    pub fn add(&self, other: &Self) -> Result<Self, DecimalError> {
        let (a, b, scale) = self.align(other)?;
        Ok(Self::new(a + b, scale))
    }

    /// `self - other`
    pub fn subtract(&self, other: &Self) -> Result<Self, DecimalError> {
        self.add(&other.negate())
    }

    /// `self * other`
    pub fn multiply(&self, other: &Self) -> Result<Self, DecimalError> {
        let scale = i64::from(self.scale) + i64::from(other.scale);
        Ok(Self::new(
            &self.unscaled * &other.unscaled,
            checked_scale(scale)?,
        ))
    }

    /// The exact quotient, or `None` if it has endless digits.
    pub fn divide_exactly(&self, other: &Self) -> Result<Option<Self>, DecimalError> {
        let preferred = i64::from(self.scale) - i64::from(other.scale);
        if other.signum() == 0 {
            return Err(Arithmetic(if self.signum() == 0 {
                "Division undefined"
            } else {
                "Division by zero"
            }));
        }
        if self.signum() == 0 {
            return Ok(Some(Self::new(0, saturated_scale(preferred))));
        }
        let divisor = gcd(self.unscaled.clone(), other.unscaled.clone());
        let mut denominator = &other.unscaled / &divisor;
        let mut numerator = &self.unscaled / divisor;
        if denominator.sign() == Sign::Minus {
            denominator = -denominator;
            numerator = -numerator;
        }
        let twos = remove_factor(&mut denominator, 2);
        let fives = remove_factor(&mut denominator, 5);
        if denominator != BigInt::from(1) {
            return Ok(None);
        }
        let extra = twos.max(fives);
        let factor = BigInt::from(2).pow(extra - twos) * BigInt::from(5).pow(extra - fives);
        let scale = checked_scale(preferred + i64::from(extra))?;
        Ok(Some(Self::new(numerator * factor, scale)))
    }

    /// Divides like Groovy's `/`: exactly if possible, otherwise to at least
    /// ten decimal places.
    pub fn divide(&self, other: &Self) -> Result<Self, DecimalError> {
        if let Some(quotient) = self.divide_exactly(other)? {
            return Ok(quotient);
        }
        let precision = self.precision().max(other.precision()) + 10;
        let quotient = self.divide_to_precision(other, precision)?;
        let scale = self.scale.max(other.scale).max(10);
        if quotient.scale > scale {
            return quotient.round_to_scale(scale);
        }
        Ok(quotient)
    }

    /// The quotient rounded half up to `precision` digits. It must be neither
    /// zero nor exact.
    fn divide_to_precision(&self, other: &Self, precision: usize) -> Result<Self, DecimalError> {
        // One digit more or less than needed at first, then corrected.
        let lead = self.precision() as i64 - other.precision() as i64;
        let mut shift = precision as i64 - lead;
        loop {
            let numerator = &self.unscaled * ten_to(shift.max(0))?;
            let denominator = &other.unscaled * ten_to((-shift).max(0))?;
            let digits = digit_count(&(&numerator / &denominator));
            if digits > precision {
                shift -= 1;
                continue;
            }
            let quotient = divide_rounded(&numerator, &denominator, "HALF_UP")?;
            let scale = i64::from(self.scale) - i64::from(other.scale) + shift;
            let quotient = Self::new(quotient, checked_scale(scale)?);
            if quotient.precision() > precision {
                // Rounding up 9.99 gave 10.00.
                return quotient.round_to_scale(quotient.scale - 1);
            }
            return Ok(quotient);
        }
    }

    /// The remainder, with the sign of `self`.
    pub fn remainder(&self, other: &Self) -> Result<Self, DecimalError> {
        if other.signum() == 0 {
            return Err(Arithmetic(if self.signum() == 0 {
                "Division undefined"
            } else {
                "Division by zero"
            }));
        }
        let quotient = self.divide_to_integer(other)?;
        self.subtract(&quotient.multiply(other)?)
    }

    /// What `divideToIntegralValue` returns.
    fn divide_to_integer(&self, other: &Self) -> Result<Self, DecimalError> {
        let preferred = saturated_scale(i64::from(self.scale) - i64::from(other.scale));
        let (a, b, _) = self.align(other)?;
        let quotient = Self::new(a / b, 0);
        if quotient.signum() == 0 {
            return Ok(Self::new(0, preferred));
        }
        if preferred > 0 {
            return quotient.round_to_scale(preferred);
        }
        Ok(quotient.strip_zeros_to(preferred))
    }

    /// `self` to the power of `exponent`.
    pub fn pow(&self, exponent: u32) -> Result<Self, DecimalError> {
        if exponent > 999_999_999 {
            return Err(Arithmetic("Invalid operation"));
        }
        let scale = checked_scale(i64::from(self.scale) * i64::from(exponent))?;
        Ok(Self::new(power(&self.unscaled, exponent)?, scale))
    }

    /// Changes the scale, rounding half up.
    pub fn round_to_scale(&self, scale: i32) -> Result<Self, DecimalError> {
        self.with_scale(scale, "HALF_UP")
    }

    /// Changes the scale. `mode` is one of [`ROUNDING_MODES`].
    pub fn with_scale(&self, scale: i32, mode: &str) -> Result<Self, DecimalError> {
        if scale >= self.scale {
            return Ok(Self::new(self.unscaled_at(scale)?, scale));
        }
        let dropped = i64::from(self.scale) - i64::from(scale);
        let unscaled = if dropped > self.precision() as i64 {
            // Any part of a tenth rounds alike.
            divide_rounded(&self.signum().into(), &10.into(), mode)?
        } else {
            divide_rounded(&self.unscaled, &ten_to(dropped)?, mode)?
        };
        Ok(Self::new(unscaled, scale))
    }

    /// The quotient with this scale. `mode` is one of [`ROUNDING_MODES`], and
    /// `other` is not zero.
    pub fn divide_to_scale(
        &self,
        other: &Self,
        scale: i32,
        mode: &str,
    ) -> Result<Self, DecimalError> {
        let shift = i64::from(scale) + i64::from(other.scale) - i64::from(self.scale);
        let numerator = &self.unscaled * ten_to(shift.max(0))?;
        let denominator = &other.unscaled * ten_to((-shift).max(0))?;
        Ok(Self::new(
            divide_rounded(&numerator, &denominator, mode)?,
            scale,
        ))
    }

    /// The exact value of a floating-point number, or `None` if it is not finite.
    pub fn from_double(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        if value == 0.0 {
            return Some(Self::new(0, 0));
        }
        let bits = value.to_bits();
        let exponent_bits = i32::try_from((bits >> 52) & 0x7FF).expect("11 bits");
        let fraction = bits & ((1 << 52) - 1);
        let (mut mantissa, mut exponent) = match exponent_bits {
            0 => (fraction, -1074),
            _ => (fraction | (1 << 52), exponent_bits - 1075),
        };
        let zeros = mantissa.trailing_zeros();
        mantissa >>= zeros;
        exponent += i32::try_from(zeros).expect("at most 52");
        let mut unscaled = BigInt::from(mantissa);
        if value < 0.0 {
            unscaled = -unscaled;
        }
        // A power of two in the denominator becomes a power of ten.
        Some(if exponent >= 0 {
            Self::new(unscaled << exponent, 0)
        } else {
            let scale = exponent.unsigned_abs();
            Self::new(unscaled * BigInt::from(5).pow(scale), -exponent)
        })
    }

    /// The text that Java's `MessageFormat` uses for numbers: whole digits in
    /// groups of three and at most three decimals.
    pub(crate) fn to_message_format(&self) -> Result<String, DecimalError> {
        let mut rounded = self.round_to_scale(3)?;
        // Halves go to the even neighbor.
        let excess = rounded.abs().subtract(&self.abs())?;
        if excess.compare(&Self::new(5, 4)).is_eq() && rounded.unscaled.bit(0) {
            rounded.unscaled -= self.signum();
        }
        let digits = rounded.abs().strip_zeros_to(0).to_plain_string()?;
        let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
        let fraction = fraction.trim_end_matches('0');
        let mut text = String::new();
        if self.signum() < 0 {
            text.push('-');
        }
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index).is_multiple_of(3) {
                text.push(',');
            }
            text.push(digit);
        }
        if !fraction.is_empty() {
            text.push('.');
            text += fraction;
        }
        Ok(text)
    }

    /// Removes zeros at the end, but keeps at least `scale`.
    fn strip_zeros_to(&self, scale: i32) -> Self {
        let mut stripped = self.clone();
        let ten = BigInt::from(10);
        while stripped.scale > scale && stripped.signum() != 0 {
            if &stripped.unscaled % &ten != BigInt::ZERO {
                break;
            }
            stripped.unscaled /= &ten;
            stripped.scale -= 1;
        }
        stripped
    }

    /// What `stripTrailingZeros` returns.
    pub fn strip_trailing_zeros(&self) -> Self {
        if self.signum() == 0 {
            return Self::new(0, 0);
        }
        self.strip_zeros_to(i32::MIN)
    }

    /// Drops the fraction.
    pub fn to_integer(&self) -> Result<BigInt, DecimalError> {
        if self.scale <= 0 {
            return self.unscaled_at(0);
        }
        if i64::from(self.scale) > self.precision() as i64 {
            return Ok(BigInt::ZERO);
        }
        Ok(&self.unscaled / ten_to(self.scale.into())?)
    }

    /// The closest `double`.
    pub fn to_double(&self) -> f64 {
        self.in_exponent_form().parse().unwrap_or(f64::NAN)
    }

    /// The closest `float`.
    pub fn to_float(&self) -> f32 {
        self.in_exponent_form().parse().unwrap_or(f32::NAN)
    }

    fn in_exponent_form(&self) -> String {
        format!("{}E{}", self.unscaled, -i64::from(self.scale))
    }

    /// Compares by value, so that `1.0` and `1.00` are equal.
    pub fn compare(&self, other: &Self) -> Ordering {
        let by_sign = self.signum().cmp(&other.signum());
        if by_sign != Ordering::Equal || self.signum() == 0 {
            return by_sign;
        }
        // Compare magnitudes first, so that huge exponents need no huge numbers.
        let magnitude = |n: &Self| n.precision() as i64 - i64::from(n.scale);
        let by_magnitude = magnitude(self).cmp(&magnitude(other));
        if by_magnitude != Ordering::Equal {
            return if self.signum() < 0 {
                by_magnitude.reverse()
            } else {
                by_magnitude
            };
        }
        match self.align(other) {
            Ok((a, b, _)) => a.cmp(&b),
            // With equal magnitudes, the scales differ by the precisions.
            Err(_) => Ordering::Equal,
        }
    }

    /// What `toPlainString` returns: no exponent.
    pub fn to_plain_string(&self) -> Result<String, DecimalError> {
        if self.scale <= 0 {
            return Ok(if self.signum() == 0 {
                "0".into()
            } else {
                self.unscaled_at(0)?.to_string()
            });
        }
        if i64::from(self.scale) > MAX_DIGITS {
            return Err(TooLarge);
        }
        Ok(self.with_point())
    }

    fn with_point(&self) -> String {
        let digits = self.unscaled.magnitude().to_string();
        let sign = if self.signum() < 0 { "-" } else { "" };
        let scale = self.scale as usize;
        // The widths of `format!` end at 65,535.
        let zeros = "0".repeat((scale + 1).saturating_sub(digits.len()));
        let padded = zeros + &digits;
        let (whole, fraction) = padded.split_at(padded.len() - scale);
        format!("{sign}{whole}.{fraction}")
    }
}

impl fmt::Display for BigDecimal {
    /// Writes what `toString` returns, with an exponent where Java uses one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.scale == 0 {
            return write!(f, "{}", self.unscaled);
        }
        let digits = self.unscaled.magnitude().to_string();
        let exponent = digits.len() as i64 - 1 - i64::from(self.scale);
        if self.scale > 0 && exponent >= -6 {
            return f.write_str(&self.with_point());
        }
        if self.signum() < 0 {
            f.write_str("-")?;
        }
        f.write_str(&digits[..1])?;
        if digits.len() > 1 {
            write!(f, ".{}", &digits[1..])?;
        }
        if exponent != 0 {
            write!(f, "E{exponent:+}")?;
        }
        Ok(())
    }
}

impl From<BigInt> for BigDecimal {
    fn from(value: BigInt) -> Self {
        Self::new(value, 0)
    }
}

impl From<i64> for BigDecimal {
    fn from(value: i64) -> Self {
        Self::new(value, 0)
    }
}

/// `base` to the power of `exponent`, refusing results that would not fit in
/// memory.
pub fn power(base: &BigInt, exponent: u32) -> Result<BigInt, DecimalError> {
    let bits = base.bits().saturating_mul(exponent.into());
    // 0, 1 and -1 stay small.
    if base.bits() > 1 && bits > MAX_DIGITS as u64 * 3 {
        return Err(TooLarge);
    }
    if base.bits() <= 1 {
        let negative = base.sign() == Sign::Minus && exponent.is_multiple_of(2);
        return Ok(match exponent {
            0 => BigInt::from(1),
            _ if negative => -base,
            _ => base.clone(),
        });
    }
    Ok(base.pow(exponent))
}

fn ten_to(exponent: i64) -> Result<BigInt, DecimalError> {
    if exponent > MAX_DIGITS {
        return Err(TooLarge);
    }
    Ok(BigInt::from(10).pow(exponent as u32))
}

fn checked_scale(scale: i64) -> Result<i32, DecimalError> {
    i32::try_from(scale).map_err(|_| Arithmetic(if scale > 0 { "Underflow" } else { "Overflow" }))
}

fn saturated_scale(scale: i64) -> i32 {
    scale.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

fn digit_count(value: &BigInt) -> usize {
    // Most numbers are small, and those are cheap to count.
    match u64::try_from(value.magnitude().clone()) {
        Ok(small) => small.checked_ilog10().unwrap_or(0) as usize + 1,
        Err(_) => value.magnitude().to_string().len(),
    }
}

/// The quotient, rounded in the way that one of [`ROUNDING_MODES`] names.
fn divide_rounded(
    numerator: &BigInt,
    denominator: &BigInt,
    mode: &str,
) -> Result<BigInt, DecimalError> {
    let quotient = numerator / denominator;
    let remainder = numerator % denominator;
    if remainder == BigInt::ZERO {
        return Ok(quotient);
    }
    let is_negative = (numerator.sign() == Sign::Minus) != (denominator.sign() == Sign::Minus);
    let half = (remainder.magnitude() * 2u32).cmp(denominator.magnitude());
    let away_from_zero = match mode {
        "UP" => true,
        "DOWN" => false,
        "CEILING" => !is_negative,
        "FLOOR" => is_negative,
        "HALF_UP" => half.is_ge(),
        "HALF_DOWN" => half.is_gt(),
        "HALF_EVEN" => half.is_gt() || half.is_eq() && quotient.bit(0),
        _ => return Err(Arithmetic("Rounding necessary")),
    };
    Ok(match (away_from_zero, is_negative) {
        (false, _) => quotient,
        (true, false) => quotient + 1,
        (true, true) => quotient - 1,
    })
}

fn gcd(mut a: BigInt, mut b: BigInt) -> BigInt {
    while b != BigInt::ZERO {
        (a, b) = (b.clone(), a % b);
    }
    a.magnitude().clone().into()
}

/// Divides `value` by `factor` as often as possible, and counts that.
fn remove_factor(value: &mut BigInt, factor: u32) -> u32 {
    let factor = BigInt::from(factor);
    let mut count = 0;
    while &*value % &factor == BigInt::ZERO {
        *value /= &factor;
        count += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str) -> BigDecimal {
        BigDecimal::parse(text).expect(text)
    }

    /// Applies an operator and prints the result.
    fn calc(a: &str, op: char, b: &str) -> String {
        let (a, b) = (n(a), n(b));
        let result = match op {
            '+' => a.add(&b),
            '-' => a.subtract(&b),
            '*' => a.multiply(&b),
            '/' => a.divide(&b),
            _ => a.remainder(&b),
        };
        result.map_or_else(
            |e| match e {
                Arithmetic(message) => message.to_owned(),
                TooLarge => "too large".into(),
            },
            |r| r.to_string(),
        )
    }

    #[test]
    fn prints_like_java() {
        for (text, printed) in [
            ("0.000001", "0.000001"),
            ("0.0000001", "1E-7"),
            ("1e3", "1E+3"),
            ("-1.0e10", "-1.0E+10"),
            ("100e0", "100"),
            ("0.00", "0.00"),
            ("0e5", "0E+5"),
            ("0e-10", "0E-10"),
            (".5", "0.5"),
            ("-0.05", "-0.05"),
            ("5.", "5"),
        ] {
            assert_eq!(n(text).to_string(), printed);
        }
        for bad in ["", ".", "1.2.3", "a", "1e", "- 1", "1 "] {
            assert_eq!(BigDecimal::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn divides_like_groovy() {
        for (a, b, quotient) in [
            ("1", "3", "0.3333333333"),
            ("2", "3.00000", "0.6666666667"),
            ("10", "4", "2.5"),
            ("10", "5", "2"),
            ("1", "8", "0.125"),
            ("1.00", "2.0", "0.5"),
            ("100", "3", "33.3333333333"),
            ("1000000000000", "7", "142857142857.1428571429"),
            ("1", "3000000000000", "0E-10"),
            ("1E-20", "3", "0E-20"),
            ("1E+20", "3", "3.3333333333E+19"),
            (
                "1.23456789012345678901234567890",
                "7",
                "0.17636684144620811271604938270",
            ),
            ("0", "5", "0"),
            ("0.00", "5", "0.00"),
            ("0", "5.00", "0E+2"),
            ("-1", "3", "-0.3333333333"),
            ("1", "0", "Division by zero"),
            ("0.0", "0.0", "Division undefined"),
        ] {
            assert_eq!(calc(a, '/', b), quotient, "{a} / {b}");
        }
    }

    #[test]
    fn calculates() {
        assert_eq!(calc("1.10", '+', "2"), "3.10");
        assert_eq!(calc("1.10", '-', "1.10"), "0.00");
        assert_eq!(calc("3", '*', "1.10"), "3.30");
        assert_eq!(calc("1e3", '+', "1"), "1001");
        assert_eq!(calc("-5.5", '%', "2"), "-1.5");
        assert_eq!(calc("100", '%', "0.3"), "0.1");
        assert_eq!(calc("1E+5", '%', "7"), "5");
        assert_eq!(n("2.0").pow(3).map(|p| p.to_string()), Ok("8.000".into()));
        assert_eq!(n("-1").pow(3), Ok(n("-1")));
        assert_eq!(n("-1").pow(4), Ok(n("1")));
    }

    #[test]
    fn rounds_half_up() {
        let round = |text, scale| n(text).round_to_scale(scale).map(|r| r.to_string());
        assert_eq!(round("2.5", 0), Ok("3".into()));
        assert_eq!(round("-2.5", 0), Ok("-3".into()));
        assert_eq!(round("2.449", 1), Ok("2.4".into()));
        assert_eq!(round("1.5", 3), Ok("1.500".into()));
        assert_eq!(round("15", -1), Ok("2E+1".into()));
        assert_eq!(round("0.4", -5), Ok("0E+5".into()));
        assert_eq!(round("9.99", 1), Ok("10.0".into()));
    }

    #[test]
    fn rounds_in_every_mode() {
        let round = |text: &str, scale| {
            ROUNDING_MODES.map(|mode| match n(text).with_scale(scale, mode) {
                Ok(rounded) => rounded.to_string(),
                Err(_) => "-".into(),
            })
        };
        assert_eq!(round("2.5", 0), ["3", "2", "3", "2", "3", "2", "2", "-"]);
        assert_eq!(
            round("-5.5", 0),
            ["-6", "-5", "-5", "-6", "-6", "-5", "-6", "-"]
        );
        assert_eq!(round("0.001", 1)[..4], ["0.1", "0.0", "0.1", "0.0"]);
        assert_eq!(round("3.0", 0), ["3"; 8]);
    }

    #[test]
    fn compares_by_value() {
        assert_eq!(n("1.0").compare(&n("1.00")), Ordering::Equal);
        assert_ne!(n("1.0"), n("1.00"));
        assert_eq!(n("-2").compare(&n("1")), Ordering::Less);
        assert_eq!(n("-20").compare(&n("-3")), Ordering::Less);
        assert_eq!(n("1e2000000000").compare(&n("1")), Ordering::Greater);
        assert_eq!(n("0.0").compare(&n("0e9")), Ordering::Equal);
    }

    #[test]
    fn refuses_results_that_do_not_fit_in_memory() {
        assert_eq!(calc("1e2000000000", '+', "1"), "too large");
        assert_eq!(n("7").pow(999_999_999), Err(TooLarge));
    }

    #[test]
    fn converts() {
        assert_eq!(n("3.99").to_integer(), Ok(3.into()));
        assert_eq!(n("-3.99").to_integer(), Ok((-3).into()));
        assert_eq!(n("1e3").to_integer(), Ok(1000.into()));
        assert_eq!(n("1e-2000000000").to_integer(), Ok(0.into()));
        assert_eq!(n("0.1").to_double(), 0.1);
        assert_eq!(n("1e400").to_double(), f64::INFINITY);
        assert_eq!(n("1.500").strip_trailing_zeros().to_string(), "1.5");
        assert_eq!(n("100").strip_trailing_zeros().to_string(), "1E+2");
        assert_eq!(n("1E+3").to_plain_string(), Ok("1000".into()));
        assert_eq!(n("1E-8").to_plain_string(), Ok("0.00000001".into()));
    }
}
