//! The language of the windows, and their messages in it. `triad` and each host of its windows
//! have their own Project Fluent catalogues, and use the same language, plural rules and
//! fallback to English (`DESIGN.md` §E3.6).

mod catalogues;
mod locale;
#[cfg(feature = "testing")]
pub mod testing;

pub use catalogues::{Arg, Catalogues};
pub use locale::{Locale, current, fix};
