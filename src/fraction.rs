use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

// ───────────────────────────── 任意精度无符号整数 ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
struct BigUint {
    // 小端序的 2^32 进制肢；不保留末尾零肢。
    limbs: Vec<u32>,
}

impl BigUint {
    fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    fn one() -> Self {
        Self { limbs: vec![1] }
    }

    fn from_u64(mut n: u64) -> Self {
        let mut limbs = Vec::new();
        while n > 0 {
            limbs.push((n & 0xffff_ffff) as u32);
            n >>= 32;
        }
        Self { limbs }
    }

    fn from_u128(mut n: u128) -> Self {
        let mut limbs = Vec::new();
        while n > 0 {
            limbs.push((n & 0xffff_ffff) as u32);
            n >>= 32;
        }
        Self { limbs }
    }

    fn normalize(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    fn is_even(&self) -> bool {
        self.limbs.first().map(|l| l & 1 == 0).unwrap_or(true)
    }

    fn cmp_ref(&self, rhs: &Self) -> Ordering {
        if self.limbs.len() != rhs.limbs.len() {
            return self.limbs.len().cmp(&rhs.limbs.len());
        }
        for i in (0..self.limbs.len()).rev() {
            match self.limbs[i].cmp(&rhs.limbs[i]) {
                Ordering::Equal => {}
                ord => return ord,
            }
        }
        Ordering::Equal
    }

    fn add_ref(&self, rhs: &Self) -> Self {
        let n = self.limbs.len().max(rhs.limbs.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry: u64 = 0;
        for i in 0..n {
            let a = self.limbs.get(i).copied().unwrap_or(0) as u64;
            let b = rhs.limbs.get(i).copied().unwrap_or(0) as u64;
            let s = a + b + carry;
            out.push((s & 0xffff_ffff) as u32);
            carry = s >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        let mut r = Self { limbs: out };
        r.normalize();
        r
    }

    fn sub_ref(&self, rhs: &Self) -> Self {
        debug_assert!(self.cmp_ref(rhs) != Ordering::Less);
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow: i64 = 0;
        for i in 0..self.limbs.len() {
            let a = self.limbs[i] as i64;
            let b = rhs.limbs.get(i).copied().unwrap_or(0) as i64;
            let mut d = a - b - borrow;
            if d < 0 {
                d += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(d as u32);
        }
        let mut r = Self { limbs: out };
        r.normalize();
        r
    }

    fn mul_ref(&self, rhs: &Self) -> Self {
        if self.is_zero() || rhs.is_zero() {
            return Self::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + rhs.limbs.len()];
        for i in 0..self.limbs.len() {
            let a = self.limbs[i] as u64;
            let mut carry: u64 = 0;
            for j in 0..rhs.limbs.len() {
                let idx = i + j;
                let cur = out[idx] as u64 + a * rhs.limbs[j] as u64 + carry;
                out[idx] = (cur & 0xffff_ffff) as u32;
                carry = cur >> 32;
            }
            let mut idx = i + rhs.limbs.len();
            while carry > 0 {
                let cur = out[idx] as u64 + carry;
                out[idx] = (cur & 0xffff_ffff) as u32;
                carry = cur >> 32;
                idx += 1;
            }
        }
        let mut r = Self { limbs: out };
        r.normalize();
        r
    }

    fn shl_bits(&self, bits: usize) -> Self {
        if self.is_zero() || bits == 0 {
            return self.clone();
        }
        let limb_shift = bits / 32;
        let bit_shift = bits % 32;
        let mut out = vec![0u32; self.limbs.len() + limb_shift + 1];
        let mut carry: u64 = 0;
        for (i, &limb) in self.limbs.iter().enumerate() {
            let cur = ((limb as u64) << bit_shift) | carry;
            out[i + limb_shift] = (cur & 0xffff_ffff) as u32;
            carry = cur >> 32;
        }
        out[self.limbs.len() + limb_shift] = carry as u32;
        let mut r = Self { limbs: out };
        r.normalize();
        r
    }

    fn shr_bits(&self, bits: usize) -> Self {
        if self.is_zero() || bits == 0 {
            return self.clone();
        }
        let limb_shift = bits / 32;
        if limb_shift >= self.limbs.len() {
            return Self::zero();
        }
        let bit_shift = bits % 32;
        let mut out = vec![0u32; self.limbs.len() - limb_shift];
        if bit_shift == 0 {
            for i in 0..out.len() {
                out[i] = self.limbs[i + limb_shift];
            }
        } else {
            let mut carry: u32 = 0;
            for i in (0..out.len()).rev() {
                let cur = self.limbs[i + limb_shift];
                out[i] = (cur >> bit_shift) | carry;
                carry = cur << (32 - bit_shift);
            }
        }
        let mut r = Self { limbs: out };
        r.normalize();
        r
    }

    fn bit_len(&self) -> usize {
        if self.is_zero() {
            0
        } else {
            (self.limbs.len() - 1) * 32 + (32 - self.limbs.last().unwrap().leading_zeros() as usize)
        }
    }

    fn bit(&self, idx: usize) -> bool {
        let limb = idx / 32;
        let off = idx % 32;
        self.limbs.get(limb).map(|l| (l >> off) & 1 == 1).unwrap_or(false)
    }

    fn set_bit(&mut self, idx: usize) {
        let limb = idx / 32;
        let off = idx % 32;
        if self.limbs.len() <= limb {
            self.limbs.resize(limb + 1, 0);
        }
        self.limbs[limb] |= 1u32 << off;
    }

    fn trailing_zeros(&self) -> usize {
        if self.is_zero() {
            return 0;
        }
        for (i, &limb) in self.limbs.iter().enumerate() {
            if limb != 0 {
                return i * 32 + limb.trailing_zeros() as usize;
            }
        }
        0
    }

    fn div_rem_small(&self, d: u32) -> (Self, u32) {
        debug_assert!(d != 0);
        let mut q = vec![0u32; self.limbs.len()];
        let mut rem: u64 = 0;
        for i in (0..self.limbs.len()).rev() {
            let cur = (rem << 32) | self.limbs[i] as u64;
            q[i] = (cur / d as u64) as u32;
            rem = cur % d as u64;
        }
        let mut out = Self { limbs: q };
        out.normalize();
        (out, rem as u32)
    }

    fn mul_small(&self, m: u32) -> Self {
        if self.is_zero() || m == 0 {
            return Self::zero();
        }
        let mut out = Vec::with_capacity(self.limbs.len() + 1);
        let mut carry: u64 = 0;
        for &limb in &self.limbs {
            let cur = limb as u64 * m as u64 + carry;
            out.push((cur & 0xffff_ffff) as u32);
            carry = cur >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        Self { limbs: out }
    }

    fn add_small(&self, a: u32) -> Self {
        if a == 0 {
            return self.clone();
        }
        self.add_ref(&Self::from_u64(a as u64))
    }

    fn div_rem(&self, divisor: &Self) -> (Self, Self) {
        assert!(!divisor.is_zero(), "BigUint division by zero");
        if self.cmp_ref(divisor) == Ordering::Less {
            return (Self::zero(), self.clone());
        }
        let mut q = Self::zero();
        let mut r = Self::zero();
        for i in (0..self.bit_len()).rev() {
            r = r.shl_bits(1);
            if self.bit(i) {
                r.set_bit(0);
            }
            if r.cmp_ref(divisor) != Ordering::Less {
                r = r.sub_ref(divisor);
                q.set_bit(i);
            }
        }
        q.normalize();
        r.normalize();
        (q, r)
    }

    fn gcd(mut a: Self, mut b: Self) -> Self {
        if a.is_zero() {
            return b;
        }
        if b.is_zero() {
            return a;
        }
        let shift = a.trailing_zeros().min(b.trailing_zeros());
        a = a.shr_bits(a.trailing_zeros());
        b = b.shr_bits(b.trailing_zeros());
        loop {
            match a.cmp_ref(&b) {
                Ordering::Equal => break,
                Ordering::Greater => {
                    let t = a;
                    a = b;
                    b = t;
                }
                Ordering::Less => {}
            }
            b = b.sub_ref(&a);
            if !b.is_zero() {
                b = b.shr_bits(b.trailing_zeros());
            }
        }
        a.shl_bits(shift)
    }

    fn sqrt_floor(&self) -> Self {
        if self.is_zero() {
            return Self::zero();
        }
        let bits = self.bit_len();
        let mut x = Self::one().shl_bits((bits + 1) / 2);
        loop {
            let (q, _) = self.div_rem(&x);
            let y = x.add_ref(&q).shr_bits(1);
            if y.cmp_ref(&x) != Ordering::Less {
                return x;
            }
            x = y;
        }
    }

    fn to_decimal(&self) -> String {
        if self.is_zero() {
            return "0".to_string();
        }
        let mut cur = self.clone();
        let mut digits = Vec::new();
        while !cur.is_zero() {
            let (q, r) = cur.div_rem_small(10);
            digits.push((b'0' + r as u8) as char);
            cur = q;
        }
        digits.iter().rev().collect()
    }

    fn parse_decimal(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Err("empty integer".to_string());
        }
        let mut out = Self::zero();
        for ch in text.chars() {
            if !ch.is_ascii_digit() {
                return Err(format!("bad integer {text:?}"));
            }
            out = out.mul_small(10).add_small(ch as u32 - '0' as u32);
        }
        Ok(out)
    }

    fn to_u128(&self) -> Option<u128> {
        if self.limbs.len() > 4 {
            return None;
        }
        let mut out = 0u128;
        for (i, &limb) in self.limbs.iter().enumerate() {
            out |= (limb as u128) << (32 * i);
        }
        Some(out)
    }

    fn to_f64(&self) -> f64 {
        let mut out = 0.0f64;
        for &limb in self.limbs.iter().rev() {
            out = out * 4294967296.0 + limb as f64;
        }
        out
    }

    fn pow10(exp: usize) -> Self {
        let mut out = Self::one();
        for _ in 0..exp {
            out = out.mul_small(10);
        }
        out
    }

    fn pow_u32(&self, exp: u32) -> Self {
        let mut result = Self::one();
        let mut base = self.clone();
        let mut n = exp;
        while n > 0 {
            if n & 1 == 1 {
                result = result.mul_ref(&base);
            }
            n >>= 1;
            if n > 0 {
                base = base.mul_ref(&base);
            }
        }
        result
    }
}

// ───────────────────────────── 任意精度有符号整数 ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
struct BigInt {
    neg: bool,
    mag: BigUint,
}

impl BigInt {
    fn zero() -> Self {
        Self { neg: false, mag: BigUint::zero() }
    }

    fn one() -> Self {
        Self { neg: false, mag: BigUint::one() }
    }

    fn from_parts(neg: bool, mag: BigUint) -> Self {
        Self { neg: neg && !mag.is_zero(), mag }
    }

    fn from_i128(n: i128) -> Self {
        if n < 0 {
            Self::from_parts(true, BigUint::from_u128(n.unsigned_abs()))
        } else {
            Self::from_parts(false, BigUint::from_u128(n as u128))
        }
    }

    fn is_zero(&self) -> bool {
        self.mag.is_zero()
    }

    fn is_negative(&self) -> bool {
        self.neg && !self.mag.is_zero()
    }

    fn is_even(&self) -> bool {
        self.mag.is_even()
    }

    fn abs(&self) -> Self {
        Self { neg: false, mag: self.mag.clone() }
    }

    fn negate(&self) -> Self {
        Self::from_parts(!self.neg, self.mag.clone())
    }

    fn cmp_ref(&self, rhs: &Self) -> Ordering {
        match (self.is_negative(), rhs.is_negative()) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => self.mag.cmp_ref(&rhs.mag),
            (true, true) => rhs.mag.cmp_ref(&self.mag),
        }
    }

    fn add_ref(&self, rhs: &Self) -> Self {
        if self.neg == rhs.neg {
            Self::from_parts(self.neg, self.mag.add_ref(&rhs.mag))
        } else {
            match self.mag.cmp_ref(&rhs.mag) {
                Ordering::Equal => Self::zero(),
                Ordering::Greater => Self::from_parts(self.neg, self.mag.sub_ref(&rhs.mag)),
                Ordering::Less => Self::from_parts(rhs.neg, rhs.mag.sub_ref(&self.mag)),
            }
        }
    }

    fn sub_ref(&self, rhs: &Self) -> Self {
        self.add_ref(&rhs.negate())
    }

    fn mul_ref(&self, rhs: &Self) -> Self {
        Self::from_parts(self.neg ^ rhs.neg, self.mag.mul_ref(&rhs.mag))
    }

    fn to_decimal(&self) -> String {
        let digits = self.mag.to_decimal();
        if self.is_negative() {
            format!("-{digits}")
        } else {
            digits
        }
    }

    fn pow_int(&self, exp: usize) -> Self {
        let mag = self.mag.pow_u32(exp as u32);
        let neg = self.neg && exp % 2 == 1;
        Self::from_parts(neg, mag)
    }

    fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("empty integer".to_string());
        }
        let (neg, body) = if let Some(rest) = text.strip_prefix('-') {
            (true, rest)
        } else if let Some(rest) = text.strip_prefix('+') {
            (false, rest)
        } else {
            (false, text)
        };
        Ok(Self::from_parts(neg, BigUint::parse_decimal(body)?))
    }

    fn to_i128(&self) -> Option<i128> {
        let mag = self.mag.to_u128()?;
        if self.neg {
            if mag == (i128::MAX as u128) + 1 {
                Some(i128::MIN)
            } else if mag <= i128::MAX as u128 {
                Some(-(mag as i128))
            } else {
                None
            }
        } else if mag <= i128::MAX as u128 {
            Some(mag as i128)
        } else {
            None
        }
    }

    fn to_f64(&self) -> f64 {
        let v = self.mag.to_f64();
        if self.neg { -v } else { v }
    }
}

// ───────────────────────────── 任意精度有理数 ─────────────────────────────

#[derive(Clone, Debug)]
#[allow(private_interfaces)]
pub enum BigRat {
    /// 小整数/小有理数内联表示：`den > 0`、已约分，避免热路径上的堆分配。
    Small { num: i64, den: i64 },
    /// 任意精度表示。
    Big { num: BigInt, den: BigUint },
}

impl BigRat {
    fn small_from_parts(num: i128, den: i128) -> Option<Self> {
        if den == 0 {
            return None;
        }
        let mut n = num;
        let mut d = den;
        if d < 0 {
            n = n.checked_neg()?;
            d = d.checked_neg()?;
        }
        if n == 0 {
            return Some(Self::Small { num: 0, den: 1 });
        }
        let mut a = n.unsigned_abs();
        let mut b = d as u128;
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        let g = a as i128;
        if g > 1 {
            n /= g;
            d /= g;
        }
        if d > 0
            && n >= i64::MIN as i128
            && n <= i64::MAX as i128
            && n != i64::MIN as i128
            && d <= i64::MAX as i128
        {
            Some(Self::Small { num: n as i64, den: d as i64 })
        } else {
            None
        }
    }

