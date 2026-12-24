//! G0 pure preview of wall time. This cannot authorize dispatch or reserve
//! resources. The runtime must separately debit a trusted monotonic root clock,
//! resource ledger and reconciliation reserve at every step.
const ROOT_SECONDS: u32 = 1_200;
const CLEANUP: u32 = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Estimate {
    pub round_seconds: u32,
    pub total_seconds: u32,
    pub slack_seconds: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Blocker {
    InvalidSuite,
    TooManyRepairs,
    Deadline { required: u32, remaining: u32 },
}

/// No caller-selected timeouts. The shorter profile is for synthetic tests only.
pub fn preview(
    required: u32,
    optional: u32,
    repairs: u32,
    remaining_seconds: u32,
) -> Result<Estimate, Blocker> {
    estimate(
        required,
        optional,
        repairs,
        remaining_seconds,
        (120, 180, 15),
    )
}

fn estimate(
    required: u32,
    optional: u32,
    repairs: u32,
    remaining_seconds: u32,
    (prepare, build, case): (u32, u32, u32),
) -> Result<Estimate, Blocker> {
    if !(1..=16).contains(&required) || optional > 16 - required {
        return Err(Blocker::InvalidSuite);
    }
    if repairs > 2 {
        return Err(Blocker::TooManyRepairs);
    }
    let side = build + CLEANUP + (required + optional) * (case + CLEANUP);
    let round_seconds = prepare + CLEANUP + 2 * side;
    let total_seconds = round_seconds * (1 + repairs);
    let remaining = remaining_seconds.min(ROOT_SECONDS);
    let slack_seconds = remaining
        .checked_sub(total_seconds)
        .ok_or(Blocker::Deadline {
            required: total_seconds,
            remaining,
        })?;
    Ok(Estimate {
        round_seconds,
        total_seconds,
        slack_seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_cleanup_and_optional_cases_are_reserved() {
        assert_eq!(
            preview(3, 1, 0, 930),
            Ok(Estimate {
                round_seconds: 930,
                total_seconds: 930,
                slack_seconds: 0
            })
        );
        assert_eq!(
            preview(4, 0, 0, 929),
            Err(Blocker::Deadline {
                required: 930,
                remaining: 929
            })
        );
        assert_eq!(
            preview(1, 15, 0, u32::MAX),
            Err(Blocker::Deadline {
                required: 2010,
                remaining: 1200
            })
        );
    }

    #[test]
    fn never_silently_drop_promised_repairs_or_use_the_experimental_profile() {
        assert_eq!(
            preview(4, 0, 1, 1200),
            Err(Blocker::Deadline {
                required: 1860,
                remaining: 1200
            })
        );
        assert_eq!(
            estimate(4, 0, 1, 1200, (30, 45, 5)),
            Ok(Estimate {
                round_seconds: 490,
                total_seconds: 980,
                slack_seconds: 220
            })
        );
        assert!(estimate(4, 0, 1, 979, (30, 45, 5)).is_err());
    }

    #[test]
    fn validate_bounds_before_arithmetic() {
        for (req, opt) in [(0, 1), (16, 1), (u32::MAX, 0), (1, u32::MAX)] {
            assert_eq!(preview(req, opt, 0, 1200), Err(Blocker::InvalidSuite));
        }
        assert_eq!(preview(1, 0, u32::MAX, 1200), Err(Blocker::TooManyRepairs));
    }
}
