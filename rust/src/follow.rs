//! Following the first remote live: one WebSocket held open while the app is
//! on screen. Remote edits are merged into the session as their frames
//! arrive, and local edits go out as soon as they're made, instead of a sync
//! every few seconds.

use crate::address::Address;
use crate::session::Session;
use crate::sync::Link;
use crate::XtxpError;
use std::sync::Mutex;
use std::time::Duration;
use xtxp_wire::{Event, Input, Output, Peer};

/// How long a quiet socket waits before looking for local edits and asking
/// the app whether to go on: short, so a drag streams at its own pace.
pub const TICK: Duration = Duration::from_millis(20);

/// What the app is told while following, and how it says stop.
#[uniffi::export(with_foreign)]
pub trait FollowListener: Send + Sync {
    /// The session changed (a remote edit arrived, or pending changes were
    /// acknowledged): redraw.
    fn changed(&self);
    /// Asked between frames; false ends the follow.
    fn keep_going(&self) -> bool;
}

/// Follows the remote at `address` over `link` until the listener says stop,
/// the session is paused, or the connection fails. The session lock is never
/// held over the network or while the listener runs.
pub fn follow_over(
    session: &Mutex<Session>,
    link: &mut dyn Link,
    address: &str,
    client_id: u64,
    listener: &dyn FollowListener,
    now_ms: &dyn Fn() -> i64,
) -> Result<(), XtxpError> {
    let net = |msg: String| XtxpError::Network { msg };
    let mut peer = Peer::new(client_id).map_err(|e| XtxpError::Invalid { msg: e.to_string() })?;
    // Pending changes sent to the host and not yet dropped from the list.
    let (state, mut pushed, mut seen) = {
        let s = session.lock().unwrap();
        (s.full_state(), s.meta.pending.len(), s.revision)
    };
    peer.handle(Input::Apply(state));
    let mut pending = peer.handle(Input::Connected);
    loop {
        let mut merge = false;
        let mut acked = false;
        for out in pending.drain(..) {
            match out {
                Output::Send(frame) => link.send(frame).map_err(net)?,
                Output::Event(Event::RemoteUpdate { .. }) => merge = true,
                Output::Event(Event::Synced) | Output::Event(Event::LocalAcked) => {
                    merge = true;
                    acked = !peer.unacked();
                }
                Output::Event(Event::ProtocolError(e)) => return Err(net(e)),
                Output::Event(Event::EditFailed(e)) => {
                    return Err(XtxpError::Invalid { msg: e.to_string() })
                }
            }
        }
        if merge && peer.is_synced() {
            let changed = {
                let mut s = session.lock().unwrap();
                let update = peer
                    .doc()
                    .diff(&s.doc().state_vector())
                    .map_err(|e| XtxpError::Store { msg: e.to_string() })?;
                let merged = if acked { pushed } else { 0 };
                let before = s.meta.pending.len();
                let changed = s.merge_remote(&update, merged, address, now_ms())?;
                pushed -= before - s.meta.pending.len();
                seen = s.revision;
                changed || before != s.meta.pending.len()
            };
            if changed {
                listener.changed();
            }
        }
        if !listener.keep_going() {
            break;
        }
        // Local edits made since the last look go out now.
        {
            let s = session.lock().unwrap();
            if s.meta.paused {
                break;
            }
            if s.revision != seen && peer.is_synced() {
                seen = s.revision;
                let update = s
                    .doc()
                    .diff(&peer.doc().state_vector())
                    .map_err(|e| XtxpError::Store { msg: e.to_string() })?;
                pushed = s.meta.pending.len();
                drop(s);
                // Sent even when it holds nothing new (a revision can be a
                // meta change): the host's echo is what acknowledges it.
                pending = peer.handle(Input::Apply(update));
                continue;
            }
        }
        match link.recv(TICK).map_err(net)? {
            Some(frame) => pending = peer.handle(Input::Frame(frame)),
            None => pending = vec![],
        }
    }
    link.close();
    Ok(())
}

/// Parses the session's first remote, for [`crate::Muppet::follow`].
pub fn first_remote(session: &Mutex<Session>) -> Result<Option<(String, Address)>, XtxpError> {
    let s = session.lock().unwrap();
    match s.meta.remotes.first() {
        Some(r) => Ok(Some((r.address.clone(), Address::parse(&r.address)?))),
        None => Ok(None),
    }
}
