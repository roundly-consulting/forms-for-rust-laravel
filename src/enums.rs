//! The package's closed sets, with the PHP twin's values.

use enums_for_rust_laravel::Helpers;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Where a submission (a row or the whole aggregate) is in its lifecycle: `draft` → `final`, then
/// with reviews on `pending` → `approved` / `rejected` (a decided one may be reopened).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionStatus {
    /// Saved, not submitted yet.
    Draft,
    /// Submitted.
    Final,
    /// Waiting for its reviewers.
    Pending,
    /// Approved by its reviewers.
    Approved,
    /// Rejected by its reviewers.
    Rejected,
}

impl SubmissionStatus {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Final => "final",
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    /// Whether it is a draft.
    #[must_use]
    pub const fn is_draft(self) -> bool {
        matches!(self, Self::Draft)
    }

    /// Whether it is submitted for good: final or approved.
    #[must_use]
    pub const fn is_finalized(self) -> bool {
        matches!(self, Self::Final | Self::Approved)
    }

    /// Whether it waits for its reviewers.
    #[must_use]
    pub const fn is_pending_approval(self) -> bool {
        matches!(self, Self::Pending)
    }

    /// Whether it is approved.
    #[must_use]
    pub const fn is_approved(self) -> bool {
        matches!(self, Self::Approved)
    }

    /// Whether it is rejected.
    #[must_use]
    pub const fn is_rejected(self) -> bool {
        matches!(self, Self::Rejected)
    }

    /// Whether a review may be opened on it: anything but a draft.
    #[must_use]
    pub const fn is_reviewable(self) -> bool {
        !matches!(self, Self::Draft)
    }

    /// Whether nothing moves it on by itself: final, approved or rejected.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Final | Self::Approved | Self::Rejected)
    }

    /// Whether it may move to `to` (staying put always may).
    #[must_use]
    pub fn can_transition_to(self, to: Self) -> bool {
        self == to || self.allowed_transitions().contains(&to)
    }

    /// The statuses it may move to.
    #[must_use]
    pub const fn allowed_transitions(self) -> &'static [Self] {
        match self {
            Self::Draft => &[Self::Final],
            Self::Final => &[Self::Pending, Self::Approved, Self::Rejected],
            Self::Pending => &[Self::Approved, Self::Rejected],
            Self::Approved => &[Self::Pending, Self::Rejected],
            Self::Rejected => &[Self::Pending, Self::Approved],
        }
    }
}

impl std::fmt::Display for SubmissionStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle() {
        use SubmissionStatus::{Approved, Draft, Final, Pending, Rejected};
        assert!(Draft.can_transition_to(Final));
        assert!(!Draft.can_transition_to(Pending));
        assert!(Final.can_transition_to(Final));
        assert!(Rejected.can_transition_to(Approved));
        assert!(!Pending.can_transition_to(Final));
        assert!(Approved.is_finalized() && Final.is_finalized() && !Pending.is_finalized());
        assert!(!Draft.is_reviewable() && Final.is_reviewable());
        assert!(Rejected.is_terminal() && !Pending.is_terminal());
        assert!(Draft.is_draft() && Pending.is_pending_approval() && Approved.is_approved() && Rejected.is_rejected());
        assert_eq!(Final.to_string(), "final");
    }
}
