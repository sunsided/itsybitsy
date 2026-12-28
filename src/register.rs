//! Bit fields in single integers, such as hardware registers.

/// An integer with bit fields at compile-time positions.
///
/// `read::<OFFSET, WIDTH>()` compiles to a shift and a mask. All methods are `const fn`.
/// Fields that do not fit in the integer fail to compile. For memory-mapped registers, wrap
/// the value of a volatile read and write the result back:
///
/// ```
/// use itsybitsy::Register;
///
/// # let mut memory = 0b0011_0000_u32;
/// # let control: *mut u32 = &mut memory;
/// // SAFETY: `control` points to a register that may be read and written.
/// let mut register = Register::new(unsafe { control.read_volatile() });
/// assert_eq!(register.read::<3, 5>(), 0b110);
///
/// register.write::<8, 4>(0b1010);
/// // SAFETY: as above.
/// unsafe { control.write_volatile(register.get()) };
/// # assert_eq!(memory, 0b1010_0011_0000);
/// ```
///
/// A field that is too wide does not compile:
///
/// ```compile_fail
/// itsybitsy::Register::new(0_u8).read::<4, 5>();
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Register<T>(T);

impl<T: Copy> Register<T> {
    /// Wraps a register value.
    #[must_use]
    #[inline]
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Returns the register value.
    #[must_use]
    #[inline]
    pub const fn get(self) -> T {
        self.0
    }
}

/// Rejects fields that do not lie inside a `BITS`-wide integer.
struct FieldCheck<const OFFSET: u32, const WIDTH: u32, const BITS: u32>;

impl<const OFFSET: u32, const WIDTH: u32, const BITS: u32> FieldCheck<OFFSET, WIDTH, BITS> {
    /// Fails to compile for invalid fields.
    const VALID: () = assert!(
        WIDTH > 0 && WIDTH <= BITS && OFFSET <= BITS - WIDTH,
        "the field does not fit in the register"
    );
}

/// Implements [`Register`] for unsigned integers; trait methods could not be `const`.
macro_rules! impl_register {
    ($($type:ty)*) => {$(
        impl Register<$type> {
            /// Returns the field of `WIDTH` bits that starts at bit `OFFSET`.
            #[must_use]
            #[inline]
            pub const fn read<const OFFSET: u32, const WIDTH: u32>(self) -> $type {
                let () = FieldCheck::<OFFSET, WIDTH, { <$type>::BITS }>::VALID;

                (self.0 >> OFFSET) & (<$type>::MAX >> (<$type>::BITS - WIDTH))
            }

            /// Replaces the field of `WIDTH` bits that starts at bit `OFFSET`.
            ///
            /// # Panics
            ///
            /// Panics if `value` has more than `WIDTH` bits. The check disappears when
            /// `value` is known at compile time.
            #[inline]
            #[track_caller]
            pub const fn write<const OFFSET: u32, const WIDTH: u32>(&mut self, value: $type) {
                *self = self.with::<OFFSET, WIDTH>(value);
            }

            /// Returns the register with the field at bit `OFFSET` replaced.
            ///
            /// # Panics
            ///
            /// Panics if `value` has more than `WIDTH` bits.
            #[must_use]
            #[inline]
            #[track_caller]
            pub const fn with<const OFFSET: u32, const WIDTH: u32>(self, value: $type) -> Self {
                let () = FieldCheck::<OFFSET, WIDTH, { <$type>::BITS }>::VALID;
                let mask = <$type>::MAX >> (<$type>::BITS - WIDTH);
                assert!(value <= mask, "the value does not fit in the field");

                Self((self.0 & !(mask << OFFSET)) | (value << OFFSET))
            }
        }
    )*};
}

impl_register!(u8 u16 u32 u64 u128 usize);
