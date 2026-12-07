//! rapidjson's `internal/dtoa.h`: Grisu2 digit generation plus `Prettify`. Grisu2 is not always
//! the shortest representation, so the algorithm is ported verbatim rather than substituting a
//! shortest-round-trip formatter.

use std::ops::{Mul, Sub};

/// `Writer::kDefaultMaxDecimalPlaces`.
pub const DEFAULT_MAX_DECIMAL_PLACES: i32 = 324;

const SIGNIFICAND_SIZE: i32 = 52;
const EXPONENT_BIAS: i32 = 0x3FF + SIGNIFICAND_SIZE;
const MIN_EXPONENT: i32 = -EXPONENT_BIAS;
const EXPONENT_MASK: u64 = 0x7FF0_0000_0000_0000;
const SIGNIFICAND_MASK: u64 = 0x000F_FFFF_FFFF_FFFF;
const HIDDEN_BIT: u64 = 0x0010_0000_0000_0000;
const DIY_SIGNIFICAND_SIZE: i32 = 64;

#[derive(Clone, Copy)]
struct DiyFp {
    f: u64,
    e: i32,
}

impl DiyFp {
    fn from_f64(d: f64) -> Self {
        let u = d.to_bits();
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let biased_e = ((u & EXPONENT_MASK) >> SIGNIFICAND_SIZE) as i32;
        let significand = u & SIGNIFICAND_MASK;
        if biased_e == 0 {
            Self {
                f: significand,
                e: MIN_EXPONENT + 1,
            }
        } else {
            Self {
                f: significand + HIDDEN_BIT,
                e: biased_e - EXPONENT_BIAS,
            }
        }
    }

    fn normalize(self) -> Self {
        let mut res = self;
        while res.f & (1u64 << 63) == 0 {
            res.f <<= 1;
            res.e -= 1;
        }
        res
    }

    fn normalize_boundary(self) -> Self {
        let mut res = self;
        while res.f & (HIDDEN_BIT << 1) == 0 {
            res.f <<= 1;
            res.e -= 1;
        }
        let shift = DIY_SIGNIFICAND_SIZE - SIGNIFICAND_SIZE - 2;
        res.f <<= shift;
        res.e -= shift;
        res
    }

    fn normalized_boundaries(self) -> (Self, Self) {
        let pl = Self {
            f: (self.f << 1) + 1,
            e: self.e - 1,
        }
        .normalize_boundary();
        let mut mi = if self.f == HIDDEN_BIT {
            Self {
                f: (self.f << 2) - 1,
                e: self.e - 2,
            }
        } else {
            Self {
                f: (self.f << 1) - 1,
                e: self.e - 1,
            }
        };
        mi.f <<= mi.e - pl.e;
        mi.e = pl.e;
        (mi, pl)
    }
}

impl Sub for DiyFp {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self {
            f: self.f - rhs.f,
            e: self.e,
        }
    }
}

impl Mul for DiyFp {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        const M32: u64 = 0xFFFF_FFFF;
        let a = self.f >> 32;
        let b = self.f & M32;
        let c = rhs.f >> 32;
        let d = rhs.f & M32;
        let ac = a * c;
        let bc = b * c;
        let ad = a * d;
        let bd = b * d;
        let mut tmp = (bd >> 32) + (ad & M32) + (bc & M32);
        tmp += 1u64 << 31;
        Self {
            f: ac + (ad >> 32) + (bc >> 32) + (tmp >> 32),
            e: self.e + rhs.e + 64,
        }
    }
}

