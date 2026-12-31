//! What the registry knows about a demo.

/// One demo of the website. Its id links it to an entry of `tests/demos.toml`.
#[derive(Debug, Clone, Copy)]
pub struct Demo {
    pub id: &'static str,
    /// The viewer and the reports show the others as not ported.
    pub is_ported: bool,
}

impl Demo {
    pub const fn unported(id: &'static str) -> Self {
        Self {
            id,
            is_ported: false,
        }
    }
}
