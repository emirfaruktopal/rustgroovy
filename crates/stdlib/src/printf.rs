//! Java's `Formatter` behind `String.format`, `sprintf` and `printf`, with the
//! symbols of `en_US`, where the conformance cases are recorded.

use num_bigint::{BigInt, Sign};
use rustgroovy_runtime::{
    Class, Fault, Host, Object, Result, Value, class_name, double_to_string, items_of, java_hash,
    to_java_text, to_text,
};

/// `sprintf(format, args)` and `printf`: a single list or array holds the
/// values.
pub fn sprintf(host: &mut dyn Host, format: Value, args: &[Value]) -> Result<String> {
    let format = to_text(host, format)?.to_output();
    match *args {
        [Value::Null] => Err(Fault::null_pointer(
            "Cannot invoke \"Object.getClass()\" because \"arg\" is null",
        )),
        [arg]
            if arg.is(host.heap(), Class::List)
                || matches!(host.heap().object(arg), Some(Object::Array(_))) =>
        {
            let items = items_of(host, arg)?;
            java_format(host, &format, &items)
        }
        _ => java_format(host, &format, args),
    }
}

/// `String.format(format, args)`.
pub fn java_format(host: &mut dyn Host, format: &str, args: &[Value]) -> Result<String> {
    let mut parts = Vec::new();
    let mut rest = format;
    while let Some(at) = rest.find('%') {
        parts.push(Part::Text(&rest[..at]));
        let (spec, length) = Spec::parse(&rest[at..])?;
        parts.push(Part::Spec(spec));
        rest = &rest[at + length..];
    }
    parts.push(Part::Text(rest));

    let mut out = String::new();
    let mut ordinary = 0;
    let mut last = None;
    for part in parts {
        let spec = match part {
            Part::Text(text) => {
                out.push_str(text);
                continue;
            }
            Part::Spec(spec) => spec,
        };
        match spec.conversion {
            '%' => out.push_str(&spec.justify("%".to_owned())),
            'n' => out.push_str(if cfg!(windows) { "\r\n" } else { "\n" }),
            _ => {
                let index = match spec.index {
                    Index::Previous => last,
                    Index::At(index) => Some(index),
                    Index::Next => {
                        ordinary += 1;
                        Some(ordinary - 1)
                    }
                };
                let Some(&arg) = index.and_then(|index| args.get(index)) else {
                    let message = format!("Format specifier '{}'", spec.text);
                    return Err(Fault::exception(
                        "java.util.MissingFormatArgumentException",
                        message,
                    ));
                };
                last = index;
                out.push_str(&spec.print(host, arg)?);
            }
        }
    }
    Ok(out)
}

