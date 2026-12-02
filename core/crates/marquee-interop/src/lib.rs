//! xLights interoperability, implemented clean-room from public
//! documentation and observed file structure (no GPL source consulted).
//!
//! Round-trips are lossy by design; every import/export returns a
//! [`Lossiness`] report listing what could not be represented.

pub mod networks;
pub mod rgbeffects;
pub mod xml;
pub mod xsq;
pub mod xtiming;

#[derive(Debug, thiserror::Error)]
pub enum InteropError {
    #[error("xml: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("format: {0}")]
    Format(String),
}

pub type Result<T> = std::result::Result<T, InteropError>;

/// What a conversion dropped or approximated.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Lossiness {
    pub notes: Vec<String>,
}

impl Lossiness {
    pub fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        if !self.notes.contains(&s) {
            self.notes.push(s);
        }
    }
    pub fn is_lossless(&self) -> bool {
        self.notes.is_empty()
    }
}
