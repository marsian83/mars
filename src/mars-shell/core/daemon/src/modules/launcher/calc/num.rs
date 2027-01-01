#![expect(
    clippy::float_cmp,
    reason = "CPython's float rules compare exact values; a tolerance would change the answers"
)]

use std::cmp::Ordering;

use num_bigint::BigInt;
use num_bigint::Sign;
use num_integer::Integer;
use num_traits::One;
use num_traits::Pow;
use num_traits::Signed;
use num_traits::ToPrimitive;
use num_traits::Zero;

const MANTISSA_BITS: u32 = 53;
const ROUNDING_BITS: u32 = MANTISSA_BITS + 2;
const MAX_EXACT_INT: u64 = 1 << MANTISSA_BITS;
const MAX_BINARY_EXPONENT: i64 = 1024;
const MIN_SUBNORMAL_EXPONENT: i64 = -1074;
const MAX_NORMAL_EXPONENT: i64 = 1023;
const MAX_ROUND_DIGITS: i64 = 323;
const MIN_ROUND_DIGITS: i64 = -308;
const MAX_INT_COMPLEX_POWER: f64 = 100.0;
const LEAST_BITS_PER_DECIMAL_PLACE: u64 = 3;
const MAX_FACTORIAL: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    const ONE: Complex = Complex { re: 1.0, im: 0.0 };

    fn real(re: f64) -> Complex {
        Complex { re, im: 0.0 }
    }

    fn is_zero(self) -> bool {
        self.re == 0.0 && self.im == 0.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Num {
    Int(BigInt),
    Float(f64),
    Bool(bool),
    Complex(Complex),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Raised;

pub(super) type Evaluated = Result<Num, Raised>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Toward {
    Floor,
    Ceiling,
}

impl Num {
    pub(super) fn int(&self) -> Option<BigInt> {
        match self {
            Num::Int(i) => Some(i.clone()),
            Num::Bool(b) => Some(bool_int(*b)),
            Num::Float(_) | Num::Complex(_) => None,
        }
    }

    pub(super) fn float(&self) -> Result<f64, Raised> {
        match self {
            Num::Float(f) => Ok(*f),
            Num::Complex(_) => Err(Raised),
            Num::Int(i) => int_to_f64(i),
            Num::Bool(b) => Ok(f64::from(u8::from(*b))),
        }
    }

    fn complex(&self) -> Result<Complex, Raised> {
        match self {
            Num::Complex(c) => Ok(*c),
            other => Ok(Complex::real(other.float()?)),
        }
    }

    fn is_complex(&self) -> bool {
        matches!(self, Num::Complex(_))
    }
}

fn bool_int(b: bool) -> BigInt {
    BigInt::from(u8::from(b))
}

fn bit_length(x: &BigInt) -> i64 {
    i64::try_from(x.bits()).expect("an int held in memory has fewer than 2^63 bits")
}

fn power_of_two(exponent: i64) -> f64 {
    let clamped = exponent.clamp(MIN_SUBNORMAL_EXPONENT, MAX_NORMAL_EXPONENT);
    2f64.powi(i32::try_from(clamped).expect("a clamped float exponent fits i32"))
}

fn frexp(x: &BigInt) -> (f64, i64) {
    let magnitude = x.magnitude();
    let length = magnitude.bits();
    if length == 0 {
        return (0.0, 0);
    }
    let (mantissa, exponent, scale) = if length <= u64::from(MANTISSA_BITS) {
        let whole = magnitude
            .to_u64()
            .expect("an int of at most 53 bits fits a u64");
        (whole, length, length)
    } else {
        let shift = length - u64::from(ROUNDING_BITS);
        let top = (magnitude >> shift)
            .to_u64()
            .expect("the top 55 bits fit a u64");
        let sticky = magnitude
            .trailing_zeros()
            .is_some_and(|zeros| zeros < shift);
        let (mut rounded, low) = (top >> 2, top & 3);
        if low & 2 != 0 && (low & 1 != 0 || sticky || rounded & 1 == 1) {
            rounded += 1;
        }
        let mut exponent = length;
        if rounded == MAX_EXACT_INT {
            rounded >>= 1;
            exponent += 1;
        }
        (rounded, exponent, u64::from(MANTISSA_BITS))
    };
    let scale = i32::try_from(scale).expect("a scale of at most 53 bits fits i32");
    let fraction = mantissa as f64 / 2f64.powi(scale);
    let exponent = i64::try_from(exponent).expect("an int held in memory has fewer than 2^63 bits");
    let signed = if x.sign() == Sign::Minus {
        -fraction
    } else {
        fraction
    };
    (signed, exponent)
}

fn int_to_f64(x: &BigInt) -> Result<f64, Raised> {
    if let Some(small) = x.to_i64()
        && small.unsigned_abs() <= MAX_EXACT_INT
    {
        return Ok(small as f64);
    }
    let (fraction, exponent) = frexp(x);
    if exponent > MAX_BINARY_EXPONENT {
        return Err(Raised);
    }
    Ok((fraction * 2.0) * power_of_two(exponent - 1))
}

fn int_div(a: &BigInt, b: &BigInt) -> Result<f64, Raised> {
    if b.is_zero() {
        return Err(Raised);
    }
    if let (Some(x), Some(y)) = (a.to_i64(), b.to_i64())
        && x.unsigned_abs() <= MAX_EXACT_INT
        && y.unsigned_abs() <= MAX_EXACT_INT
    {
        return Ok(x as f64 / y as f64);
    }
    let negative = (a.sign() == Sign::Minus) != (b.sign() == Sign::Minus);
    let (numerator, denominator) = (a.abs(), b.abs());
    if numerator.is_zero() {
        return Ok(if negative { -0.0 } else { 0.0 });
    }
    let quotient = rounded_quotient(&numerator, &denominator)?;
    let first_half = (quotient.exponent / 2).clamp(MIN_SUBNORMAL_EXPONENT, MAX_NORMAL_EXPONENT);
    let magnitude =
        quotient.top * power_of_two(first_half) * power_of_two(quotient.exponent - first_half);
    Ok(if negative { -magnitude } else { magnitude })
}

struct RoundedQuotient {
    top: f64,
    exponent: i64,
}

fn rounded_quotient(numerator: &BigInt, denominator: &BigInt) -> Result<RoundedQuotient, Raised> {
    let shift = i64::from(ROUNDING_BITS) - (bit_length(numerator) - bit_length(denominator));
    let (scaled_numerator, scaled_denominator) = if shift >= 0 {
        (numerator << shift, denominator.clone())
    } else {
        (numerator.clone(), denominator << -shift)
    };
    let (quotient, remainder) = scaled_numerator.div_rem(&scaled_denominator);
    let dropped = bit_length(&quotient) - i64::from(MANTISSA_BITS);
    let low = &quotient & ((BigInt::one() << dropped) - 1);
    let half = BigInt::one() << (dropped - 1);
    let mut top = quotient >> dropped;
    if low > half || (low == half && (!remainder.is_zero() || top.is_odd())) {
        top += 1;
    }
    let mut exponent = dropped - shift;
    if top.bits() > u64::from(MANTISSA_BITS) {
        top >>= 1;
        exponent += 1;
    }
    if exponent + i64::from(MANTISSA_BITS) > MAX_BINARY_EXPONENT {
        return Err(Raised);
    }
    let top = top.to_f64().expect("53 bits fit a float exactly");
    Ok(RoundedQuotient { top, exponent })
}

struct FloorDivMod {
    quotient: f64,
    modulo: f64,
}

fn float_divmod(dividend: f64, divisor: f64) -> Result<FloorDivMod, Raised> {
    if divisor == 0.0 {
        return Err(Raised);
    }
    let mut modulo = dividend % divisor;
    let mut division = (dividend - modulo) / divisor;
    if modulo == 0.0 {
        modulo = 0.0f64.copysign(divisor);
    } else if (divisor < 0.0) != (modulo < 0.0) {
        modulo += divisor;
        division -= 1.0;
    }
    let quotient = if division == 0.0 {
        0.0f64.copysign(dividend / divisor)
    } else {
        let mut floor = division.floor();
        if division - floor > 0.5 {
            floor += 1.0;
        }
        floor
    };
    Ok(FloorDivMod { quotient, modulo })
}

fn is_odd_integer(x: f64) -> bool {
    x.fract() == 0.0 && (x % 2.0).abs() == 1.0
}

fn float_pow(base: f64, exponent: f64) -> Evaluated {
    if exponent == 0.0 {
        return Ok(Num::Float(1.0));
    }
    if base.is_nan() {
        return Ok(Num::Float(base));
    }
    if exponent.is_nan() {
        return Ok(Num::Float(if base == 1.0 { 1.0 } else { exponent }));
    }
    if exponent.is_infinite() {
        return Ok(Num::Float(infinite_power(base, exponent)));
    }
    if base.is_infinite() {
        return Ok(Num::Float(power_of_infinity(base, exponent)));
    }
    if base == 0.0 {
        if exponent < 0.0 {
            return Err(Raised);
        }
        return Ok(Num::Float(if is_odd_integer(exponent) {
            base
        } else {
            0.0
        }));
    }
    if base < 0.0 && exponent != exponent.floor() {
        return complex_pow(Complex::real(base), Complex::real(exponent));
    }
    let power = base.powf(exponent);
    if power.is_infinite() {
        return Err(Raised);
    }
    Ok(Num::Float(power))
}

fn infinite_power(base: f64, exponent: f64) -> f64 {
    let magnitude = base.abs();
    if magnitude == 1.0 {
        1.0
    } else if (exponent > 0.0) == (magnitude > 1.0) {
        f64::INFINITY
    } else {
        0.0
    }
}

fn power_of_infinity(base: f64, exponent: f64) -> f64 {
    let odd = is_odd_integer(exponent);
    match (exponent > 0.0, odd) {
        (true, true) => base,
        (true, false) => base.abs(),
        (false, true) => 0.0f64.copysign(base),
        (false, false) => 0.0,
    }
}

fn complex_product(a: Complex, b: Complex) -> Complex {
    Complex {
        re: a.re * b.re - a.im * b.im,
        im: a.re * b.im + a.im * b.re,
    }
}

fn complex_quotient(a: Complex, b: Complex) -> Result<Complex, Raised> {
    let (abs_re, abs_im) = (b.re.abs(), b.im.abs());
    if abs_re >= abs_im {
        if abs_re == 0.0 {
            return Err(Raised);
        }
        let ratio = b.im / b.re;
        let denominator = b.re + b.im * ratio;
        Ok(Complex {
            re: (a.re + a.im * ratio) / denominator,
            im: (a.im - a.re * ratio) / denominator,
        })
    } else if abs_im >= abs_re {
        let ratio = b.re / b.im;
        let denominator = b.re * ratio + b.im;
        Ok(Complex {
            re: (a.re * ratio + a.im) / denominator,
            im: (a.im * ratio - a.re) / denominator,
        })
    } else {
        Ok(Complex {
            re: f64::NAN,
            im: f64::NAN,
        })
    }
}

fn complex_pow_polar(base: Complex, exponent: Complex) -> Result<Complex, Raised> {
    if exponent.is_zero() {
        return Ok(Complex::ONE);
    }
    if base.is_zero() {
        if exponent.im != 0.0 || exponent.re < 0.0 {
            return Err(Raised);
        }
        return Ok(Complex::real(0.0));
    }
    let base_length = base.re.hypot(base.im);
    let mut length = base_length.powf(exponent.re);
    let angle = base.im.atan2(base.re);
    let mut phase = angle * exponent.re;
    if exponent.im != 0.0 {
        length /= (angle * exponent.im).exp();
        phase += exponent.im * base_length.ln();
    }
    Ok(Complex {
        re: length * phase.cos(),
        im: length * phase.sin(),
    })
}

fn complex_pow_unsigned(base: Complex, exponent: u64) -> Complex {
    let mut result = Complex::ONE;
    let mut square = base;
    let mut mask = 1u64;
    while mask > 0 && exponent >= mask {
        if exponent & mask != 0 {
            result = complex_product(result, square);
        }
        mask <<= 1;
        square = complex_product(square, square);
    }
    result
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the exponent is integral and at most 100 in magnitude"
)]
fn complex_pow(base: Complex, exponent: Complex) -> Evaluated {
    let small_int_power = exponent.im == 0.0
        && exponent.re == exponent.re.floor()
        && exponent.re.abs() <= MAX_INT_COMPLEX_POWER;
    let power = if small_int_power {
        let whole = exponent.re as i64;
        let unsigned = complex_pow_unsigned(base, whole.unsigned_abs());
        if whole > 0 {
            unsigned
        } else {
            complex_quotient(Complex::ONE, unsigned)?
        }
    } else {
        complex_pow_polar(base, exponent)?
    };
    if power.re.is_infinite() || power.im.is_infinite() {
        return Err(Raised);
    }
    Ok(Num::Complex(power))
}

pub(super) fn neg(x: Num) -> Num {
    match x {
        Num::Float(f) => Num::Float(-f),
        Num::Complex(c) => Num::Complex(Complex {
            re: -c.re,
            im: -c.im,
        }),
        Num::Int(i) => Num::Int(-i),
        Num::Bool(b) => Num::Int(-bool_int(b)),
    }
}

pub(super) fn pos(x: Num) -> Num {
    match x {
        Num::Bool(b) => Num::Int(bool_int(b)),
        other => other,
    }
}

pub(super) fn add(a: &Num, b: &Num) -> Evaluated {
    arith(
        a,
        b,
        |x, y| x + y,
        |x, y| x + y,
        |x, y| {
            Ok(Complex {
                re: x.re + y.re,
                im: x.im + y.im,
            })
        },
    )
}

pub(super) fn sub(a: &Num, b: &Num) -> Evaluated {
    arith(
        a,
        b,
        |x, y| x - y,
        |x, y| x - y,
        |x, y| {
            Ok(Complex {
                re: x.re - y.re,
                im: x.im - y.im,
            })
        },
    )
}

pub(super) fn mul(a: &Num, b: &Num) -> Evaluated {
    arith(
        a,
        b,
        |x, y| x * y,
        |x, y| x * y,
        |x, y| Ok(complex_product(x, y)),
    )
}

pub(super) fn div(a: &Num, b: &Num) -> Evaluated {
    if let (Some(x), Some(y)) = (a.int(), b.int()) {
        return int_div(&x, &y).map(Num::Float);
    }
    if a.is_complex() || b.is_complex() {
        return complex_quotient(a.complex()?, b.complex()?).map(Num::Complex);
    }
    let (x, y) = (a.float()?, b.float()?);
    if y == 0.0 {
        return Err(Raised);
    }
    Ok(Num::Float(x / y))
}

pub(super) fn floordiv(a: &Num, b: &Num) -> Evaluated {
    if let (Some(x), Some(y)) = (a.int(), b.int()) {
        if y.is_zero() {
            return Err(Raised);
        }
        return Ok(Num::Int(x.div_floor(&y)));
    }
    let (x, y) = (a.float()?, b.float()?);
    Ok(Num::Float(float_divmod(x, y)?.quotient))
}

pub(super) fn rem(a: &Num, b: &Num) -> Evaluated {
    if let (Some(x), Some(y)) = (a.int(), b.int()) {
        if y.is_zero() {
            return Err(Raised);
        }
        return Ok(Num::Int(x.mod_floor(&y)));
    }
    let (x, y) = (a.float()?, b.float()?);
    Ok(Num::Float(float_divmod(x, y)?.modulo))
}

pub(super) fn pow(a: &Num, b: &Num) -> Evaluated {
    if a.is_complex() || b.is_complex() {
        return complex_pow(a.complex()?, b.complex()?);
    }
    if let (Some(base), Some(exponent)) = (a.int(), b.int()) {
        if exponent.sign() != Sign::Minus {
            let exponent = exponent.to_u32().ok_or(Raised)?;
            return Ok(Num::Int(Pow::pow(&base, exponent)));
        }
        if base.is_zero() {
            return Err(Raised);
        }
        return float_pow(int_to_f64(&base)?, int_to_f64(&exponent)?);
    }
    float_pow(a.float()?, b.float()?)
}

fn arith(
    a: &Num,
    b: &Num,
    ints: impl Fn(BigInt, BigInt) -> BigInt,
    floats: impl Fn(f64, f64) -> f64,
    complexes: impl Fn(Complex, Complex) -> Result<Complex, Raised>,
) -> Evaluated {
    if let (Some(x), Some(y)) = (a.int(), b.int()) {
        return Ok(Num::Int(ints(x, y)));
    }
    if a.is_complex() || b.is_complex() {
        return complexes(a.complex()?, b.complex()?).map(Num::Complex);
    }
    Ok(Num::Float(floats(a.float()?, b.float()?)))
}

pub(super) fn abs(x: &Num) -> Evaluated {
    Ok(match x {
        Num::Float(f) => Num::Float(f.abs()),
        Num::Complex(c) => {
            let length = c.re.hypot(c.im);
            if length.is_infinite() && c.re.is_finite() && c.im.is_finite() {
                return Err(Raised);
            }
            Num::Float(length)
        }
        Num::Int(i) => Num::Int(i.abs()),
        Num::Bool(b) => Num::Int(bool_int(*b)),
    })
}

pub(super) fn abs_exceeds(x: &Num, limit: i64) -> Result<bool, Raised> {
    Ok(match abs(x)? {
        Num::Int(i) => i > BigInt::from(limit),
        Num::Float(f) => f > limit as f64,
        Num::Bool(_) | Num::Complex(_) => false,
    })
}

pub(super) fn round(x: &Num, digits: Option<&Num>) -> Evaluated {
    let digits = match digits {
        None => None,
        Some(digits) => Some(digits.int().ok_or(Raised)?),
    };
    match (x, digits) {
        (Num::Complex(_), _) => Err(Raised),
        (Num::Float(f), None) => {
            if !f.is_finite() {
                return Err(Raised);
            }
            Ok(Num::Int(f64_to_int(f.round_ties_even())))
        }
        (Num::Float(f), Some(digits)) => Ok(Num::Float(round_float(*f, &digits))),
        (Num::Int(_) | Num::Bool(_), digits) => {
            let whole = x.int().expect("an int or a bool is an int");
            Ok(Num::Int(round_int(whole, digits.as_ref())?))
        }
    }
}

fn round_float(f: f64, digits: &BigInt) -> f64 {
    let digits = digits.to_i64().unwrap_or(if digits.sign() == Sign::Minus {
        i64::MIN
    } else {
        i64::MAX
    });
    if !f.is_finite() || digits > MAX_ROUND_DIGITS {
        return f;
    }
    if digits < MIN_ROUND_DIGITS {
        return 0.0f64.copysign(f);
    }
    round_float_digits(f, digits)
}

fn round_int(whole: BigInt, digits: Option<&BigInt>) -> Result<BigInt, Raised> {
    let Some(digits) = digits.filter(|d| d.sign() == Sign::Minus) else {
        return Ok(whole);
    };
    let places = digits.magnitude().to_u32().ok_or(Raised)?;
    if u64::from(places) * LEAST_BITS_PER_DECIMAL_PLACE > whole.bits() {
        return Ok(BigInt::ZERO);
    }
    let unit = Pow::pow(&BigInt::from(10), places);
    Ok(round_div_even(&whole, &unit) * unit)
}

fn round_div_even(x: &BigInt, divisor: &BigInt) -> BigInt {
    let (quotient, remainder) = x.div_mod_floor(divisor);
    let twice: BigInt = &remainder * 2u32;
    let round_up = match twice.cmp(divisor) {
        Ordering::Less => false,
        Ordering::Greater => true,
        Ordering::Equal => quotient.is_odd(),
    };
    if round_up { quotient + 1 } else { quotient }
}

fn round_float_digits(f: f64, digits: i64) -> f64 {
    if let Ok(places) = usize::try_from(digits) {
        return format!("{f:.places$}").parse().unwrap_or(f);
    }
    let (mantissa, exponent) = exact(f);
    let places = u32::try_from(digits.unsigned_abs()).expect("at most 308 places");
    let unit = Pow::pow(&BigInt::from(10), places);
    let rounded = if exponent >= 0 {
        round_div_even(&(mantissa << exponent), &unit) * &unit
    } else {
        round_div_even(&mantissa, &(&unit << -exponent)) * &unit
    };
    let value = int_to_f64(&rounded).unwrap_or(f64::INFINITY);
    if value == 0.0 {
        0.0f64.copysign(f)
    } else {
        value
    }
}

fn exact(f: f64) -> (BigInt, i64) {
    let bits = f.to_bits();
    let sign = if bits >> 63 == 1 { -1 } else { 1 };
    let biased_exponent =
        i64::try_from((bits >> 52) & 0x7ff).expect("an 11-bit exponent field fits i64");
    let fraction = bits & ((1 << 52) - 1);
    let (mantissa, exponent) = if biased_exponent == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1 << 52), biased_exponent - 1075)
    };
    (BigInt::from(mantissa) * sign, exponent)
}