enum Part<'f> {
    Text(&'f str),
    Spec(Spec),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Index {
    Next,
    At(usize),
    Previous,
}

/// A format specifier such as `%-8.2f`.
struct Spec {
    /// How Java names it in messages.
    text: String,
    index: Index,
    flags: String,
    width: Option<usize>,
    precision: Option<usize>,
    /// In lower case; `upper` tells the upper case one.
    conversion: char,
    upper: bool,
}

impl Spec {
    /// Parses the specifier at the start of `text`, which starts with `%`,
    /// and returns it with its length.
    fn parse(text: &str) -> Result<(Self, usize)> {
        let bytes = text.as_bytes();
        let mut at = 1;
        let digits = |at: &mut usize| {
            let start = *at;
            while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
                *at += 1;
            }
            (start < *at).then(|| text[start..*at].parse::<usize>().ok())
        };
        let mut index = Index::Next;
        let before_index = at;
        match digits(&mut at) {
            Some(number) if bytes.get(at) == Some(&b'$') => {
                at += 1;
                match number {
                    Some(number) if number > 0 => index = Index::At(number - 1),
                    _ => return unsupported(text, at),
                }
            }
            _ => at = before_index,
        }
        let mut flags = String::new();
        while let Some(&flag) = bytes.get(at).filter(|b| b"-#+ 0,(<".contains(b)) {
            if flags.contains(flag as char) {
                return unsupported(text, at + 1);
            }
            flags.push(flag as char);
            at += 1;
        }
        if flags.contains('<') {
            index = Index::Previous;
        }
        let width = match digits(&mut at) {
            Some(Some(width)) => Some(width),
            Some(None) => return unsupported(text, at),
            None => None,
        };
        let mut precision = None;
        if bytes.get(at) == Some(&b'.') {
            at += 1;
            match digits(&mut at) {
                Some(Some(digits)) => precision = Some(digits),
                _ => return unsupported(text, at),
            }
        }
        let Some(&letter) = bytes.get(at) else {
            if at == 1 {
                return Err(Fault::exception(
                    "java.util.UnknownFormatConversionException",
                    "Conversion = '%'",
                ));
            }
            return unsupported(text, at);
        };
        let letter = letter as char;
        at += 1;
        let conversion = letter.to_ascii_lowercase();
        let upper = letter.is_ascii_uppercase();
        match letter {
            'b' | 'B' | 'h' | 'H' | 's' | 'S' | 'c' | 'C' | 'd' | 'o' | 'x' | 'X' | 'e' | 'E'
            | 'f' | 'g' | 'G' | '%' | 'n' => {}
            'a' | 'A' | 't' | 'T' => return unsupported(text, at),
            _ if letter.is_ascii_alphabetic() => {
                return Err(Fault::exception(
                    "java.util.UnknownFormatConversionException",
                    format!("Conversion = '{letter}'"),
                ));
            }
            _ => return unsupported(text, at),
        }
        let mut name = String::from("%");
        name.extend("-#+ 0,(<".chars().filter(|flag| flags.contains(*flag)));
        if let Index::At(index) = index {
            name += &format!("{}$", index + 1);
        }
        if let Some(width) = width {
            name += &width.to_string();
        }
        if let Some(precision) = precision {
            name += &format!(".{precision}");
        }
        name.push(letter);
        let spec = Self {
            text: name,
            index,
            flags,
            width,
            precision,
            conversion,
            upper,
        };
        if !spec.is_valid() {
            return unsupported(text, at);
        }
        Ok((spec, at))
    }

    /// Whether Java accepts the flags, width and precision. What it does not
    /// accept is refused here rather than given Java's exact message.
    fn is_valid(&self) -> bool {
        let (allowed, takes_precision) = match self.conversion {
            'b' | 'h' | 's' => ("-<", true),
            'c' => ("-<", false),
            'd' => ("-+ 0,(<", false),
            'o' | 'x' => ("-#+ 0(<", false),
            'e' => ("-#+ 0(<", true),
            'f' => ("-#+ 0,(<", true),
            'g' => ("-+ 0,(<", true),
            '%' => ("-", false),
            _ => ("", false),
        };
        let has = |flag| self.flags.contains(flag);
        self.flags.chars().all(|flag| allowed.contains(flag))
            && (takes_precision || self.precision.is_none())
            && !(self.conversion == 'n' && self.width.is_some())
            && (self.width.is_some() || !(has('-') || has('0')))
            && !(has('-') && has('0'))
            && !(has('+') && has(' '))
    }

    fn print(&self, host: &mut dyn Host, arg: Value) -> Result<String> {
        if arg == Value::Null && self.conversion != 'b' {
            return Ok(self.justify(self.cased(self.truncated("null".to_owned()))));
        }
        let text = match self.conversion {
            'b' => {
                self.truncated((!matches!(arg, Value::Null | Value::Boolean(false))).to_string())
            }
            'h' => self.truncated(format!("{:x}", java_hash(host, arg)? as u32)),
            's' => self.truncated(to_java_text(host, arg)?.to_output()),
            'c' => self.character(host, arg)?,
            'd' | 'o' | 'x' => return self.integer(host, arg),
            _ => return self.decimal(host, arg),
        };
        Ok(self.justify(self.cased(text)))
    }

    fn character(&self, host: &dyn Host, arg: Value) -> Result<String> {
        let point = match arg {
            Value::Character(unit) => u32::from(unit),
            Value::Byte(n) => u32::try_from(n).unwrap_or(u32::MAX),
            Value::Short(n) => u32::try_from(n).unwrap_or(u32::MAX),
            Value::Integer(n) => u32::try_from(n).unwrap_or(u32::MAX),
            _ => return Err(self.mismatch(host, arg)),
        };
        match char::from_u32(point) {
            Some(letter) => Ok(letter.to_string()),
            None => Err(Fault::unsupported(format!(
                "the format {} for this code point",
                self.text
            ))),
        }
    }

    fn integer(&self, host: &dyn Host, arg: Value) -> Result<String> {
        let (value, bits): (BigInt, Option<u32>) = match arg {
            Value::Byte(n) => (n.into(), Some(8)),
            Value::Short(n) => (n.into(), Some(16)),
            Value::Integer(n) => (n.into(), Some(32)),
            Value::Long(n) => (n.into(), Some(64)),
            _ => match host.heap().object(arg) {
                Some(Object::BigInteger(n)) => (n.clone(), None),
                _ => return Err(self.mismatch(host, arg)),
            },
        };
        if self.conversion == 'd' {
            let negative = value.sign() == Sign::Minus;
            let digits = value.magnitude().to_string();
            return Ok(self.justify(self.number(negative, &digits, "")));
        }
        let radix = if self.conversion == 'o' { 8 } else { 16 };
        let prefix = match (self.flags.contains('#'), radix) {
            (false, _) => "",
            (true, 8) => "0",
            (true, _) => "0x",
        };
        let negative = value.sign() == Sign::Minus;
        let padded = match bits {
            // Java shows the bits of a negative primitive as unsigned.
            Some(bits) => {
                if self.flags.chars().any(|flag| "+ (".contains(flag)) {
                    return unsupported(&self.text, self.text.len());
                }
                let unsigned = if negative {
                    value + (BigInt::from(1) << bits)
                } else {
                    value
                };
                self.zero_padded(prefix, unsigned.to_str_radix(radix), "")
            }
            None => {
                let (sign, end) = self.signs(negative);
                let digits = value.magnitude().to_str_radix(radix);
                self.zero_padded(&format!("{sign}{prefix}"), digits, end)
            }
        };
        Ok(self.justify(self.cased(padded)))
    }

    fn decimal(&self, host: &dyn Host, arg: Value) -> Result<String> {
        let (negative, number) = match arg {
            Value::Double(n) => (n.is_sign_negative(), Decimal::of_double(n)),
            Value::Float(n) => (n.is_sign_negative(), Decimal::of_double(f64::from(n))),
            _ => match host.heap().object(arg) {
                Some(Object::BigDecimal(n)) => (
                    n.signum() < 0,
                    Some(Decimal::new(
                        n.unscaled().magnitude().to_string(),
                        i64::from(n.scale()),
                    )),
                ),
                _ => return Err(self.mismatch(host, arg)),
            },
        };
        let is_double = !matches!(arg, Value::Object(_));
        let Some(number) = number else {
            return Ok(self.not_finite(arg));
        };
        let precision = self.precision.unwrap_or(6);
        let (body, exponent) = match self.conversion {
            'f' => (
                number.fixed(precision, self.flags.contains('#')),
                String::new(),
            ),
            'e' => number.scientific(precision, self.flags.contains('#')),
            _ => {
                let precision = precision.max(1);
                let rounded = number.round_to(precision as i64);
                let exponent = rounded.point - 1;
                let fixed = if rounded.is_zero() {
                    is_double || rounded.point == 1
                } else {
                    (-4..precision as i64).contains(&exponent)
                };
                if fixed {
                    let after = precision as i64 - if rounded.is_zero() { 1 } else { exponent + 1 };
                    (rounded.fixed(after.max(0) as usize, false), String::new())
                } else {
                    rounded.scientific(precision - 1, false)
                }
            }
        };
        Ok(self.justify(self.cased(self.number(negative, &body, &exponent))))
    }

    /// `NaN` and the infinities, which Java pads with spaces only.
    fn not_finite(&self, arg: Value) -> String {
        let value = match arg {
            Value::Float(n) => f64::from(n),
            Value::Double(n) => n,
            _ => f64::NAN,
        };
        if value.is_nan() {
            return self.justify(self.cased("NaN".to_owned()));
        }
        let (sign, end) = self.signs(value < 0.0);
        self.justify(self.cased(format!("{sign}Infinity{end}")))
    }

    /// The signs before and after a number.
    fn signs(&self, negative: bool) -> (&'static str, &'static str) {
        match (negative, self.flags.contains('(')) {
            (true, true) => ("(", ")"),
            (true, false) => ("-", ""),
            (false, _) if self.flags.contains('+') => ("+", ""),
            (false, _) if self.flags.contains(' ') => (" ", ""),
            (false, _) => ("", ""),
        }
    }

    /// A decimal number with its signs, groups and zeros; `body` has the
    /// digits and the point, `exponent` follows them.
    fn number(&self, negative: bool, body: &str, exponent: &str) -> String {
        let (sign, end) = self.signs(negative);
        let body = if self.flags.contains(',') {
            let (whole, fraction) = body.split_at(body.find('.').unwrap_or(body.len()));
            format!("{}{fraction}", grouped(whole))
        } else {
            body.to_owned()
        };
        self.zero_padded(sign, body, &format!("{exponent}{end}"))
    }

    /// `before`, `digits` and `after`, with zeros after `before` up to the
    /// width if the flags ask for them.
    fn zero_padded(&self, before: &str, digits: String, after: &str) -> String {
        let length = before.chars().count() + digits.chars().count() + after.chars().count();
        let zeros = match self.width {
            Some(width) if self.flags.contains('0') => width.saturating_sub(length),
            _ => 0,
        };
        format!("{before}{}{digits}{after}", "0".repeat(zeros))
    }

    fn truncated(&self, text: String) -> String {
        match self.precision {
            Some(precision) => text.chars().take(precision).collect(),
            None => text,
        }
    }

    fn cased(&self, text: String) -> String {
        if self.upper {
            text.to_uppercase()
        } else {
            text
        }
    }

    fn justify(&self, text: String) -> String {
        let length = text.chars().count();
        let spaces = " ".repeat(self.width.unwrap_or(0).saturating_sub(length));
        if self.flags.contains('-') {
            text + &spaces
        } else {
            spaces + &text
        }
    }

    fn mismatch(&self, host: &dyn Host, arg: Value) -> Box<Fault> {
        let message = format!("{} != {}", self.conversion, class_name(host, arg));
        Fault::exception("java.util.IllegalFormatConversionException", message)
    }
}