    fn from_small_or_big(num: i128, den: i128) -> Result<Self, String> {
        if den == 0 {
            return Err("division by zero".to_string());
        }
        if let Some(small) = Self::small_from_parts(num, den) {
            return Ok(small);
        }
        let n = BigInt::from_i128(num);
        let d = BigInt::from_i128(den);
        if d.is_negative() {
            Self::new(n.negate(), d.mag)
        } else {
            Self::new(n, d.mag)
        }
    }

    fn big_parts(&self) -> (BigInt, BigUint) {
        match self {
            Self::Small { num, den } => (
                BigInt::from_i128(*num as i128),
                BigUint::from_u64(*den as u64),
            ),
            Self::Big { num, den } => (num.clone(), den.clone()),
        }
    }

    fn new(mut num: BigInt, mut den: BigUint) -> Result<Self, String> {
        if den.is_zero() {
            return Err("division by zero".to_string());
        }
        if num.is_zero() {
            return Ok(Self::Small { num: 0, den: 1 });
        }
        let g = BigUint::gcd(num.mag.clone(), den.clone());
        if g != BigUint::one() {
            num.mag = num.mag.div_rem(&g).0;
            den = den.div_rem(&g).0;
        }
        if let (Some(n), Some(d)) = (num.to_i128(), den.to_u128()) {
            if let Some(small) = Self::small_from_parts(n, d as i128) {
                return Ok(small);
            }
        }
        Ok(Self::Big { num, den })
    }

