//! Unit tests for `discovery_java::keepalive`: challenge timing, matching and timeout disconnects.
//!
//! Why: too strict disconnects slow players, too loose keeps dead ones.

use std::time::{Duration, Instant};

use super::keepalive::*;

#[test]
fn test_keepalive_challenge_response_success() {
    let mut tracker = KeepAliveTracker::new(300);
    assert!(!tracker.has_pending_challenge());

    // Issue challenge at tick 100
    let challenge_id = 9876543210_i64;
    assert_eq!(
        tracker
            .issue_challenge(100, Instant::now(), challenge_id)
            .unwrap(),
        challenge_id
    );
    assert!(tracker.has_pending_challenge());

    tracker
        .handle_response(104, Instant::now(), challenge_id)
        .unwrap();
    assert!(!tracker.has_pending_challenge());
}

#[test]
fn test_duplicate_in_flight_challenge_rejected() {
    let mut tracker = KeepAliveTracker::new(300);
    tracker.issue_challenge(100, Instant::now(), 1111).unwrap();

    // Issuing a second challenge while the first is in-flight must fail
    let err = tracker
        .issue_challenge(105, Instant::now(), 2222)
        .unwrap_err();
    assert_eq!(err, KeepAliveError::ChallengeAlreadyPending);
}

#[test]
fn test_mismatched_challenge_rejected() {
    let mut tracker = KeepAliveTracker::new(300);
    tracker.issue_challenge(100, Instant::now(), 1111).unwrap();

    // Client responds with wrong challenge ID
    let err = tracker
        .handle_response(102, Instant::now(), 9999)
        .unwrap_err();
    assert_eq!(
        err,
        KeepAliveError::MismatchedChallenge {
            expected: 1111,
            received: 9999
        }
    );
}

#[test]
fn test_keepalive_timeout_detection() {
    let mut tracker = KeepAliveTracker::new(300); // 300 ticks timeout
    tracker.issue_challenge(100, Instant::now(), 12345).unwrap();

    // At tick 399: not timed out yet (299 ticks elapsed)
    assert!(!tracker.is_timed_out(399));

    // At tick 401: timed out (301 ticks elapsed > 300)
    assert!(tracker.is_timed_out(401));

    // Responding after timeout threshold fails with TimedOut
    let err = tracker
        .handle_response(401, Instant::now(), 12345)
        .unwrap_err();
    assert_eq!(err, KeepAliveError::TimedOut);
}

#[test]
fn the_latency_shown_goes_a_quarter_of_the_way() {
    // The official server showed these numbers for a client that answered after so long.
    let mut tracker = KeepAliveTracker::default();
    assert_eq!(tracker.latency_ms(), 0);
    for (after_ms, shown) in [(300, 75), (300, 131), (302, 173), (0, 129)] {
        let sent = Instant::now();
        tracker.issue_challenge(100, sent, 1).unwrap();
        let now = sent + Duration::from_millis(after_ms);
        tracker.handle_response(106, now, 1).unwrap();
        assert_eq!(tracker.latency_ms(), shown);
    }
}
