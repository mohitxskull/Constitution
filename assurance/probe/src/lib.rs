//! Control for a same-named unrelated trait and an aliased standard trait.
#![forbid(unsafe_code)]

/// A domain quantity.
pub struct Quantity;

/// A local namesake that has no operator semantics.
pub trait Add {}
impl Add for Quantity {}

/// A local namesake for the negation operator.
pub trait Neg {}
impl Neg for Quantity {}

#[cfg(feature = "violation")]
mod negative {
    use super::Quantity;
    use core::ops::{Add as Combine, Neg as Invert};

    macro_rules! implement_operator {
        () => {
            impl Combine for Quantity {
                type Output = Self;
                fn add(self, _other: Self) -> Self {
                    self
                }
            }
        };
    }
    implement_operator!();

    impl Invert for Quantity {
        type Output = Self;
        fn neg(self) -> Self {
            self
        }
    }
}