    fn zero() -> Self {
        Self::Small { num: 0, den: 1 }
    }

    fn one() -> Self {
        Self::Small { num: 1, den: 1 }
    }

    fn from_i128(n: i128, d: i128) -> Result<Self, String> {
        Self::from_small_or_big(n, d)
    }

    fn is_zero(&self) -> bool {
        match self {
            Self::Small { num, .. } => *num == 0,
            Self::Big { num, .. } => num.is_zero(),
        }
    }

    fn bit_len(&self) -> usize {
        match self {
            Self::Small { num, den } => {
                let bn = if *num == 0 {
                    0
                } else {
                    64 - num.unsigned_abs().leading_zeros() as usize
                };
                let bd = 64 - den.unsigned_abs().leading_zeros() as usize;
                bn.max(bd).max(1)
            }
            Self::Big { num, den } => num.mag.bit_len().max(den.bit_len()).max(1),
        }
    }

    fn is_negative(&self) -> bool {
        match self {
            Self::Small { num, .. } => *num < 0,
            Self::Big { num, .. } => num.is_negative(),
        }
    }

    fn abs(&self) -> Self {
        match self {
            Self::Small { num, den } => Self::Small { num: num.abs(), den: *den },
            Self::Big { num, den } => Self::Big { num: num.abs(), den: den.clone() },
        }
    }

    fn negate(&self) -> Self {
        match self {
            Self::Small { num, den } => Self::Small { num: -num, den: *den },
            Self::Big { num, den } => Self::Big { num: num.negate(), den: den.clone() },
        }
    }

    fn cmp_ref(&self, rhs: &Self) -> Ordering {
        if let (
            Self::Small { num: n1, den: d1 },
            Self::Small { num: n2, den: d2 },
        ) = (self, rhs)
        {
            let left = (*n1 as i128) * (*d2 as i128);
            let right = (*n2 as i128) * (*d1 as i128);
            return left.cmp(&right);
        }
        if let (
            Self::Big { num: n1, den: d1 },
            Self::Big { num: n2, den: d2 },
        ) = (self, rhs)
        {
            let left = BigInt::from_parts(false, n1.mag.mul_ref(d2));
            let left = if n1.is_negative() { left.negate() } else { left };
            let right = BigInt::from_parts(false, n2.mag.mul_ref(d1));
            let right = if n2.is_negative() { right.negate() } else { right };
            return left.cmp_ref(&right);
        }
        let (n1, d1) = self.big_parts();
        let (n2, d2) = rhs.big_parts();
        let left = BigInt::from_parts(false, n1.mag.mul_ref(&d2));
        let left = if n1.is_negative() { left.negate() } else { left };
        let right = BigInt::from_parts(false, n2.mag.mul_ref(&d1));
        let right = if n2.is_negative() { right.negate() } else { right };
        left.cmp_ref(&right)
    }

    fn big_add_parts(n1: &BigInt, d1: &BigUint, n2: &BigInt, d2: &BigUint) -> Self {
        let num = n1
            .mul_ref(&BigInt::from_parts(false, d2.clone()))
            .add_ref(&n2.mul_ref(&BigInt::from_parts(false, d1.clone())));
        let den = d1.mul_ref(d2);
        Self::new(num, den).unwrap()
    }

    fn add_ref(&self, rhs: &Self) -> Self {
        if let (
            Self::Small { num: n1, den: d1 },
            Self::Small { num: n2, den: d2 },
        ) = (self, rhs)
        {
            let a = (*n1 as i128).checked_mul(*d2 as i128);
            let b = (*n2 as i128).checked_mul(*d1 as i128);
            let d = (*d1 as i128).checked_mul(*d2 as i128);
            if let (Some(a), Some(b), Some(d)) = (a, b, d) {
                if let Some(s) = a.checked_add(b) {
                    if let Some(small) = Self::small_from_parts(s, d) {
                        return small;
                    }
                    return Self::new(BigInt::from_i128(s), BigUint::from_u128(d as u128))
                        .unwrap();
                }
            }
        }
        if let (
            Self::Big { num: n1, den: d1 },
            Self::Big { num: n2, den: d2 },
        ) = (self, rhs)
        {
            return Self::big_add_parts(n1, d1, n2, d2);
        }
        let (n1, d1) = self.big_parts();
        let (n2, d2) = rhs.big_parts();
        Self::big_add_parts(&n1, &d1, &n2, &d2)
    }

    fn sub_ref(&self, rhs: &Self) -> Self {
        self.add_ref(&rhs.negate())
    }