/// The digits of a number that is not negative: `0.d1 d2 ... × 10^point`.
/// Zero keeps its single digit, so that its point still tells its scale.
#[derive(Debug, Clone)]
struct Decimal {
    digits: Vec<u8>,
    point: i64,
}

impl Decimal {
    /// The number with these digits and scale, like a `BigDecimal`.
    fn new(digits: String, scale: i64) -> Self {
        let digits: Vec<u8> = digits.bytes().map(|digit| digit - b'0').collect();
        let point = digits.len() as i64 - scale;
        Self { digits, point }
    }

    /// The shortest digits of a double, which Java rounds; `None` for `NaN`
    /// and the infinities.
    fn of_double(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let text = double_to_string(value.abs());
        let (mantissa, exponent) = match text.split_once('E') {
            Some((mantissa, exponent)) => (mantissa, exponent.parse::<i64>().ok()?),
            None => (text.as_str(), 0),
        };
        let (whole, fraction) = mantissa.split_once('.')?;
        let mut digits: Vec<u8> = format!("{whole}{fraction}")
            .bytes()
            .map(|digit| digit - b'0')
            .collect();
        let mut point = whole.len() as i64 + exponent;
        while digits.len() > 1 && digits[0] == 0 {
            digits.remove(0);
            point -= 1;
        }
        while digits.len() > 1 && digits.last() == Some(&0) {
            digits.pop();
        }
        if digits == [0] {
            point = 1;
        }
        Some(Self { digits, point })
    }

