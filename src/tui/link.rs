//! Keeps the screen current from two background threads: one reads, one sends changes in order.
use super::model::{Event, Purpose};
use crate::client::{Client, Feed};
use crate::platform::terminal::wake;
use crate::protocol::*;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use uuid::Uuid;

enum Order { Watch(Option<Uuid>), Refresh }

/// Threads end when this is dropped.
pub struct Link { orders: Sender<Order>, follows: Sender<Option<(Uuid, bool)>>, requests: Sender<(Request, Purpose)> }

/// Where threads leave events for the screen.
#[derive(Clone)]
pub struct Inbox(pub Sender<Event>);
impl Inbox { pub fn post(&self, event: Event) { if self.0.send(event).is_ok() { wake(); } } }

impl Link {
    pub fn start(inbox: Inbox, watching: Option<Uuid>) -> Link {
        let (orders, refresh) = channel();
        let (requests, changes) = channel::<(Request, Purpose)>();
        let (out, again, inbox_changes) = (inbox.clone(), orders.clone(), inbox.clone());
        std::thread::spawn(move || {
            let client = Client::new();
            for (request, purpose) in changes {
                out.post(match deliver(&client, &request, &purpose) {
                    Ok(reply) => Event::Reply(reply, purpose),
                    Err(message) => match request { Request::Create { new } => Event::Unconfirmed(new, purpose), _ => Event::Reply(Reply::failed(message), purpose) },
                });
                let _ = again.send(Order::Refresh);
            }
        });
        std::thread::spawn(move || {
            let client = Client::new();
            let (mut watched, mut feed): (Option<Uuid>, Option<Feed>) = (watching, None);
            let (mut board, mut detail): (Option<Board>, Option<Detail>) = (None, None);
            let (mut next, mut first, mut connected) = (Instant::now(), true, false);
            loop {
                if Instant::now() >= next {
                    let result = (|| {
                        if first { client.ensure()?; first = false; }
                        let new = client.board()?;
                        if board.as_ref() != Some(&new) || !connected { board = Some(new.clone()); inbox.post(Event::Board(Box::new(new))); }
                        connected = true;
                        let Some(id) = watched else { return Ok(()) };
                        match client.call(&Request::Task { id }, 30)? {
                            Reply::Task { detail: new } => {
                                if feed.is_none() { feed = Some(Feed::open(&new.feed_path)); }
                                if detail.as_ref() != Some(&*new) { detail = Some((*new).clone()); inbox.post(Event::Detail(new)); }
                            }
                            Reply::Failed { message } => inbox.post(Event::Gone(id, message)),
                            _ => {}
                        }
                        Ok::<(), String>(())
                    })();
                    next = Instant::now() + if result.is_ok() { Duration::from_millis(400) } else { Duration::from_millis(1_500) };
                    // The service closes when nothing uses it, or when a newer build replaces it.
                    if let Err(error) = result { connected = false; first = true; inbox.post(Event::Lost(format!("{error} Reconnecting…"))); }
                }
                if let (Some(feed), Some(id)) = (&mut feed, watched) { let new = feed.poll(); if !new.is_empty() { inbox.post(Event::Feed(id, new)); } }
                match refresh.recv_timeout(if watched.is_some() { Duration::from_millis(80) } else { Duration::from_millis(400) }) {
                    Ok(Order::Watch(id)) => { watched = id; feed = None; detail = None; next = Instant::now(); }
                    Ok(Order::Refresh) => next = Instant::now(),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        let (follows, followed) = channel::<Option<(Uuid, bool)>>();
        std::thread::spawn(move || {
            let client = Client::new();
            let (mut now, mut last): (Option<(Uuid, bool)>, Option<crate::util::Result<Box<Review>>>) = (None, None);
            loop {
                let next = match now { None => followed.recv().map_err(|_| RecvTimeoutError::Disconnected), Some((_, working)) => followed.recv_timeout(Duration::from_secs(if working { 2 } else { 15 })) };
                match next {
                    Ok(new) => { if new.map(|n| n.0) != now.map(|n| n.0) { last = None; } now = new; }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                let Some((id, _)) = now else { continue };
                let new = match client.call(&Request::Changes { id }, 60) { Ok(Reply::Review { review }) => Ok(Box::new(review)), Ok(Reply::Failed { message }) => Err(message), _ => continue };
                if last.as_ref() != Some(&new) { last = Some(new.clone()); inbox_changes.post(Event::Changes(id, new)); }
            }
        });
        Link { orders, follows, requests }
    }

    /// Keeps the changes panel current for this task. True while an agent works on it.
    pub fn follow(&self, task: Option<(Uuid, bool)>) { let _ = self.follows.send(task); }

    pub fn watch(&self, id: Option<Uuid>) { let _ = self.orders.send(Order::Watch(id)); }
    pub fn send(&self, request: Request, purpose: Purpose) { let _ = self.requests.send((request, purpose)); }
}

/// Only creating is sent twice, because the task keeps its ID. Anything else might have worked the first time.
fn deliver(client: &Client, request: &Request, purpose: &Purpose) -> crate::util::Result<Reply> {
    // Accepting can run the project's hooks before it answers.
    let limit = if matches!(purpose, Purpose::Accept(_) | Purpose::Review(_) | Purpose::QueueReview(_)) || matches!(request, Request::Check { .. } | Request::Undo { .. }) { 1_000 } else { 30 };
    client.ensure()?;
    let reply = client.call(request, limit);
    if reply.is_ok() || !matches!(request, Request::Create { .. }) { return reply; }
    client.ensure()?;
    client.call(request, limit)
}