    fn mul_ref(&self, rhs: &Self) -> Self {
        if let (
            Self::Small { num: n1, den: d1 },
            Self::Small { num: n2, den: d2 },
        ) = (self, rhs)
        {
            if let (Some(n), Some(d)) = (
                (*n1 as i128).checked_mul(*n2 as i128),
                (*d1 as i128).checked_mul(*d2 as i128),
            ) {
                if let Some(small) = Self::small_from_parts(n, d) {
                    return small;
                }
                return Self::new(BigInt::from_i128(n), BigUint::from_u128(d as u128))
                    .unwrap();
            }
        }
        if let (
            Self::Big { num: n1, den: d1 },
            Self::Big { num: n2, den: d2 },
        ) = (self, rhs)
        {
            let num = n1.mul_ref(n2);
            let den = d1.mul_ref(d2);
            return Self::new(num, den).unwrap();
        }
        let (n1, d1) = self.big_parts();
        let (n2, d2) = rhs.big_parts();
        let num = n1.mul_ref(&n2);
        let den = d1.mul_ref(&d2);
        Self::new(num, den).unwrap()
    }

    fn div_ref(&self, rhs: &Self) -> Self {
        assert!(!rhs.is_zero(), "division by zero");
        if let (
            Self::Small { num: n1, den: d1 },
            Self::Small { num: n2, den: d2 },
        ) = (self, rhs)
        {
            if let (Some(n), Some(d)) = (
                (*n1 as i128).checked_mul(*d2 as i128),
                (*d1 as i128).checked_mul(*n2 as i128),
            ) {
                if let Some(small) = Self::small_from_parts(n, d) {
                    return small;
                }
            }
        }
        if let (
            Self::Big { num: n1, den: d1 },
            Self::Big { num: n2, den: d2 },
        ) = (self, rhs)
        {
            let num = n1.mul_ref(&BigInt::from_parts(false, d2.clone()));
            let den = d1.mul_ref(&n2.mag);
            let num = if n2.is_negative() { num.negate() } else { num };
            return Self::new(num, den).unwrap();
        }
        let (n1, d1) = self.big_parts();
        let (n2, d2) = rhs.big_parts();
        let num = n1.mul_ref(&BigInt::from_parts(false, d2.clone()));
        let den = d1.mul_ref(&n2.mag);
        let num = if n2.is_negative() { num.negate() } else { num };
        Self::new(num, den).unwrap()
    }

    fn floor(&self) -> BigInt {
        match self {
            Self::Small { num, den } => {
                BigInt::from_i128((*num as i128).div_euclid(*den as i128))
            }
            Self::Big { num, den } => {
                let (q, r) = num.mag.div_rem(den);
                let mut out = BigInt::from_parts(num.is_negative(), q);
                if num.is_negative() && !r.is_zero() {
                    out = out.sub_ref(&BigInt::one());
                }
                out
            }
        }
    }

    fn ceil(&self) -> BigInt {
        match self {
            Self::Small { num, den } => {
                let n = *num as i128;
                let d = *den as i128;
                let q = n.div_euclid(d);
                let r = n.rem_euclid(d);
                BigInt::from_i128(if r == 0 { q } else { q + 1 })
            }
            Self::Big { num, den } => {
                let (q, r) = num.mag.div_rem(den);
                let mut out = BigInt::from_parts(num.is_negative(), q);
                if !num.is_negative() && !r.is_zero() {
                    out = out.add_ref(&BigInt::one());
                }
                out
            }
        }
    }

    fn to_f64(&self) -> f64 {
        match self {
            Self::Small { num, den } => *num as f64 / *den as f64,
            Self::Big { num, den } => num.to_f64() / den.to_f64(),
        }
    }

    fn is_integer(&self) -> bool {
        match self {
            Self::Small { den, .. } => *den == 1,
            Self::Big { den, .. } => den == &BigUint::one(),
        }
    }

    fn is_half_integer(&self) -> bool {
        // 约分后的分母为 2 表示 2*t 是奇数。
        match self {
            Self::Small { den, .. } => *den == 2,
            Self::Big { den, .. } => den == &BigUint::from_u64(2),
        }
    }

    fn is_even_integer(&self) -> bool {
        match self {
            Self::Small { num, den } => *den == 1 && *num % 2 == 0,
            Self::Big { num, den } => den == &BigUint::one() && num.is_even(),
        }
    }

    fn to_nonneg_usize(&self, limit: usize) -> Option<usize> {
        match self {
            Self::Small { num, den } => {
                if *den == 1 && *num >= 0 && (*num as u128) <= limit as u128 {
                    Some(*num as usize)
                } else {
                    None
                }
            }
            Self::Big { num, den } => {
                if den != &BigUint::one() || num.is_negative() {
                    return None;
                }
                let v = num.mag.to_u128()?;
                if v > limit as u128 { None } else { Some(v as usize) }
            }
        }
    }

