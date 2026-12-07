//! Bit-level accessors reproducing GCC/Clang bitfield layout on little-endian targets.
//!
//! C++ packs consecutive bitfields of the same underlying type LSB-first into one storage word, in
//! declaration order. [`bitfield!`](crate::bitfield) takes the fields of each word in that same
//! order, derives the shifts, and fails to compile unless the widths sum to exactly the word size.

#[cfg(target_endian = "big")]
compile_error!("the Valhalla tile format is little-endian; big-endian targets are not supported");

#[inline(always)]
#[must_use]
pub const fn mask(width: u32) -> u64 {
    if width >= 64 { u64::MAX } else { (1u64 << width) - 1 }
}

#[inline(always)]
#[must_use]
pub const fn get_bits(word: u64, shift: u32, width: u32) -> u64 {
    (word >> shift) & mask(width)
}

/// Stores `value` truncated to `width` bits, as a C++ bitfield assignment does.
#[inline(always)]
#[must_use]
pub const fn set_bits(word: u64, shift: u32, width: u32, value: u64) -> u64 {
    let m = mask(width) << shift;
    (word & !m) | ((value << shift) & m)
}

/// Port of `midgard::OverwriteBits`: replace the `len`-bit group number `pos`. Like the C++,
/// `src` is not masked, so an oversized value spills into the following groups.
#[inline(always)]
#[must_use]
pub const fn overwrite_bits(dst: u32, src: u32, pos: u32, len: u32) -> u32 {
    let shift = pos * len;
    let m = (((1u64 << len) - 1) as u32).wrapping_shl(shift);
    (dst & !m) | src.wrapping_shl(shift)
}

/// Port of `midgard::OverwriteBit`.
#[inline(always)]
#[must_use]
pub const fn overwrite_bit(dst: u32, src: u32, pos: u32) -> u32 {
    let m = 1u32.wrapping_shl(pos);
    (dst & !m) | src.wrapping_shl(pos)
}

/// Conversion of a field value out of its raw bits.
pub trait FromBits {
    fn from_bits(bits: u64) -> Self;
}

/// Conversion of a field value into raw bits.
pub trait IntoBits {
    fn into_bits(self) -> u64;
}

impl FromBits for bool {
    #[inline(always)]
    fn from_bits(bits: u64) -> Self {
        bits != 0
    }
}
impl IntoBits for bool {
    #[inline(always)]
    fn into_bits(self) -> u64 {
        u64::from(self)
    }
}

macro_rules! int_bits {
    ($($t:ty),*) => {$(
        impl FromBits for $t {
            #[inline(always)]
            fn from_bits(bits: u64) -> Self { bits as $t }
        }
        impl IntoBits for $t {
            #[inline(always)]
            fn into_bits(self) -> u64 { self as u64 }
        }
    )*};
}
int_bits!(u8, u16, u32, u64);

