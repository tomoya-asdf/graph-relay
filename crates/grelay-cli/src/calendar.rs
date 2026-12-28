//! 週の開始日と終了日を指定地域で計算してから UTC に直す。
use grelay_core::{Error, Result};
pub(super) fn calendar(now: jiff::Zoned, week: bool, zone: &str) -> Result<String> {
    use jiff::ToSpan;
    let bad = |_| Error::input("invalid time zone or calendar date");
    let now = if zone == "local" {
        now
    } else {
        now.in_tz(zone).map_err(bad)?
    };
    let back = if week {
        now.weekday().to_monday_zero_offset()
    } else {
        0
    };
    let start = now
        .checked_sub(back.days())
        .map_err(bad)?
        .start_of_day()
        .map_err(bad)?;
    let end = start
        .checked_add(if week { 7.days() } else { 1.day() })
        .map_err(bad)?
        .start_of_day()
        .map_err(bad)?;
    Ok(format!(
        "/me/calendarView?startDateTime={}&endDateTime={}",
        start.timestamp(),
        end.timestamp()
    ))
}
#[test]
fn dates() {
    assert!(
        calendar("2024-02-29T10:00Z[UTC]".parse().unwrap(), false, "UTC")
            .unwrap()
            .contains("2024-02-29")
    );
    assert!(
        calendar("2024-02-29T10:00Z[UTC]".parse().unwrap(), true, "UTC")
            .unwrap()
            .contains("2024-02-26")
    )
}

#[test]
fn dst() {
    let now = "2026-03-08T12:00Z[UTC]".parse().unwrap();
    let p = calendar(now, false, "America/New_York").unwrap();
    assert!(p.contains("05:00:00Z") && p.ends_with("04:00:00Z"));
    assert!(calendar(jiff::Zoned::now(), false, "unknown/bad").is_err())
}