    fn to_integer_i128(&self) -> Option<i128> {
        match self {
            Self::Small { num, den } if *den == 1 => Some(*num as i128),
            Self::Big { num, den } if den == &BigUint::one() => num.to_i128(),
            _ => None,
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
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
        // 先尝试小整数/小有理数的无堆分配快速解析。
        if let Some((a, b)) = body.split_once('/') {
            if let (Ok(n), Ok(d)) = (a.parse::<i64>(), b.parse::<i64>()) {
                if d == 0 {
                    return Err("division by zero in number literal".to_string());
                }
                if let Some(value) = Self::small_from_parts(n as i128, d as i128) {
                    return Ok(if neg { value.negate() } else { value });
                }
            }
        } else if !body.contains('.') {
            if let Ok(n) = body.parse::<i64>() {
                if let Some(value) = Self::small_from_parts(n as i128, 1) {
                    return Ok(if neg { value.negate() } else { value });
                }
            }
        }
        let value = if let Some((a, b)) = body.split_once('/') {
            let num = BigInt::parse(a)?;
            let den = BigInt::parse(b)?;
            if den.is_zero() {
                return Err("division by zero in number literal".to_string());
            }
            let neg_den = den.is_negative();
            let r = Self::new(num, den.mag)?;
            if neg_den { r.negate() } else { r }
        } else if let Some((a, b)) = body.split_once('.') {
            let int_part = if a.is_empty() { BigUint::zero() } else { BigUint::parse_decimal(a)? };
            let frac_part = if b.is_empty() { BigUint::zero() } else { BigUint::parse_decimal(b)? };
            let scale = BigUint::pow10(b.len());
            let num = int_part.mul_ref(&scale).add_ref(&frac_part);
            Self::new(BigInt::from_parts(false, num), scale)?
        } else {
            Self::new(BigInt::parse(body)?, BigUint::one())?
        };
        Ok(if neg { value.negate() } else { value })
    }

    fn display_exact(&self) -> String {
        match self {
            Self::Small { num, den } => {
                if *den == 1 {
                    return num.to_string();
                }
                let mut d = *den as u64;
                let mut twos = 0usize;
                let mut fives = 0usize;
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
                    let mut factor: i128 = 1;
                    for _ in 0..scale {
                        factor *= 10;
                    }
                    let scaled_abs = ((*num as i128).abs() * factor) / (*den as i128);
                    let digits = scaled_abs.to_string();
                    let sign = if *num < 0 { "-" } else { "" };
                    if scale == 0 {
                        return format!("{sign}{digits}");
                    }
                    let mut padded = digits;
                    while padded.len() <= scale {
                        padded.insert(0, '0');
                    }
                    let split = padded.len() - scale;
                    let (int_part, frac_part) = padded.split_at(split);
                    let frac_trimmed = frac_part.trim_end_matches('0');
                    if frac_trimmed.is_empty() {
                        return format!("{sign}{int_part}");
                    }
                    return format!("{sign}{int_part}.{frac_trimmed}");
                }
                format!("{num}/{den}")
            }
            Self::Big { num, den } => {
                if den == &BigUint::one() {
                    return num.to_decimal();
                }
                let mut d = den.clone();
                let mut twos = 0usize;
                let mut fives = 0usize;
                loop {
                    let (q, r) = d.div_rem_small(2);
                    if r == 0 {
                        d = q;
                        twos += 1;
                    } else {
                        break;
                    }
                }
                loop {
                    let (q, r) = d.div_rem_small(5);
                    if r == 0 {
                        d = q;
                        fives += 1;
                    } else {
                        break;
                    }
                }
                if d == BigUint::one() && twos.max(fives) <= 10000 {
                    let scale = twos.max(fives);
                    let factor = BigUint::pow10(scale);
                    let scaled_abs = num.mag.mul_ref(&factor).div_rem(den).0;
                    let digits = scaled_abs.to_decimal();
                    let sign = if num.is_negative() { "-" } else { "" };
                    if scale == 0 {
                        return format!("{sign}{digits}");
                    }
                    let mut padded = digits;
                    while padded.len() <= scale {
                        padded.insert(0, '0');
                    }
                    let split = padded.len() - scale;
                    let (int_part, frac_part) = padded.split_at(split);
                    let frac_trimmed = frac_part.trim_end_matches('0');
                    if frac_trimmed.is_empty() {
                        return format!("{sign}{int_part}");
                    }
                    return format!("{sign}{int_part}.{frac_trimmed}");
                }
                format!("{}/{}", num.to_decimal(), den.to_decimal())
            }
        }
    }
}

// ───────────────────────────── 通用标量数值塔 ─────────────────────────────

/// Luck 使用的标量值。
///
/// - `Rat` 是精确的任意精度有理数。
/// - `Float` 是 IEEE-754 双精度浮点数，用于超越函数和近似几何。
/// - `Complex` 是近似复数，用于旋量、Clifford 和度规计算。
/// 幂运算精确有理数结果与 VM 数值的最大估算位长。
/// 这限制了恶意或意外膨胀造成的内存与 CPU 消耗。
pub const MAX_RATIONAL_BITS: usize = 1_000_000;

#[derive(Clone, Debug)]
pub enum Number {
    Rat(BigRat),
    Float(f64),
    Complex { re: f64, im: f64 },
}

impl Default for Number {
    fn default() -> Self {
        Self::zero()
    }
}

/// 整个 crate 沿用的向后兼容名称。
pub type Fraction = Number;

impl Number {
    pub fn new(num: i128, den: i128) -> Result<Self, String> {
        Ok(Self::Rat(BigRat::from_i128(num, den)?))
    }

    pub fn from_i128(n: i128) -> Self {
        Self::Rat(BigRat::new(BigInt::from_i128(n), BigUint::one()).unwrap())
    }

    pub fn from_float(x: f64) -> Self {
        Self::Float(x)
    }

    pub fn complex(re: f64, im: f64) -> Self {
        if im == 0.0 {
            Self::Float(re)
        } else {
            Self::Complex { re, im }
        }
    }

    pub fn zero() -> Self {
        Self::Rat(BigRat::zero())
    }

    pub fn one() -> Self {
        Self::Rat(BigRat::one())
    }

    pub fn is_zero(&self) -> bool {
        match self {
            Self::Rat(r) => r.is_zero(),
            Self::Float(x) => *x == 0.0,
            Self::Complex { re, im } => *re == 0.0 && *im == 0.0,
        }
    }

    pub fn bit_len(&self) -> usize {
        match self {
            Self::Rat(r) => r.bit_len(),
            Self::Float(_) => 64,
            Self::Complex { .. } => 128,
        }
    }

    pub fn checked_div(&self, rhs: &Self) -> Result<Self, String> {
        if rhs.is_zero() {
            return Err("division by zero".to_string());
        }
        Ok(div_numbers(self, rhs))
    }

    pub fn abs(&self) -> Self {
        match self {
            Self::Rat(r) => Self::Rat(r.abs()),
            Self::Float(x) => Self::Float(x.abs()),
            Self::Complex { re, im } => Self::Float((re * re + im * im).sqrt()),
        }
    }

    pub fn is_real(&self) -> bool {
        match self {
            Self::Rat(_) | Self::Float(_) => true,
            Self::Complex { im, .. } => *im == 0.0,
        }
    }

    pub fn is_negative(&self) -> bool {
        match self {
            Self::Rat(r) => r.is_negative(),
            Self::Float(x) => *x < 0.0,
            Self::Complex { re, im } => *im == 0.0 && *re < 0.0,
        }
    }

    pub fn to_f64(&self) -> f64 {
        match self {
            Self::Rat(r) => r.to_f64(),
            Self::Float(x) => *x,
            Self::Complex { re, .. } => *re,
        }
    }

    fn to_complex(&self) -> (f64, f64) {
        match self {
            Self::Rat(r) => (r.to_f64(), 0.0),
            Self::Float(x) => (*x, 0.0),
            Self::Complex { re, im } => (*re, *im),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("empty number".to_string());
        }
        // 接受带括号的复数显示形式，例如 `(1+2i)` 或 `(-1-2i)`。
        if text.starts_with('(') && text.ends_with(')') && text.contains('i') {
            let inner = &text[1..text.len() - 1];
            let body = inner.strip_suffix('i').unwrap_or(inner);
            let mut split = None;
            let chars: Vec<char> = body.chars().collect();
            for idx in (1..chars.len()).rev() {
                if chars[idx] == '+' || chars[idx] == '-' {
                    let prev = chars[idx - 1];
                    if prev != 'e' && prev != 'E' {
                        split = Some(idx);
                        break;
                    }
                }
            }
            if let Some(idx) = split {
                let re_text: String = chars[..idx].iter().collect();
                let im_text: String = chars[idx..].iter().collect();
                let re = Self::parse(&re_text)?.to_f64();
                let im = Self::parse(&im_text)?.to_f64();
                return Ok(Self::complex(re, im));
            }
        }
        // 接受尾部 `i` 作为虚数字面量，例如 `2i`、`-3/2i`。
        if let Some(body) = text.strip_suffix('i') {
            if body.is_empty() || body == "+" {
                return Ok(Self::complex(0.0, 1.0));
            }
            if body == "-" {
                return Ok(Self::complex(0.0, -1.0));
            }
            let im = Self::parse(body)?.to_f64();
            return Ok(Self::complex(0.0, im));
        }
        if text.contains('e') || text.contains('E') {
            let x: f64 = text
                .parse()
                .map_err(|_| format!("invalid floating-point literal {text:?}"))?;
            if !x.is_finite() {
                return Err(format!("non-finite literal {text:?}"));
            }
            return Ok(Self::Float(x));
        }
        Ok(Self::Rat(BigRat::parse(text)?))
    }

