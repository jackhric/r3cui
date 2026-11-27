//! The demo has no microphone: while the voice key is held, a made-up voice (`meter::made_up`) feeds the aurora instead.

use crate::app::meter;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const TICK: Duration = Duration::from_millis(60);

/// The session talking; 0 for none.
static TALKING: AtomicU32 = AtomicU32::new(0);

pub(crate) fn talk(session: u32) {
    TALKING.store(session, Ordering::SeqCst);
    tokio::spawn(async move {
        let mut t = 0.0f32;
        while TALKING.load(Ordering::SeqCst) == session {
            meter::hear(meter::made_up(t));
            tokio::time::sleep(TICK).await;
            t += TICK.as_secs_f32();
        }
    });
}

pub(crate) fn stop(session: u32) {
    let _ = TALKING.compare_exchange(session, 0, Ordering::SeqCst, Ordering::SeqCst);
}
