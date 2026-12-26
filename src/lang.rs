//! Langues des messages et des voix.

use std::sync::atomic::{AtomicU8, Ordering};

use clap::ValueEnum;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Lang {
    Fr,
    En,
    De,
    It,
}

/// Langue des messages, commune à tout le programme.
static CURRENT: AtomicU8 = AtomicU8::new(Lang::En as u8);

impl Lang {
    pub fn current() -> Self {
        let current = CURRENT.load(Ordering::Relaxed);
        *Self::value_variants().iter().find(|lang| **lang as u8 == current).expect("langue connue")
    }

    pub fn set_current(self) {
        CURRENT.store(self as u8, Ordering::Relaxed);
    }

    /// « fr », « fr-CH » ou « fr_CH.UTF-8 » → français.
    pub fn parse(locale: &str) -> Option<Self> {
        Self::from_str(locale.get(..2)?, true).ok()
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Fr => "fr",
            Self::En => "en",
            Self::De => "de",
            Self::It => "it",
        }
    }
}

/// `msg!("fr", "en", "de", "it", arguments…)`, comme `format!`, dans la langue courante.
/// `msg!(langue => …)` impose la langue.
#[macro_export]
macro_rules! msg {
    ($lang:expr => $fr:literal, $en:literal, $de:literal, $it:literal $(, $arg:expr)* $(,)?) => {
        match $lang {
            $crate::lang::Lang::Fr => format!($fr $(, $arg)*),
            $crate::lang::Lang::En => format!($en $(, $arg)*),
            $crate::lang::Lang::De => format!($de $(, $arg)*),
            $crate::lang::Lang::It => format!($it $(, $arg)*),
        }
    };
    ($($rest:tt)*) => { $crate::msg!($crate::lang::Lang::current() => $($rest)*) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales() {
        assert_eq!(Lang::parse("fr-CH"), Some(Lang::Fr));
        assert_eq!(Lang::parse("de_DE.UTF-8"), Some(Lang::De));
        assert_eq!(Lang::parse("C"), None);
        assert_eq!(msg!(Lang::It => "un {}", "a {}", "ein {}", "uno {}", 1), "uno 1");
    }
}