#[rustfmt::skip]
static CACHED_POWERS_F: [u64; 87] = [
    0xfa8f_d5a0_081c_0288, 0xbaae_e17f_a23e_bf76, 0x8b16_fb20_3055_ac76, 0xcf42_894a_5dce_35ea,
    0x9a6b_b0aa_5565_3b2d, 0xe61a_cf03_3d1a_45df, 0xab70_fe17_c79a_c6ca, 0xff77_b1fc_bebc_dc4f,
    0xbe56_91ef_416b_d60c, 0x8dd0_1fad_907f_fc3c, 0xd351_5c28_3155_9a83, 0x9d71_ac8f_ada6_c9b5,
    0xea9c_2277_23ee_8bcb, 0xaecc_4991_4078_536d, 0x823c_1279_5db6_ce57, 0xc210_9436_4dfb_5637,
    0x9096_ea6f_3848_984f, 0xd774_85cb_2582_3ac7, 0xa086_cfcd_97bf_97f4, 0xef34_0a98_172a_ace5,
    0xb238_67fb_2a35_b28e, 0x84c8_d4df_d2c6_3f3b, 0xc5dd_4427_1ad3_cdba, 0x936b_9fce_bb25_c996,
    0xdbac_6c24_7d62_a584, 0xa3ab_6658_0d5f_daf6, 0xf3e2_f893_dec3_f126, 0xb5b5_ada8_aaff_80b8,
    0x8762_5f05_6c7c_4a8b, 0xc9bc_ff60_34c1_3053, 0x964e_858c_91ba_2655, 0xdff9_7724_7029_7ebd,
    0xa6df_bd9f_b8e5_b88f, 0xf8a9_5fcf_8874_7d94, 0xb944_7093_8fa8_9bcf, 0x8a08_f0f8_bf0f_156b,
    0xcdb0_2555_6531_31b6, 0x993f_e2c6_d07b_7fac, 0xe45c_10c4_2a2b_3b06, 0xaa24_2499_6973_92d3,
    0xfd87_b5f2_8300_ca0e, 0xbce5_0864_9211_1aeb, 0x8cbc_cc09_6f50_88cc, 0xd1b7_1758_e219_652c,
    0x9c40_0000_0000_0000, 0xe8d4_a510_0000_0000, 0xad78_ebc5_ac62_0000, 0x813f_3978_f894_0984,
    0xc097_ce7b_c907_15b3, 0x8f7e_32ce_7bea_5c70, 0xd5d2_38a4_abe9_8068, 0x9f4f_2726_179a_2245,
    0xed63_a231_d4c4_fb27, 0xb0de_6538_8cc8_ada8, 0x83c7_088e_1aab_65db, 0xc45d_1df9_4271_1d9a,
    0x924d_692c_a61b_e758, 0xda01_ee64_1a70_8dea, 0xa26d_a399_9aef_774a, 0xf209_787b_b47d_6b85,
    0xb454_e4a1_79dd_1877, 0x865b_8692_5b9b_c5c2, 0xc835_53c5_c896_5d3d, 0x952a_b45c_fa97_a0b3,
    0xde46_9fbd_99a0_5fe3, 0xa59b_c234_db39_8c25, 0xf6c6_9a72_a398_9f5c, 0xb7dc_bf53_54e9_bece,
    0x88fc_f317_f222_41e2, 0xcc20_ce9b_d35c_78a5, 0x9816_5af3_7b21_53df, 0xe2a0_b5dc_971f_303a,
    0xa8d9_d153_5ce3_b396, 0xfb9b_7cd9_a4a7_443c, 0xbb76_4c4c_a7a4_4410, 0x8bab_8eef_b640_9c1a,
    0xd01f_ef10_a657_842c, 0x9b10_a4e5_e991_3129, 0xe710_9bfb_a19c_0c9d, 0xac28_20d9_623b_f429,
    0x8044_4b5e_7aa7_cf85, 0xbf21_e440_03ac_dd2d, 0x8e67_9c2f_5e44_ff8f, 0xd433_179d_9c8c_b841,
    0x9e19_db92_b4e3_1ba9, 0xeb96_bf6e_badf_77d9, 0xaf87_023b_9bf0_ee6b,
];