/// Generates accessors for C++ bitfields.
///
/// ```ignore
/// bitfield! { MyStruct {
///     word0: u64 {
///         pub endnode -> u64, pub set_endnode: 46,
///         pub forward -> bool, pub set_forward: 1,
///         spare -> u64, set_spare: 17,
///     }
/// }}
/// ```
/// Getter and setter visibilities are independent; an omitted visibility makes the accessor
/// private. Setters truncate to the field width like a C++ bitfield assignment.
#[macro_export]
macro_rules! bitfield {
    ($ty:ident { $( $word:ident : $wty:ty {
        $( $(#[$m:meta])* $gvis:vis $get:ident -> $rty:ty, $svis:vis $set:ident : $width:literal ),* $(,)?
    } )* }) => {
        #[allow(dead_code, clippy::cast_possible_truncation, clippy::cast_lossless)]
        impl $ty {
            $( $crate::bitfield!(@fields $word $wty, 0u32;
                $( $(#[$m])* $gvis $get -> $rty, $svis $set : $width ),* ); )*
        }
        $( const _: () = assert!(
            0u32 $(+ $width)* == <$wty>::BITS,
            concat!(stringify!($ty), "::", stringify!($word), ": field widths must fill the word")
        ); )*
    };
    (@fields $word:ident $wty:ty, $shift:expr; ) => {};
    (@fields $word:ident $wty:ty, $shift:expr;
        $(#[$m:meta])* $gvis:vis $get:ident -> $rty:ty, $svis:vis $set:ident : $width:literal
        $(, $($rest:tt)*)?) => {
        $(#[$m])*
        #[inline(always)]
        #[must_use]
        $gvis fn $get(&self) -> $rty {
            <$rty as $crate::bitfield::FromBits>::from_bits(
                $crate::bitfield::get_bits(self.$word as u64, $shift, $width))
        }
        #[inline(always)]
        $svis fn $set(&mut self, value: $rty) {
            self.$word = $crate::bitfield::set_bits(
                self.$word as u64, $shift, $width,
                <$rty as $crate::bitfield::IntoBits>::into_bits(value)) as $wty;
        }
        $crate::bitfield!(@fields $word $wty, $shift + $width; $($($rest)*)?);
    };
}

/// Declares a C-like enum that, like a C++ `enum class`, can hold any value of its underlying
/// type. This matters for fields read from tiles: an out-of-range value stays representable
/// instead of being undefined behaviour or silently remapped.
#[macro_export]
macro_rules! c_enum {
    ($(#[$m:meta])* $vis:vis struct $name:ident($repr:ty) {
        $( $(#[$vm:meta])* $var:ident = $val:expr ),* $(,)?
    }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
        #[repr(transparent)]
        $vis struct $name(pub $repr);

        #[allow(non_upper_case_globals)]
        impl $name {
            $( $(#[$vm])* pub const $var: Self = Self($val); )*

            /// Every named value, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$var),*];

            /// The Rust name of this value, or `None` for a value with no name.
            #[must_use]
            pub const fn name(self) -> Option<&'static str> {
                $( if self.0 == $val { return Some(stringify!($var)); } )*
                None
            }
        }

        impl ::core::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                match self.name() {
                    Some(n) => write!(f, concat!(stringify!($name), "::{}"), n),
                    None => write!(f, concat!(stringify!($name), "({})"), self.0),
                }
            }
        }

        impl $crate::bitfield::FromBits for $name {
            #[inline(always)]
            fn from_bits(bits: u64) -> Self { Self(bits as $repr) }
        }
        impl $crate::bitfield::IntoBits for $name {
            #[inline(always)]
            fn into_bits(self) -> u64 { self.0 as u64 }
        }
        impl From<$name> for $repr {
            #[inline(always)]
            fn from(v: $name) -> $repr { v.0 }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct T {
        a: u64,
        b: u32,
    }
    bitfield! { T {
        a: u64 {
            pub x -> u64, pub set_x: 46,
            pub y -> bool, pub set_y: 1,
            pub z -> u32, pub set_z: 17,
        }
        b: u32 {
            pub p -> u32, pub set_p: 31,
            pub q -> bool, pub set_q: 1,
        }
    }}

    #[test]
    fn lsb_first_layout() {
        let mut t = T::default();
        t.set_x(u64::MAX);
        assert_eq!(t.a, (1 << 46) - 1);
        t.set_y(true);
        assert_eq!(t.a >> 46, 1);
        t.set_z(1);
        assert_eq!(t.a >> 47, 1);
        t.set_x(0);
        assert_eq!(t.a, (1 << 46) | (1 << 47));
        t.set_q(true);
        assert_eq!(t.b, 0x8000_0000);
        assert_eq!(t.p(), 0);
    }

    #[test]
    fn overwrite() {
        assert_eq!(overwrite_bits(0, 7, 2, 3), 7 << 6);
        assert_eq!(overwrite_bits(u32::MAX, 0, 1, 1), u32::MAX - 2);
    }
}