    pub fn display_exact(&self) -> String {
        match self {
            Self::Rat(r) => r.display_exact(),
            Self::Float(x) => format_float(*x),
            Self::Complex { re, im } => {
                let sign = if *im < 0.0 { "-" } else { "+" };
                format!("({}{}{}i)", format_float(*re), sign, format_float(im.abs()))
            }
        }
    }

    /// 精确最简有理数的分母（作为整数 Number）；浮点 / 复数返回 None。
    ///
    /// 用于相位阶（U(1) 中 `n·t ∈ Z` 的最小 `n`）：有理相位的分母即其阶。
    pub fn exact_denominator(&self) -> Option<Self> {
        match self {
            Self::Rat(r) => match r {
                BigRat::Small { den, .. } => {
                    Some(Self::Rat(BigRat::small_from_parts(*den as i128, 1)?))
                }
                BigRat::Big { den, .. } => Some(Self::Rat(BigRat::Big {
                    num: BigInt::one(),
                    den: den.clone(),
                })),
            },
            _ => None,
        }
    }

    pub fn is_integer(&self) -> bool {
        match self {
            Self::Rat(r) => r.is_integer(),
            Self::Float(x) => x.is_finite() && x.fract() == 0.0,
            Self::Complex { im, .. } => *im == 0.0 && self.is_integer_real(),
        }
    }

    fn is_integer_real(&self) -> bool {
        match self {
            Self::Complex { re, im } => *im == 0.0 && re.is_finite() && re.fract() == 0.0,
            _ => false,
        }
    }

    pub fn is_half_integer(&self) -> bool {
        match self {
            Self::Rat(r) => r.is_half_integer(),
            Self::Float(x) => {
                if !x.is_finite() { return false; }
                let twice = x * 2.0;
                twice.fract() == 0.0 && x.fract() != 0.0
            }
            Self::Complex { re, im } => *im == 0.0 && Self::Float(*re).is_half_integer(),
        }
    }

    pub fn is_even_integer(&self) -> bool {
        match self {
            Self::Rat(r) => r.is_even_integer(),
            Self::Float(x) => x.is_finite() && x.fract() == 0.0 && x.rem_euclid(2.0) == 0.0,
            Self::Complex { re, im } => *im == 0.0 && re.is_finite() && re.fract() == 0.0 && re.rem_euclid(2.0) == 0.0,
        }
    }

    pub fn to_floor(&self) -> Result<Self, String> {
        match self {
            Self::Rat(r) => Ok(Self::Rat(BigRat::new(r.floor(), BigUint::one()).unwrap())),
            Self::Float(x) => Ok(Self::Float(x.floor())),
            Self::Complex { .. } => Err("floor requires a real number".to_string()),
        }
    }

    pub fn to_ceil(&self) -> Result<Self, String> {
        match self {
            Self::Rat(r) => Ok(Self::Rat(BigRat::new(r.ceil(), BigUint::one()).unwrap())),
            Self::Float(x) => Ok(Self::Float(x.ceil())),
            Self::Complex { .. } => Err("ceil requires a real number".to_string()),
        }
    }

    pub fn to_round(&self) -> Result<Self, String> {
        match self {
            Self::Rat(r) => {
                let half = BigRat::from_i128(1, 2)?;
                let rounded = if r.is_negative() {
                    r.sub_ref(&half).ceil()
                } else {
                    r.add_ref(&half).floor()
                };
                Ok(Self::Rat(BigRat::new(rounded, BigUint::one()).unwrap()))
            }
            Self::Float(x) => Ok(Self::Float(x.round())),
            Self::Complex { .. } => Err("round requires a real number".to_string()),
        }
    }

    pub fn signum(&self) -> Result<Self, String> {
        match self {
            Self::Rat(r) => Ok(Self::from_i128(if r.is_zero() { 0 } else if r.is_negative() { -1 } else { 1 })),
            Self::Float(x) => {
                if x.is_nan() {
                    Err("sign of NaN is undefined".to_string())
                } else {
                    Ok(Self::Float(if *x == 0.0 { 0.0 } else { x.signum() }))
                }
            }
            Self::Complex { .. } => Err("sign requires a real number".to_string()),
        }
    }

    /// 将值渲染为能解析回相同数值的 Luck 源码字面量
    /// （供格式化器嵌入常量时使用）。
    pub fn render_literal(&self) -> String {
        match self {
            Self::Rat(r) => r.display_exact(),
            Self::Float(x) => format!("{:e}", x),
            Self::Complex { re, im } => format!("complex({:e}, {:e})", re, im),
        }
    }

    pub fn is_finite(&self) -> bool {
        match self {
            Self::Rat(_) => true,
            Self::Float(x) => x.is_finite(),
            Self::Complex { re, im } => re.is_finite() && im.is_finite(),
        }
    }

    pub fn is_nan(&self) -> bool {
        match self {
            Self::Rat(_) => false,
            Self::Float(x) => x.is_nan(),
            Self::Complex { re, im } => re.is_nan() || im.is_nan(),
        }
    }

    pub fn is_complex(&self) -> bool {
        matches!(self, Self::Complex { im, .. } if *im != 0.0)
    }

    pub fn sinh(&self) -> Self {
        match self {
            Self::Complex { re, im } => Self::complex(re.sinh() * im.cos(), re.cosh() * im.sin()),
            _ => Self::Float(self.to_f64().sinh()),
        }
    }

    pub fn cosh(&self) -> Self {
        match self {
            Self::Complex { re, im } => Self::complex(re.cosh() * im.cos(), re.sinh() * im.sin()),
            _ => Self::Float(self.to_f64().cosh()),
        }
    }

    pub fn tanh(&self) -> Self {
        self.sinh() / self.cosh()
    }

    pub fn asin(&self) -> Self {
        match self {
            Self::Complex { .. } => {
                // 复数反正弦公式：asin(z) = -i ln(i z + sqrt(1 - z^2))
                let i = Self::complex(0.0, 1.0);
                let one = Self::one();
                let z2 = self.clone() * self.clone();
                let inner = i.clone() * self.clone() + (one - z2).sqrt().unwrap_or_else(|_| Self::Float(f64::NAN));
                -(i * inner.ln().unwrap_or_else(|_| Self::Float(f64::NAN)))
            }
            _ => {
                let x = self.to_f64();
                if (-1.0..=1.0).contains(&x) {
                    Self::Float(x.asin())
                } else {
                    let z = Self::Float(x);
                    let i = Self::complex(0.0, 1.0);
                    let inner = i.clone() * z.clone() + (Self::one() - z.clone() * z).sqrt().unwrap_or_else(|_| Self::Float(f64::NAN));
                    -(i * inner.ln().unwrap_or_else(|_| Self::Float(f64::NAN)))
                }
            }
        }
    }

    pub fn acos(&self) -> Self {
        let pi_over_2 = Self::Float(std::f64::consts::FRAC_PI_2);
        pi_over_2 - self.asin()
    }

    pub fn atan(&self) -> Self {
        match self {
            Self::Complex { .. } => {
                let i = Self::complex(0.0, 1.0);
                let one = Self::one();
                let inner = (one.clone() - i.clone() * self.clone())
                    / (one + i.clone() * self.clone());
                let half_i = Self::complex(0.0, 0.5);
                half_i * inner.ln().unwrap_or_else(|_| Self::Float(f64::NAN))
            }
            _ => Self::Float(self.to_f64().atan()),
        }
    }