#[rustfmt::skip]
static CACHED_POWERS_E: [i16; 87] = [
    -1220, -1193, -1166, -1140, -1113, -1087, -1060, -1034, -1007,  -980,
     -954,  -927,  -901,  -874,  -847,  -821,  -794,  -768,  -741,  -715,
     -688,  -661,  -635,  -608,  -582,  -555,  -529,  -502,  -475,  -449,
     -422,  -396,  -369,  -343,  -316,  -289,  -263,  -236,  -210,  -183,
     -157,  -130,  -103,   -77,   -50,   -24,     3,    30,    56,    83,
      109,   136,   162,   189,   216,   242,   269,   295,   322,   348,
      375,   402,   428,   455,   481,   508,   534,   561,   588,   614,
      641,   667,   694,   720,   747,   774,   800,   827,   853,   880,
      907,   933,   960,   986,  1013,  1039,  1066,
];

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
fn get_cached_power(e: i32) -> (DiyFp, i32) {
    let dk = f64::from(-61 - e) * 0.301_029_995_663_981_14 + 347.0;
    let mut k = dk as i32;
    if dk - f64::from(k) > 0.0 {
        k += 1;
    }
    let index = ((k >> 3) + 1) as usize;
    let big_k = -(-348 + (index << 3) as i32);
    (
        DiyFp {
            f: CACHED_POWERS_F[index],
            e: i32::from(CACHED_POWERS_E[index]),
        },
        big_k,
    )
}

fn count_decimal_digit32(n: u32) -> u32 {
    match n {
        0..=9 => 1,
        10..=99 => 2,
        100..=999 => 3,
        1000..=9999 => 4,
        10000..=99999 => 5,
        100_000..=999_999 => 6,
        1_000_000..=9_999_999 => 7,
        10_000_000..=99_999_999 => 8,
        _ => 9,
    }
}

fn grisu_round(
    buffer: &mut [u8],
    len: usize,
    delta: u64,
    mut rest: u64,
    ten_kappa: u64,
    wp_w: u64,
) {
    while rest < wp_w
        && delta - rest >= ten_kappa
        && (rest + ten_kappa < wp_w || wp_w - rest > rest + ten_kappa - wp_w)
    {
        buffer[len - 1] -= 1;
        rest += ten_kappa;
    }
}

const POW10: [u64; 20] = [
    1,
    10,
    100,
    1000,
    10_000,
    100_000,
    1_000_000,
    10_000_000,
    100_000_000,
    1_000_000_000,
    10_000_000_000,
    100_000_000_000,
    1_000_000_000_000,
    10_000_000_000_000,
    100_000_000_000_000,
    1_000_000_000_000_000,
    10_000_000_000_000_000,
    100_000_000_000_000_000,
    1_000_000_000_000_000_000,
    10_000_000_000_000_000_000,
];

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
fn digit_gen(w: DiyFp, mp: DiyFp, mut delta: u64, buffer: &mut [u8], k: &mut i32) -> usize {
    let one = DiyFp {
        f: 1u64 << -mp.e,
        e: mp.e,
    };
    let wp_w = mp - w;
    let mut p1 = (mp.f >> -one.e) as u32;
    let mut p2 = mp.f & (one.f - 1);
    let mut kappa = count_decimal_digit32(p1) as i32;
    let mut len = 0usize;

    while kappa > 0 {
        let p = POW10[(kappa - 1) as usize] as u32;
        let d = p1 / p;
        p1 %= p;
        if d != 0 || len != 0 {
            buffer[len] = b'0' + d as u8;
            len += 1;
        }
        kappa -= 1;
        let tmp = (u64::from(p1) << -one.e) + p2;
        if tmp <= delta {
            *k += kappa;
            grisu_round(
                buffer,
                len,
                delta,
                tmp,
                POW10[kappa as usize] << -one.e,
                wp_w.f,
            );
            return len;
        }
    }

    loop {
        p2 = p2.wrapping_mul(10);
        delta = delta.wrapping_mul(10);
        let d = (p2 >> -one.e) as u8;
        if d != 0 || len != 0 {
            buffer[len] = b'0' + d;
            len += 1;
        }
        p2 &= one.f - 1;
        kappa -= 1;
        if p2 < delta {
            *k += kappa;
            let index = -kappa;
            let scale = if index < 20 { POW10[index as usize] } else { 0 };
            grisu_round(buffer, len, delta, p2, one.f, wp_w.f.wrapping_mul(scale));
            return len;
        }
    }
}