    fn is_zero(&self) -> bool {
        self.digits.iter().all(|&digit| digit == 0)
    }

    /// Rounds half up so that `kept` digits stay.
    fn round_to(&self, kept: i64) -> Self {
        if self.is_zero() || kept >= self.digits.len() as i64 {
            return self.clone();
        }
        if kept < 0 {
            return Self {
                digits: vec![0],
                point: self.point - kept,
            };
        }
        let kept = kept as usize;
        let mut digits = self.digits[..kept].to_vec();
        let mut point = self.point;
        if self.digits[kept] >= 5 {
            let mut at = kept;
            loop {
                if at == 0 {
                    digits.insert(0, 1);
                    point += 1;
                    break;
                }
                at -= 1;
                if digits[at] == 9 {
                    digits[at] = 0;
                } else {
                    digits[at] += 1;
                    break;
                }
            }
        }
        if digits.is_empty() {
            digits.push(0);
        }
        Self { digits, point }
    }

    /// The digits from index `from` to `to`, with zeros outside of them.
    fn digits_between(&self, from: i64, to: i64) -> String {
        (from..to)
            .map(|at| {
                let digit = usize::try_from(at).ok().and_then(|at| self.digits.get(at));
                char::from(b'0' + digit.copied().unwrap_or(0))
            })
            .collect()
    }

    /// `%f`: the number with `decimals` digits after the point.
    fn fixed(&self, decimals: usize, dot: bool) -> String {
        let rounded = self.round_to(self.point + decimals as i64);
        let point = rounded.point;
        let whole = if point > 0 {
            rounded.digits_between(0, point)
        } else {
            "0".to_owned()
        };
        let fraction = rounded.digits_between(point, point + decimals as i64);
        if decimals > 0 || dot {
            format!("{whole}.{fraction}")
        } else {
            whole
        }
    }

    /// `%e`: one digit, the point, `decimals` digits and the exponent.
    fn scientific(&self, decimals: usize, dot: bool) -> (String, String) {
        let rounded = self.round_to(decimals as i64 + 1);
        let exponent = rounded.point - 1;
        let first = char::from(b'0' + rounded.digits[0]);
        let rest = rounded.digits_between(1, decimals as i64 + 1);
        let body = if decimals > 0 || dot {
            format!("{first}.{rest}")
        } else {
            first.to_string()
        };
        let sign = if exponent < 0 { '-' } else { '+' };
        (body, format!("e{sign}{:02}", exponent.abs()))
    }
}

/// Digits in groups of three, as `en_US` writes them.
fn grouped(digits: &str) -> String {
    let mut out = String::new();
    for (number, digit) in digits.chars().enumerate() {
        if number > 0 && (digits.len() - number).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn unsupported<T>(text: &str, length: usize) -> Result<T> {
    let spec = text.get(..length).unwrap_or(text);
    Err(Fault::unsupported(format!("the format {spec}")))
}
