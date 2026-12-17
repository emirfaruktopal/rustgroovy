//! How Java prints `double` and `float`.

/// What `Double.toString` returns.
pub fn double_to_string(value: f64) -> String {
    format(value.abs(), value.is_sign_negative(), |text| {
        text.parse() == Ok(value.abs())
    })
}

/// What `Float.toString` returns.
pub fn float_to_string(value: f32) -> String {
    format(value.abs(), value.is_sign_negative(), |text| {
        text.parse() == Ok(value.abs())
    })
}

fn format<F>(value: F, negative: bool, is_same: impl Fn(&str) -> bool) -> String
where
    F: std::fmt::LowerExp + Into<f64> + Copy,
{
    let wide: f64 = value.into();
    let sign = if negative { "-" } else { "" };
    if wide.is_nan() {
        return "NaN".into();
    }
    if wide.is_infinite() {
        return format!("{sign}Infinity");
    }
    if wide == 0.0 {
        return format!("{sign}0.0");
    }

    // Both languages print the shortest digits that identify the value. Java
    // prints at least two digits, and then picks the closest two.
    let shortest = format!("{value:e}");
    let closest = format!("{value:.1e}");
    let scientific = if !shortest.contains('.') && is_same(&closest) {
        closest
    } else {
        shortest
    };
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return scientific;
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits = mantissa.replace('.', "");
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let or_zero = |text: &str| if text.is_empty() { "0" } else { text }.to_owned();

    if (-3..7).contains(&exponent) {
        if exponent < 0 {
            let zeros = "0".repeat(exponent.unsigned_abs() as usize - 1);
            return format!("{sign}0.{zeros}{digits}");
        }
        let point = exponent as usize + 1;
        let padded = format!("{digits:0<point$}");
        let (whole, fraction) = padded.split_at(point);
        return format!("{sign}{whole}.{}", or_zero(fraction));
    }
    format!(
        "{sign}{}.{}E{exponent}",
        &digits[..1],
        or_zero(&digits[1..])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_doubles_like_java() {
        for (value, text) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-1.5, "-1.5"),
            (100.0, "100.0"),
            (9_999_999.0, "9999999.0"),
            (1e7, "1.0E7"),
            (123_456_789.0, "1.23456789E8"),
            (0.001, "0.001"),
            (0.000_1, "1.0E-4"),
            (0.012_5, "0.0125"),
            (1e23, "1.0E23"),
            (2e-323, "2.0E-323"),
            (4.9e-324, "4.9E-324"),
            (f64::MAX, "1.7976931348623157E308"),
            (1.0 / 3.0, "0.3333333333333333"),
            (f64::NAN, "NaN"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            assert_eq!(double_to_string(value), text);
        }
    }

    #[test]
    fn prints_floats_like_java() {
        for (value, text) in [
            (0.1, "0.1"),
            (1.1, "1.1"),
            (16_777_216.0, "1.6777216E7"),
            (1.4e-45, "1.4E-45"),
            (f32::MAX, "3.4028235E38"),
            (1e10, "1.0E10"),
        ] {
            assert_eq!(float_to_string(value), text);
        }
    }
}