fn grisu2(value: f64, buffer: &mut [u8]) -> (usize, i32) {
    let v = DiyFp::from_f64(value);
    let (w_m, w_p) = v.normalized_boundaries();
    let (c_mk, mut k) = get_cached_power(w_p.e);
    let w = v.normalize() * c_mk;
    let mut wp = w_p * c_mk;
    let mut wm = w_m * c_mk;
    wm.f += 1;
    wp.f -= 1;
    let len = digit_gen(w, wp, wp.f - wm.f, buffer, &mut k);
    (len, k)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn write_exponent(mut k: i32, out: &mut Vec<u8>) {
    if k < 0 {
        out.push(b'-');
        k = -k;
    }
    if k >= 100 {
        out.push(b'0' + (k / 100) as u8);
        k %= 100;
        out.push(b'0' + (k / 10) as u8);
        out.push(b'0' + (k % 10) as u8);
    } else if k >= 10 {
        out.push(b'0' + (k / 10) as u8);
        out.push(b'0' + (k % 10) as u8);
    } else {
        out.push(b'0' + k as u8);
    }
}

/// Lays out `length` Grisu digits with decimal exponent `k`; returns the bytes to emit.
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation
)]
fn prettify(digits: &[u8], k: i32, max_decimal_places: i32, out: &mut Vec<u8>) {
    let length = digits.len() as i32;
    let kk = length + k;
    if 0 <= k && kk <= 21 {
        out.extend_from_slice(digits);
        out.resize(out.len() + k as usize, b'0');
        out.extend_from_slice(b".0");
    } else if 0 < kk && kk <= 21 {
        let mut buf: Vec<u8> = Vec::with_capacity(digits.len() + 1);
        buf.extend_from_slice(&digits[..kk as usize]);
        buf.push(b'.');
        buf.extend_from_slice(&digits[kk as usize..]);
        if 0 > k + max_decimal_places {
            let mut end = (kk + 2) as usize;
            let mut i = kk + max_decimal_places;
            while i > kk + 1 {
                if buf[i as usize] != b'0' {
                    end = (i + 1) as usize;
                    break;
                }
                i -= 1;
            }
            out.extend_from_slice(&buf[..end]);
        } else {
            out.extend_from_slice(&buf);
        }
    } else if -6 < kk && kk <= 0 {
        let offset = (2 - kk) as usize;
        let mut buf: Vec<u8> = Vec::with_capacity(offset + digits.len());
        buf.extend_from_slice(b"0.");
        buf.resize(offset, b'0');
        buf.extend_from_slice(digits);
        if length - kk > max_decimal_places {
            let mut end = 3usize;
            let mut i = max_decimal_places + 1;
            while i > 2 {
                if buf[i as usize] != b'0' {
                    end = (i + 1) as usize;
                    break;
                }
                i -= 1;
            }
            out.extend_from_slice(&buf[..end]);
        } else {
            out.extend_from_slice(&buf);
        }
    } else if kk < -max_decimal_places {
        out.extend_from_slice(b"0.0");
    } else if length == 1 {
        out.push(digits[0]);
        out.push(b'e');
        write_exponent(kk - 1, out);
    } else {
        out.push(digits[0]);
        out.push(b'.');
        out.extend_from_slice(&digits[1..]);
        out.push(b'e');
        write_exponent(kk - 1, out);
    }
}

/// `internal::dtoa(value, buffer, maxDecimalPlaces)` appended to `out`.
///
/// # Panics
/// Never for finite input; non-finite values are a caller error (rapidjson asserts too).
pub fn write_dtoa(value: f64, max_decimal_places: i32, out: &mut String) {
    debug_assert!(value.is_finite());
    let mut bytes = Vec::with_capacity(32);
    if value == 0.0 {
        if value.is_sign_negative() {
            bytes.push(b'-');
        }
        bytes.extend_from_slice(b"0.0");
    } else {
        let mut v = value;
        if v < 0.0 {
            bytes.push(b'-');
            v = -v;
        }
        let mut digits = [0u8; 32];
        let (len, k) = grisu2(v, &mut digits);
        prettify(&digits[..len], k, max_decimal_places, &mut bytes);
    }
    out.push_str(std::str::from_utf8(&bytes).expect("dtoa emits ASCII"));
}

/// `internal::dtoa` as a `String`. `value` must be finite.
#[must_use]
pub fn dtoa(value: f64, max_decimal_places: i32) -> String {
    let mut s = String::new();
    write_dtoa(value, max_decimal_places, &mut s);
    s
}
