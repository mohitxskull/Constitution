//! Overflow policy taxonomy for bounded queues (`[MEM-10]`).

/// Declared behavior of a bounded queue when every slot is occupied.
///
/// Each variant names the queue class it serves so a reviewer can check that a channel's
/// policy matches the consequence of losing an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowPolicy {
    /// Reject the newest item at ingress and return it to the caller.
    ///
    /// Serves command and order admission: an overwritten command is worse than a visible
    /// rejection, and the caller keeps the rejected value.
    RejectAtIngress,
    /// Evict the oldest item so the newest item is retained.
    ///
    /// Serves sensor and market tick streams: a stale observation has no value once a
    /// fresher one exists, and the newest value is the one that matters.
    CoalesceLatest,
    /// Latch a halt signal and return the item to the caller.
    ///
    /// Serves safety interlock events: a full ring must surface a halt the caller can act
    /// on (transition to safe hold) rather than silently losing the event.
    FailSafeHalt,
}
