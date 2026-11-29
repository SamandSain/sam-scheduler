//! Share percentages of a project's funding allocations (RESOURCES-012). A share is an explicit
//! optional input on an allocation: an exact decimal above 0 and at most 100 with at most four
//! decimal places. The shares of one project may not add to more than 100. A share is never
//! derived from, or used to derive, the allocation amount.
use crate::finance::Record;

/// Most decimal places a share percentage keeps.
pub const SHARE_SCALE: u32 = 4;

/// One share text: exact decimal, above 0, at most 100, at most `SHARE_SCALE` decimal places.
pub fn validate_share(text: &str) -> Result<(), String> {
    let refuse = || "Funding share must be a number above 0 and at most 100 with up to 4 decimal places".to_string();
    let (n, scale) = crate::costs::decimal(text).map_err(|_| refuse())?;
    if scale > SHARE_SCALE || n == 0 || n > 100u128 * 10u128.pow(scale) {
        return Err(refuse());
    }
    Ok(())
}

/// The share as a count of 1/10000 of a percent, so shares add exactly.
fn units(text: &str) -> Result<u128, String> {
    let (n, scale) = crate::costs::decimal(text)?;
    n.checked_mul(10u128.pow(SHARE_SCALE.saturating_sub(scale)))
.ok_or_else(|| "Funding share exceeds arithmetic range".to_string())
}

/// Every allocation share is valid and together they do not exceed 100 percent.
pub fn validate_total(rows: &[Record]) -> Result<(), String> {
    let mut sum = 0u128;
    for row in rows {
        if let Record::Funding { share_percent: Some(share), .. } = row {
            validate_share(share)?;
            sum += units(share)?;
        }
    }
    if sum > 100 * 10u128.pow(SHARE_SCALE) {
        return Err("Funding shares of this project add to more than 100 percent".into());
    }
    Ok(())
}

/// The shares of the project added exactly, written without trailing zeros; `None` when no
/// allocation carries a share.
pub fn total_text(rows: &[Record]) -> Result<Option<String>, String> {
    let mut sum: Option<String> = None;
    for row in rows {
        if let Record::Funding { share_percent: Some(share), .. } = row {
            sum = Some(match sum {
                None => crate::costs::sum("0", share)?,
                Some(s) => crate::costs::sum(&s, share)?,
            });
        }
    }
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costs::Money;

    fn funding(id: &str, share: Option<&str>) -> Record {
        Record::Funding {
            source_id: id.into(),
            amount: Money { currency: "USD".into(), amount: "10".into() },
            share_percent: share.map(str::to_string),
        }
    }

    #[test]
    fn share_accepts_exact_decimals_in_range() {
        for ok in ["100", "0.0001", "33.3333", "50", "12.5"] {
            assert!(validate_share(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn share_refuses_zero_over_range_and_extra_places() {
        for bad in ["0", "0.0", "100.0001", "101", "1.23456", "-1", "abc", ""] {
            assert!(validate_share(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn shares_add_exactly_and_stop_at_one_hundred() {
        let ok = [funding("A", Some("33.3333")), funding("B", Some("66.6667")), funding("C", None)];
        assert!(validate_total(&ok).is_ok());
        assert_eq!(total_text(&ok).unwrap().as_deref(), Some("100"));
        let over = [funding("A", Some("60")), funding("B", Some("40.0001"))];
        assert!(validate_total(&over).is_err());
        assert_eq!(total_text(&[funding("A", None)]).unwrap(), None);
    }
}
