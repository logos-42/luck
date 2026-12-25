use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Exact rational number (i128 numerator/denominator, normalized, den > 0).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fraction {
    pub num: i128,
    pub den: i128,
}

impl Default for Fraction {
    fn default() -> Self {
        Self { num: 0, den: 1 }
    }
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    if a == 0 { 1 } else { a }
}

impl Fraction {
    pub fn new(num: i128, den: i128) -> Result<Self, String> {
        if den == 0 {
            return Err("division by zero".to_string());
        }
        if num == 0 {
            return Ok(Self { num: 0, den: 1 });
        }
        let sign = if den < 0 { -1 } else { 1 };
        let g = gcd(num, den);
        Ok(Self {
            num: sign * (num / g),
            den: sign.abs() * (den / g).abs(),
        })
    }

    pub fn from_i128(n: i128) -> Self {
        Self { num: n, den: 1 }
    }

    pub fn zero() -> Self {
        Self { num: 0, den: 1 }
    }

    pub fn one() -> Self {
        Self { num: 1, den: 1 }
    }

    pub fn is_zero(self) -> bool {
        self.num == 0
    }

    pub fn abs(self) -> Self {
        Self { num: self.num.abs(), den: self.den }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("empty number".to_string());
        }
        let (neg, body) = if let Some(rest) = text.strip_prefix('-') {
            (true, rest)
        } else if let Some(rest) = text.strip_prefix('+') {
            (false, rest)
        } else {
            (false, text)
        };
        let value = if let Some((a, b)) = body.split_once('/') {
            let n: i128 = a.parse().map_err(|_| format!("bad number {text:?}"))?;
            let d: i128 = b.parse().map_err(|_| format!("bad number {text:?}"))?;
            if d == 0 {
                return Err("division by zero in number literal".to_string());
            }
            Self::new(n, d)?
        } else if let Some((a, b)) = body.split_once('.') {
            let int_part: i128 = if a.is_empty() { 0 } else { a.parse().map_err(|_| format!("bad number {text:?}"))? };
            let frac_digits = b.len();
            let frac_part: i128 = if b.is_empty() { 0 } else { b.parse().map_err(|_| format!("bad number {text:?}"))? };
            let scale = 10i128
                .checked_pow(frac_digits as u32)
                .ok_or_else(|| format!("number too precise: {text:?}"))?;
            Self::new(int_part * scale + frac_part, scale)?
        } else {
            let n: i128 = body.parse().map_err(|_| format!("bad number {text:?}"))?;
            Self::from_i128(n)
        };
        Ok(if neg { -value } else { value })
    }

    /// Exact display: integer, terminating decimal, or reduced fraction.
    pub fn display_exact(self) -> String {
        if self.den == 1 {
            return self.num.to_string();
        }
        let mut d = self.den;
        let mut twos = 0u32;
        let mut fives = 0u32;
        while d % 2 == 0 {
            d /= 2;
            twos += 1;
        }
        while d % 5 == 0 {
            d /= 5;
            fives += 1;
        }
        if d == 1 {
            let scale = twos.max(fives);
            if let Some(factor) = 10i128.checked_pow(scale) {
                let sign = if self.num < 0 { "-" } else { "" };
                let scaled = self.num.abs().checked_mul(factor).unwrap_or(i128::MAX) / self.den;
                let digits = scaled.to_string();
                if scale == 0 {
                    return format!("{sign}{digits}");
                }
                let mut padded = digits;
                while padded.len() <= scale as usize {
                    padded.insert(0, '0');
                }
                let split = padded.len() - scale as usize;
                let (int_part, frac_part) = padded.split_at(split);
                let frac_trimmed = frac_part.trim_end_matches('0');
                if frac_trimmed.is_empty() {
                    return format!("{sign}{int_part}");
                }
                return format!("{sign}{int_part}.{frac_trimmed}");
            }
        }
        format!("{}/{}", self.num, self.den)
    }
}

impl fmt::Display for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_exact())
    }
}

impl fmt::Debug for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_exact())
    }
}

impl Add for Fraction {
    type Output = Fraction;
    fn add(self, rhs: Fraction) -> Fraction {
        Fraction::new(self.num * rhs.den + rhs.num * self.den, self.den * rhs.den).unwrap()
    }
}

impl Sub for Fraction {
    type Output = Fraction;
    fn sub(self, rhs: Fraction) -> Fraction {
        Fraction::new(self.num * rhs.den - rhs.num * self.den, self.den * rhs.den).unwrap()
    }
}

impl Mul for Fraction {
    type Output = Fraction;
    fn mul(self, rhs: Fraction) -> Fraction {
        Fraction::new(self.num * rhs.num, self.den * rhs.den).unwrap()
    }
}

impl Div for Fraction {
    type Output = Fraction;
    fn div(self, rhs: Fraction) -> Fraction {
        assert!(rhs.num != 0, "division by zero");
        Fraction::new(self.num * rhs.den, self.den * rhs.num).unwrap()
    }
}

impl Neg for Fraction {
    type Output = Fraction;
    fn neg(self) -> Fraction {
        Fraction { num: -self.num, den: self.den }
    }
}

impl PartialOrd for Fraction {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Fraction {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.num * other.den).cmp(&(other.num * self.den))
    }
}
