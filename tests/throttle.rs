use std::time::Duration;

use app::support::throttle::retry_seconds;

#[test]
fn the_wait_is_rounded_up_so_the_next_try_is_allowed() {
    assert_eq!(retry_seconds(Duration::from_millis(11_400)), 12);
    assert_eq!(retry_seconds(Duration::from_secs(12)), 12);
    assert_eq!(retry_seconds(Duration::from_millis(1)), 1);
    assert_eq!(retry_seconds(Duration::ZERO), 1);
}