    pub fn atanh(&self) -> Result<Self, String> {
        match self {
            Self::Complex { re, im } => {
                if *im == 0.0 && (*re == 1.0 || *re == -1.0) {
                    return Err("atanh is undefined at +-1".to_string());
                }
                let one = Self::one();
                let inner = (one.clone() + self.clone()).checked_div(&(one - self.clone()))?;
                Ok(inner.ln()? / Self::Float(2.0))
            }
            _ => {
                let x = self.to_f64();
                if !x.is_finite() {
                    return Err("atanh requires a finite input".to_string());
                }
                if x == 1.0 || x == -1.0 {
                    return Err("atanh is undefined at +-1".to_string());
                }
                if x.abs() > 1.0 {
                    let z = Self::Float(x);
                    let one = Self::one();
                    let inner = (one.clone() + z.clone()).checked_div(&(one - z))?;
                    Ok(inner.ln()? / Self::Float(2.0))
                } else {
                    Ok(Self::Float(x.atanh()))
                }
            }
        }
    }

    pub fn pow_number(&self, exp: &Self) -> Result<Self, String> {
        // 精确有理数/整数快速路径保持精确性。
        if let (Self::Rat(base), Self::Rat(e)) = (self, exp) {
            if e.is_integer() {
                if let Some(n) = e.to_integer_i128() {
                    let mag_n = n.unsigned_abs();
                    if mag_n <= 10000 {
                        if mag_n > 0 && base.bit_len().saturating_mul(mag_n as usize) > MAX_RATIONAL_BITS {
                            return Err(format!(
                                "rational power result would exceed {} bits",
                                MAX_RATIONAL_BITS
                            ));
                        }
                        let (bnum, bden) = base.big_parts();
                        if n >= 0 {
                            return Ok(Self::Rat(BigRat::new(
                                bnum.pow_int(n as usize),
                                bden.pow_u32(n as u32),
                            )?));
                        }
                        if base.is_zero() {
                            return Err("division by zero: 0 raised to a negative power".to_string());
                        }
                        let pos = Self::Rat(BigRat::new(
                            bnum.pow_int(mag_n as usize),
                            bden.pow_u32(mag_n as u32),
                        )?);
                        return Ok(Self::one() / pos);
                    }
                }
            }
        }
        if self.is_zero() {
            if let Some(ord) = exp.partial_cmp(&Self::zero()) {
                if ord == Ordering::Greater {
                    return Ok(Self::zero());
                }
            }
            return Err("0 cannot be raised to a non-positive power".to_string());
        }
        // 实正底数与实指数可保持为实数。
        if self.is_real() && exp.is_real() {
            let b = self.to_f64();
            let e = exp.to_f64();
            if b > 0.0 {
                let v = b.powf(e);
                if !v.is_finite() {
                    return Err(format!("pow result is non-finite: {b}^{e}"));
                }
                return Ok(Self::Float(v));
            }
        }
        // 一般复数指数运算：z^w = exp(w * ln z)。
        let lnz = self.ln()?;
        let prod = exp.clone() * lnz;
        Ok(prod.exp())
    }

    pub fn to_nonneg_integer(&self, limit: usize) -> Result<usize, String> {
        match self {
            Self::Rat(r) => r
                .to_nonneg_usize(limit)
                .ok_or_else(|| format!("expected non-negative integer <= {limit}, got {}", self.display_exact())),
            Self::Float(x) => {
                if x.is_finite() && *x >= 0.0 && x.fract() == 0.0 && *x <= limit as f64 {
                    Ok(*x as usize)
                } else {
                    Err(format!("expected non-negative integer <= {limit}, got {}", self.display_exact()))
                }
            }
            Self::Complex { .. } => Err("expected a real integer, got complex number".to_string()),
        }
    }

    pub fn as_nonneg_usize(&self) -> Option<usize> {
        match self {
            Self::Rat(r) => r.to_nonneg_usize(usize::MAX),
            _ => None,
        }
    }

    pub fn to_i128_exact(&self) -> Option<i128> {
        match self {
            Self::Rat(r) if r.is_integer() => r.to_integer_i128(),
            _ => None,
        }
    }

    pub fn re(&self) -> Self {
        match self {
            Self::Rat(_) | Self::Float(_) => self.clone(),
            Self::Complex { re, .. } => Self::Float(*re),
        }
    }

    pub fn im(&self) -> Self {
        match self {
            Self::Rat(_) | Self::Float(_) => Self::zero(),
            Self::Complex { im, .. } => Self::Float(*im),
        }
    }

    pub fn conj(&self) -> Self {
        match self {
            Self::Complex { re, im } => Self::Complex { re: *re, im: -im },
            _ => self.clone(),
        }
    }

    pub fn norm_sq(&self) -> Self {
        match self {
            Self::Rat(r) => Self::Rat(r.mul_ref(r)),
            Self::Float(x) => Self::Float(x * x),
            Self::Complex { re, im } => Self::Float(re * re + im * im),
        }
    }

    pub fn arg(&self) -> Self {
        match self {
            Self::Rat(r) => Self::Float(if r.is_negative() { std::f64::consts::PI } else { 0.0 }),
            Self::Float(x) => Self::Float(if *x < 0.0 { std::f64::consts::PI } else { 0.0 }),
            Self::Complex { re, im } => Self::Float(im.atan2(*re)),
        }
    }

    pub fn sqrt(&self) -> Result<Self, String> {
        match self {
            Self::Rat(r) => {
                if r.is_negative() {
                    let mag = r.abs();
                    let root = Self::Rat(mag).sqrt()?;
                    return Ok(Self::complex(0.0, root.to_f64()));
                }
                let (rn, rd) = r.big_parts();
                let nroot = rn.mag.sqrt_floor();
                let droot = rd.sqrt_floor();
                let exact_n = nroot.mul_ref(&nroot) == rn.mag;
                let exact_d = droot.mul_ref(&droot) == rd;
                if exact_n && exact_d {
                    Ok(Self::Rat(BigRat::new(BigInt::from_parts(false, nroot), droot)?))
                } else {
                    Ok(Self::Float(r.to_f64().sqrt()))
                }
            }
            Self::Float(x) => {
                if *x < 0.0 {
                    Ok(Self::complex(0.0, (-*x).sqrt()))
                } else {
                    Ok(Self::Float(x.sqrt()))
                }
            }
            Self::Complex { re, im } => {
                let r = (re * re + im * im).sqrt();
                let a = ((r + *re) / 2.0).max(0.0).sqrt();
                let b = ((r - *re) / 2.0).max(0.0).sqrt() * if *im < 0.0 { -1.0 } else { 1.0 };
                Ok(Self::complex(a, b))
            }
        }
    }

    pub fn exp(&self) -> Self {
        match self {
            Self::Complex { re, im } => {
                let e = re.exp();
                Self::complex(e * im.cos(), e * im.sin())
            }
            _ => Self::Float(self.to_f64().exp()),
        }
    }

