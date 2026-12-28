//! Java Edition keep-alive challenge-response tracking.
//!
//! Why: a player whose connection died without a goodbye would otherwise stay
//! in the world for ever.
//!
//! Measures the latency and notices when an answer takes too long. The latency that is shown
//! goes a quarter of the way to each new measurement, as on the official 26.3 server.
//!
//! # Protocol Specification
//!
//! - **Keep Alive Challenge**: Server periodically emits a 64-bit integer challenge (`KeepAliveId`).
//!   Only one keep-alive challenge may be in-flight at any time per connection.
//! - **Timeout Window**: If a client does not acknowledge the pending challenge within
//!   15 seconds (300 ticks at 20 TPS), the connection is terminated with a timeout error.

use std::fmt;
use std::time::Instant;

/// Default keep-alive timeout in server ticks (15 seconds = 300 ticks).
pub const DEFAULT_TIMEOUT_TICKS: u64 = 300;

/// The part of the latency that is shown which a new measurement leaves as it is.
const KEPT_QUARTERS: u64 = 3;

/// Errors arising during keep-alive tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepAliveError {
    ChallengeAlreadyPending,
    NoPendingChallenge,
    MismatchedChallenge { expected: i64, received: i64 },
    TimedOut,
}

impl fmt::Display for KeepAliveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChallengeAlreadyPending => {
                write!(f, "a keep-alive challenge is already in-flight")
            }
            Self::NoPendingChallenge => {
                write!(f, "received keep-alive response with no challenge pending")
            }
            Self::MismatchedChallenge { expected, received } => {
                write!(
                    f,
                    "mismatched keep-alive challenge ID: expected {expected}, got {received}"
                )
            }
            Self::TimedOut => write!(f, "keep-alive response timed out"),
        }
    }
}

impl std::error::Error for KeepAliveError {}

/// Tracks in-flight keep-alive challenges and computes connection latency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAliveTracker {
    /// The challenge in flight, and the tick and moment in which it was sent.
    pending_challenge: Option<(i64, u64, Instant)>,
    timeout_ticks: u64,
    latency_ms: u32,
}

impl Default for KeepAliveTracker {
    fn default() -> Self {
        Self::new(DEFAULT_TIMEOUT_TICKS)
    }
}

impl KeepAliveTracker {
    pub const fn new(timeout_ticks: u64) -> Self {
        Self {
            pending_challenge: None,
            timeout_ticks: if timeout_ticks == 0 {
                DEFAULT_TIMEOUT_TICKS
            } else {
                timeout_ticks
            },
            latency_ms: 0,
        }
    }

    #[inline]
    pub const fn has_pending_challenge(&self) -> bool {
        self.pending_challenge.is_some()
    }

    /// Issues a new keep-alive challenge to be sent to the client.
    ///
    /// Fails with `ChallengeAlreadyPending` if a previous challenge is awaiting response.
    pub fn issue_challenge(
        &mut self,
        current_tick: u64,
        now: Instant,
        challenge_id: i64,
    ) -> Result<i64, KeepAliveError> {
        if self.pending_challenge.is_some() {
            return Err(KeepAliveError::ChallengeAlreadyPending);
        }
        self.pending_challenge = Some((challenge_id, current_tick, now));
        Ok(challenge_id)
    }

    /// Processes a client's response to a keep-alive challenge.
    ///
    /// Validates the challenge ID, takes the latency in, and clears the pending challenge.
    pub fn handle_response(
        &mut self,
        current_tick: u64,
        now: Instant,
        received_id: i64,
    ) -> Result<(), KeepAliveError> {
        let (expected_id, sent_tick, sent_at) = self
            .pending_challenge
            .take()
            .ok_or(KeepAliveError::NoPendingChallenge)?;

        if expected_id != received_id {
            return Err(KeepAliveError::MismatchedChallenge {
                expected: expected_id,
                received: received_id,
            });
        }

        let elapsed_ticks = current_tick.saturating_sub(sent_tick);
        if elapsed_ticks > self.timeout_ticks {
            return Err(KeepAliveError::TimedOut);
        }

        let measured = now.saturating_duration_since(sent_at).as_millis() as u64;
        let shown = u64::from(self.latency_ms) * KEPT_QUARTERS;
        let latency = shown.saturating_add(measured) / (KEPT_QUARTERS + 1);
        self.latency_ms = u32::try_from(latency).unwrap_or(u32::MAX);
        Ok(())
    }

    /// The latency to show for this connection, in milliseconds.
    pub const fn latency_ms(&self) -> u32 {
        self.latency_ms
    }

    /// Checks whether the in-flight challenge has exceeded the timeout threshold.
    pub fn is_timed_out(&self, current_tick: u64) -> bool {
        match self.pending_challenge {
            Some((_, sent_tick, _)) => current_tick.saturating_sub(sent_tick) > self.timeout_ticks,
            None => false,
        }
    }
}
