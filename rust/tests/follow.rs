//! Following a host live: one phone holds a connection open while another
//! phone edits through the same in-process y-sweet.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use xtxp_mobile::address::Address;
use xtxp_mobile::sync::Link;
use xtxp_mobile::{Drop, FollowListener, Muppet, Row, XtxpError};
use xtxp_wire::fake_host::{ConnId, FakeHost};

/// A host that delivers every frame to the connection it's for, so one
/// phone's edit reaches the other's open connection.
#[derive(Clone, Default)]
struct Host(Arc<Mutex<(Option<FakeHost>, HashMap<ConnId, VecDeque<Vec<u8>>>)>>);

impl Host {
    fn new() -> Host {
        let h = Host::default();
        h.0.lock().unwrap().0 = Some(FakeHost::new());
        h
    }
    fn canonical(&self) -> String {
        self.0.lock().unwrap().0.as_ref().unwrap().doc().canonical()
    }
    fn link(&self) -> Box<dyn Link> {
        let mut g = self.0.lock().unwrap();
        let (conn, frames) = g.0.as_mut().unwrap().connect();
        g.1.insert(conn, frames.into());
        Box::new(HostLink { host: self.clone(), conn })
    }
}

struct HostLink {
    host: Host,
    conn: ConnId,
}

impl Link for HostLink {
    fn send(&mut self, frame: Vec<u8>) -> Result<(), String> {
        let mut g = self.host.0.lock().unwrap();
        let out = g.0.as_mut().unwrap().receive(self.conn, &frame);
        for (to, f) in out {
            g.1.entry(to).or_default().push_back(f);
        }
        Ok(())
    }
    fn recv(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        let f = self.host.0.lock().unwrap().1.get_mut(&self.conn).and_then(|q| q.pop_front());
        if f.is_none() {
            std::thread::sleep(wait.min(Duration::from_millis(2)));
        }
        Ok(f)
    }
    fn close(&mut self) {
        let mut g = self.host.0.lock().unwrap();
        g.0.as_mut().unwrap().disconnect(self.conn);
        g.1.remove(&self.conn);
    }
}

fn sync(m: &Muppet, host: &Host) {
    let r = m.sync_with(false, &mut |_a: &Address| Ok(host.link())).unwrap();
    assert!(r.errors.is_empty(), "{r:?}");
}

fn phone() -> (tempfile::TempDir, Arc<Muppet>) {
    let dir = tempfile::tempdir().unwrap();
    let m = Muppet::open(dir.path().to_string_lossy().into()).unwrap();
    (dir, m)
}

fn row<'a>(rows: &'a [Row], label: &str) -> &'a Row {
    rows.iter().find(|r| r.label == label).unwrap()
}

fn drag(m: &Muppet, from: &str, to: &str, drop: Drop) {
    let rows = m.rows();
    let (a, b) = (row(&rows, from), row(&rows, to));
    m.move_node(a.client, a.clock, b.client, b.clock, drop).unwrap()
}

/// Runs `script` on each tick, by number, and stops after `ticks`.
struct Script<F: Fn(usize) + Send + Sync> {
    tick: AtomicUsize,
    ticks: usize,
    changed: AtomicUsize,
    script: F,
}

impl<F: Fn(usize) + Send + Sync> FollowListener for Script<F> {
    fn changed(&self) {
        self.changed.fetch_add(1, Ordering::SeqCst);
    }
    fn keep_going(&self) -> bool {
        let t = self.tick.fetch_add(1, Ordering::SeqCst);
        (self.script)(t);
        t < self.ticks
    }
}

#[test]
fn a_followed_remote_streams_edits_both_ways() {
    let host = Host::new();
    let (_da, a) = phone();
    let (_db, b) = phone();
    sync(&b, &host);
    sync(&a, &host);
    let a2 = a.clone();
    let listener = Script {
        tick: AtomicUsize::new(0),
        ticks: 60,
        changed: AtomicUsize::new(0),
        script: |t| match t {
            // Another phone edits and syncs: it streams to a.
            5 => {
                drag(&b, "#roof", "Sky", Drop::Into);
                sync(&b, &host);
            }
            // a edits while following: it streams to the host.
            20 => drag(&a2, "#sun", "Ground", Drop::Into),
            _ => {}
        },
    };
    a.follow_with(&listener, &mut |_a: &Address| Ok(host.link())).unwrap();

    assert!(listener.changed.load(Ordering::SeqCst) >= 1);
    assert_eq!(a.canonical(), host.canonical());
    assert!(a.pending().is_empty(), "{:?}", a.pending());
    sync(&b, &host);
    assert_eq!(b.canonical(), a.canonical());
    assert!(a.canonical().contains("sun"));
}

#[test]
fn following_while_paused_returns_at_once() {
    let host = Host::new();
    let (_d, a) = phone();
    sync(&a, &host);
    a.set_paused(true).unwrap();
    let listener = Script {
        tick: AtomicUsize::new(0),
        ticks: 1_000_000,
        changed: AtomicUsize::new(0),
        script: |_| {},
    };
    let r: Result<(), XtxpError> = a.follow_with(&listener, &mut |_a: &Address| Ok(host.link()));
    r.unwrap();
    assert_eq!(listener.tick.load(Ordering::SeqCst), 0);
}

#[test]
fn a_drag_streams_while_it_goes_and_stays_one_pending_change() {
    let host = Host::new();
    let (_da, a) = phone();
    let (_db, b) = phone();
    sync(&a, &host);
    sync(&b, &host);
    let sun = a.rows().into_iter().find(|r| r.label == "#sun").unwrap();
    let a2 = a.clone();
    let seen_mid_drag = Mutex::new(false);
    let listener = Script {
        tick: AtomicUsize::new(0),
        ticks: 80,
        changed: AtomicUsize::new(0),
        script: |t| {
            if (2..=20).contains(&t) && t % 2 == 0 {
                let v = format!("translate({t} 0)");
                a2.live_set(sun.client, sun.clock, "transform".into(), v, t == 20).unwrap();
            }
            // Mid-drag, another phone already has an in-between position.
            if t == 12 {
                sync(&b, &host);
                *seen_mid_drag.lock().unwrap() = b.canonical().contains("translate(");
            }
        },
    };
    a.set_paused(false).unwrap();
    a.follow_with(&listener, &mut |_a: &Address| Ok(host.link())).unwrap();
    assert!(*seen_mid_drag.lock().unwrap());
    assert!(a.canonical().contains("translate(20 0)"));
    assert_eq!(a.canonical(), host.canonical());
    assert!(a.pending().is_empty(), "{:?}", a.pending());
}