    pub fn ln(&self) -> Result<Self, String> {
        match self {
            Self::Complex { re, im } => Ok(Self::complex(
                (re * re + im * im).sqrt().ln(),
                im.atan2(*re),
            )),
            _ => {
                let x = self.to_f64();
                if x > 0.0 {
                    Ok(Self::Float(x.ln()))
                } else if x < 0.0 {
                    Ok(Self::complex(x.abs().ln(), std::f64::consts::PI))
                } else {
                    Err("ln is undefined at 0".to_string())
                }
            }
        }
    }

    pub fn sin(&self) -> Self {
        match self {
            Self::Complex { re, im } => Self::complex(re.sin() * im.cosh(), re.cos() * im.sinh()),
            _ => Self::Float(self.to_f64().sin()),
        }
    }

    pub fn cos(&self) -> Self {
        match self {
            Self::Complex { re, im } => Self::complex(re.cos() * im.cosh(), -re.sin() * im.sinh()),
            _ => Self::Float(self.to_f64().cos()),
        }
    }

    pub fn tan(&self) -> Self {
        self.sin() / self.cos()
    }

    pub fn cis(theta: &Self) -> Result<Self, String> {
        if !theta.is_real() {
            return Err("cis requires a real angle".to_string());
        }
        let t = theta.to_f64();
        Ok(Self::complex(t.cos(), t.sin()))
    }

    pub fn pow_int(&self, exp: usize) -> Self {
        let mut result = Self::one();
        let mut base = self.clone();
        let mut n = exp;
        while n > 0 {
            if n & 1 == 1 {
                result = result * base.clone();
            }
            n >>= 1;
            if n > 0 {
                base = base.clone() * base;
            }
        }
        result
    }
}

fn format_float(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x.is_sign_negative() { "-inf".to_string() } else { "inf".to_string() };
    }
    if x == 0.0 {
        return "0".to_string();
    }
    let s = format!("{:.12}", x);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_string()
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Rat(a), Self::Rat(b)) => a.cmp_ref(b) == Ordering::Equal,
            (Self::Float(a), Self::Float(b)) => a == b,
            (Self::Complex { re: ar, im: ai }, Self::Complex { re: br, im: bi }) => ar == br && ai == bi,
            (Self::Rat(r), Self::Float(x)) | (Self::Float(x), Self::Rat(r)) => r.to_f64() == *x,
            (Self::Rat(r), Self::Complex { re, im }) | (Self::Complex { re, im }, Self::Rat(r)) => {
                *im == 0.0 && r.to_f64() == *re
            }
            (Self::Float(x), Self::Complex { re, im }) | (Self::Complex { re, im }, Self::Float(x)) => {
                *im == 0.0 && x == re
            }
        }
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Rat(a), Self::Rat(b)) => Some(a.cmp_ref(b)),
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(b),
            (Self::Rat(a), Self::Float(b)) => a.to_f64().partial_cmp(b),
            (Self::Float(a), Self::Rat(b)) => a.partial_cmp(&b.to_f64()),
            (Self::Complex { re: ar, im: ai }, Self::Complex { re: br, im: bi }) => {
                if *ai == 0.0 && *bi == 0.0 { ar.partial_cmp(br) } else { None }
            }
            (Self::Complex { re, im }, Self::Float(x)) | (Self::Float(x), Self::Complex { re, im }) => {
                if *im == 0.0 { re.partial_cmp(x) } else { None }
            }
            (Self::Complex { re, im }, Self::Rat(r)) | (Self::Rat(r), Self::Complex { re, im }) => {
                if *im == 0.0 { re.partial_cmp(&r.to_f64()) } else { None }
            }
        }
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_exact())
    }
}

fn add_numbers(a: &Number, b: &Number) -> Number {
    match (a, b) {
        (Number::Rat(x), Number::Rat(y)) => Number::Rat(x.add_ref(y)),
        (Number::Float(x), Number::Float(y)) => Number::Float(x + y),
        (Number::Rat(x), Number::Float(y)) | (Number::Float(y), Number::Rat(x)) => {
            Number::Float(x.to_f64() + y)
        }
        _ => {
            let (ar, ai) = a.to_complex();
            let (br, bi) = b.to_complex();
            Number::complex(ar + br, ai + bi)
        }
    }
}

fn sub_numbers(a: &Number, b: &Number) -> Number {
    match (a, b) {
        (Number::Rat(x), Number::Rat(y)) => Number::Rat(x.sub_ref(y)),
        (Number::Float(x), Number::Float(y)) => Number::Float(x - y),
        (Number::Rat(x), Number::Float(y)) => Number::Float(x.to_f64() - y),
        (Number::Float(x), Number::Rat(y)) => Number::Float(x - y.to_f64()),
        _ => {
            let (ar, ai) = a.to_complex();
            let (br, bi) = b.to_complex();
            Number::complex(ar - br, ai - bi)
        }
    }
}

fn mul_numbers(a: &Number, b: &Number) -> Number {
    match (a, b) {
        (Number::Rat(x), Number::Rat(y)) => Number::Rat(x.mul_ref(y)),
        (Number::Float(x), Number::Float(y)) => Number::Float(x * y),
        (Number::Rat(x), Number::Float(y)) | (Number::Float(y), Number::Rat(x)) => {
            Number::Float(x.to_f64() * y)
        }
        _ => {
            let (ar, ai) = a.to_complex();
            let (br, bi) = b.to_complex();
            Number::complex(ar * br - ai * bi, ar * bi + ai * br)
        }
    }
}

fn div_numbers(a: &Number, b: &Number) -> Number {
    match (a, b) {
        (Number::Rat(x), Number::Rat(y)) => {
            if y.is_zero() {
                Number::Float(f64::NAN)
            } else {
                Number::Rat(x.div_ref(y))
            }
        }
        (Number::Float(x), Number::Float(y)) => Number::Float(x / y),
        (Number::Rat(x), Number::Float(y)) => Number::Float(x.to_f64() / y),
        (Number::Float(x), Number::Rat(y)) => Number::Float(x / y.to_f64()),
        _ => {
            let (ar, ai) = a.to_complex();
            let (br, bi) = b.to_complex();
            let denom = br * br + bi * bi;
            Number::complex((ar * br + ai * bi) / denom, (ai * br - ar * bi) / denom)
        }
    }
}

impl Add for Number {
    type Output = Number;
    fn add(self, rhs: Number) -> Number {
        add_numbers(&self, &rhs)
    }
}

impl Sub for Number {
    type Output = Number;
    fn sub(self, rhs: Number) -> Number {
        sub_numbers(&self, &rhs)
    }
}

impl Mul for Number {
    type Output = Number;
    fn mul(self, rhs: Number) -> Number {
        mul_numbers(&self, &rhs)
    }
}

impl Div for Number {
    type Output = Number;
    fn div(self, rhs: Number) -> Number {
        div_numbers(&self, &rhs)
    }
}

impl Neg for Number {
    type Output = Number;
    fn neg(self) -> Number {
        match self {
            Number::Rat(r) => Number::Rat(r.negate()),
            Number::Float(x) => Number::Float(-x),
            Number::Complex { re, im } => Number::Complex { re: -re, im: -im },
        }
    }
}
