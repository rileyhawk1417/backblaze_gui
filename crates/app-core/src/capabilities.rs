//! Feature-capability plumbing that travels with the app configuration.
//!
//! Day-one plumbing per `plan_review_01.md` D6: the *configuration axis* exists
//! from the first commit so the deferred edition split (Phase 6 / T025) is a
//! config flip, not a refactor. Two standing laws attach to this type:
//!
//! 1. UI visibility is not enforcement — gated operations must also be checked
//!    in the core when they exist (audited in T025).
//! 2. This type stays DTO-simple: plain data, no behavior, no serialization
//!    until the bridge needs it (T002 decides the transport format).

/// Provisional **Personal** preset. Field set is the contract; defaults are
/// provisional until T025 (Family sketch lives there too).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppCapabilities {
    /// Multiple B2 connections (accounts/keys) per profile. Family feature.
    pub multi_connection: bool,
    /// Version history browsing + restore (Personal keeps the basic form).
    pub version_management: bool,
    /// Permanent version deletion (distinct from hide-marker).
    pub permanent_delete: bool,
    /// Share links for private buckets. Family feature.
    pub sharing_links: bool,
    /// Bucket-wide deep search tier (T018 tier 3).
    pub deep_search: bool,
}

impl Default for AppCapabilities {
    /// Personal edition baseline (D6: single edition shipped until Phase 6).
    fn default() -> Self {
        Self {
            multi_connection: false,
            version_management: true,
            permanent_delete: true,
            sharing_links: false,
            deep_search: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AppCapabilities;

    #[test]
    fn personal_preset_shape() {
        let caps = AppCapabilities::default();
        assert!(
            caps.version_management,
            "personal keeps basic version history"
        );
        assert!(
            caps.permanent_delete,
            "destructive ops exist but stay confirm-heavy in UX"
        );
        assert!(
            caps.deep_search,
            "search is a core promise, not an edition differentiator"
        );
        assert!(!caps.multi_connection, "personal is single-connection (D6)");
        assert!(
            !caps.sharing_links,
            "sharing lands with the family edition (T025 may revisit)"
        );
    }
}