pub(super) fn f64_to_int(f: f64) -> BigInt {
    let (mantissa, exponent) = exact(f);
    if exponent >= 0 {
        mantissa << exponent
    } else {
        mantissa >> -exponent
    }
}

pub(super) fn floor_ceil(x: &Num, toward: Toward) -> Evaluated {
    match x {
        Num::Float(f) => {
            if !f.is_finite() {
                return Err(Raised);
            }
            let whole = match toward {
                Toward::Floor => f.floor(),
                Toward::Ceiling => f.ceil(),
            };
            Ok(Num::Int(f64_to_int(whole)))
        }
        Num::Complex(_) => Err(Raised),
        Num::Int(i) => Ok(Num::Int(i.clone())),
        Num::Bool(b) => Ok(Num::Int(bool_int(*b))),
    }
}

pub(super) fn math1(x: &Num, function: fn(f64) -> f64) -> Evaluated {
    let input = x.float()?;
    let output = function(input);
    if (output.is_nan() && !input.is_nan()) || (output.is_infinite() && input.is_finite()) {
        return Err(Raised);
    }
    Ok(Num::Float(output))
}

pub(super) fn log_of(x: &Num, log: fn(f64) -> f64, log_of_two: f64) -> Result<f64, Raised> {
    if let Some(whole) = x.int() {
        if whole.sign() != Sign::Plus {
            return Err(Raised);
        }
        if let Ok(value) = int_to_f64(&whole) {
            return Ok(log(value));
        }
        let (fraction, exponent) = frexp(&whole);
        return Ok(log(fraction) + log_of_two * exponent as f64);
    }
    let input = x.float()?;
    let output = log(input);
    if output.is_nan() || (output.is_infinite() && input.is_finite()) {
        return Err(Raised);
    }
    Ok(output)
}

pub(super) fn fact(x: &Num) -> Evaluated {
    let whole = x.int().ok_or(Raised)?;
    let n = whole
        .to_u32()
        .filter(|n| *n <= MAX_FACTORIAL)
        .ok_or(Raised)?;
    let mut product = BigInt::one();
    for factor in 2..=n {
        product *= factor;
    }
    Ok(Num::Int(product))
}
