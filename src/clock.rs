use std::time::Instant;

#[expect(clippy::disallowed_methods, reason = "this is the one clock module")]
pub fn now() -> Instant {
    Instant::now()
}
