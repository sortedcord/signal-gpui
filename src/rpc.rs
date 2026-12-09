use anyhow::{Context as _, Result};
use async_channel::{Receiver, Sender};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
};

pub enum Event {
    Frame(Value),
    ProtocolError,
    Closed,
}

impl Event {
    pub fn for_connection(self, source: u64, active: Option<u64>) -> Option<Self> {
        (active == Some(source)).then_some(self)
    }
}

const MAX_FRAME_BYTES: usize = 1024 * 1024;
const MAX_EARLY_RECEIVES: usize = 16;
const EVENT_BUFFER: usize = 32;

#[derive(Default)]
pub enum Receive {
    #[default]
    Inactive,
    Starting(Vec<(u64, Value)>),
    Ready(u64),
}

impl Receive {
    pub fn route(&mut self, frame: Value, address: &str) -> Result<Option<Value>, ()> {
        let params = &frame["params"];
        let Some(id) = params["subscription"].as_u64() else {
            return Ok(None);
        };
        if params["result"]["account"].as_str() != Some(address) {
            return Ok(None);
        }
        match self {
            Self::Starting(early) if early.len() == MAX_EARLY_RECEIVES => Err(()),
            Self::Starting(early) => {
                early.push((id, frame));
                Ok(None)
            }
            Self::Ready(active) if *active == id => Ok(Some(frame)),
            _ => Ok(None),
        }
    }

    pub fn acknowledge(&mut self, result: &Value) -> Option<impl Iterator<Item = Value> + use<>> {
        let id = result.as_u64()?;
        if !matches!(self, Self::Starting(_)) {
            return None;
        }
        let Self::Starting(early) = std::mem::replace(self, Self::Ready(id)) else {
            unreachable!();
        };
        Some(
            early
                .into_iter()
                .filter_map(move |(subscription, frame)| (subscription == id).then_some(frame)),
        )
    }
}

fn read_frame(input: &mut impl BufRead, frame: &mut Vec<u8>) -> Result<bool, ()> {
    frame.clear();
    loop {
        let chunk = input.fill_buf().map_err(|_| ())?;
        if chunk.is_empty() {
            // EOF between frames is normal; a truncated frame is not.
            return if frame.is_empty() { Ok(false) } else { Err(()) };
        }
        let newline = chunk.iter().position(|&byte| byte == b'\n');
        let payload = newline.unwrap_or(chunk.len());
        if payload > MAX_FRAME_BYTES - frame.len() {
            return Err(());
        }
        frame.extend_from_slice(&chunk[..payload]);
        input.consume(payload + usize::from(newline.is_some()));
        if newline.is_some() {
            return Ok(true);
        }
    }
}

pub struct Session {
    child: Option<Child>,
    tx: Sender<Value>,
}

impl Session {
    pub fn start(binary: &OsStr, data: &Path, images: bool) -> Result<(Self, Receiver<Event>)> {
        let mut child = Command::new(binary)
            .arg("--data-dir")
            .arg(data)
            .args([
                "--trust-new-identities",
                "on-first-use",
                "jsonRpc",
                "--receive-mode=manual",
                "--ignore-attachments",
                "--ignore-stories",
                "--ignore-avatars",
                "--ignore-stickers",
            ])
            .args(images.then_some("--receive-images-only"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context(
                "Could not launch signal-cli. Install it or set SIGNAL_CLI to its executable.",
            )?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let (events, rx) = async_channel::bounded(EVENT_BUFFER);
        let (tx, commands) = async_channel::bounded(32);
        let writer_events = events.clone();
        thread::spawn(move || {
            while let Ok(command) = commands.recv_blocking() {
                if serde_json::to_writer(&mut input, &command).is_err()
                    || input.write_all(b"\n").is_err()
                    || input.flush().is_err()
                {
                    let _ = writer_events.send_blocking(Event::Closed);
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut input = BufReader::new(output);
            let mut bytes = Vec::new();
            loop {
                match read_frame(&mut input, &mut bytes) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(()) => {
                        let _ = events.send_blocking(Event::ProtocolError);
                        return;
                    }
                }
                let frame = match serde_json::from_slice::<Value>(&bytes) {
                    Ok(frame) if frame.is_object() => frame,
                    _ => {
                        // stdout is one ordered JSON-RPC stream; stop rather than guess where
                        // framing resumes. Do not include the line in an error or diagnostic.
                        let _ = events.send_blocking(Event::ProtocolError);
                        return;
                    }
                };
                if events.send_blocking(Event::Frame(frame)).is_err() {
                    return;
                }
            }
            let _ = events.send_blocking(Event::Closed);
        });
        Ok((
            Self {
                child: Some(child),
                tx,
            },
            rx,
        ))
    }

    pub fn call(&self, id: u64, method: &str, params: Value) -> bool {
        self.tx
            .try_send(json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))
            .is_ok()
    }

    pub fn stop(&mut self) -> Receiver<()> {
        self.tx.close();
        let (done, stopped) = async_channel::bounded(1);
        if let Some(mut child) = self.child.take() {
            // Send the kill signal before returning, even if the app is exiting.
            // Reaping the process must not wait on the foreground executor.
            let _ = child.kill();
            thread::spawn(move || {
                if child.wait().is_ok() {
                    let _ = done.try_send(());
                }
            });
        }
        stopped
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.child.is_some() {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    fn events(session: Session, rx: Receiver<Event>, method: &str) -> Vec<Event> {
        let (tx, received) = mpsc::channel();
        let forwarder = thread::spawn(move || {
            while let Ok(event) = rx.recv_blocking() {
                if tx.send(event).is_err() {
                    break;
                }
            }
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut output = Vec::new();
        if method == "roundtrip" {
            assert!(session.call(7, "listAccounts", json!({})));
            let response = received
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("mock listAccounts response");
            output.push(response);
            assert!(session.call(8, "subscribeReceive", json!({})));
            for _ in 0..3 {
                output.push(
                    received
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .expect("mock subscribeReceive response and receive events"),
                );
            }
        } else {
            if method == "closed" {
                assert!(session.call(9, "listAccounts", json!({})));
            }
            output.push(
                received
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .expect("mock subprocess event"),
            );
            if method == "malformed" {
                assert!(
                    matches!(output.as_slice(), [Event::ProtocolError]),
                    "malformed output must be a terminal event"
                );
                assert!(
                    received.recv_timeout(Duration::from_millis(200)).is_err(),
                    "reader emitted another event after a malformed line"
                );
            }
        }
        drop(session);
        drop(received);
        let _ = forwarder.join();
        output
    }

    #[test]
    fn subprocess_roundtrip_delivers_responses_and_unsolicited_events() -> Result<()> {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mock-linked-signal-cli.py");
        let (session, rx) = Session::start(fixture.as_os_str(), Path::new("."), false)?;
        let output = events(session, rx, "roundtrip");
        assert_eq!(output.len(), 4);
        assert!(matches!(&output[0], Event::Frame(v) if v["id"] == 7));
        assert!(
            matches!(&output[0], Event::Frame(v) if v["result"][0]["aci"] == "11111111-1111-4111-8111-111111111111")
        );
        assert!(matches!(&output[1], Event::Frame(v) if v["id"] == 8));
        assert!(matches!(&output[2], Event::Frame(v) if v["method"] == "receive"));
        assert!(matches!(&output[3], Event::Frame(v) if v["method"] == "receive"));
        Ok(())
    }

    fn v01410_frames(scenario: &str, followup: &str, count: usize) -> Result<Vec<Value>> {
        let root = tempfile::tempdir()?;
        let data = root.path().join(scenario);
        std::fs::create_dir(&data)?;
        v01410_frames_at(&data, followup, count, false)
    }

    fn v01410_frames_at(
        data: &Path,
        followup: &str,
        count: usize,
        images: bool,
    ) -> Result<Vec<Value>> {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mock-v01410-contract.py");
        let (session, rx) = Session::start(fixture.as_os_str(), data, images)?;
        let (tx, frames) = mpsc::channel();
        let forwarder = thread::spawn(move || {
            for _ in 0..count {
                if tx.send(rx.recv_blocking()).is_err() {
                    break;
                }
            }
        });
        assert!(session.call(7, "listAccounts", json!({})));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut output = Vec::new();
        for _ in 0..count {
            let event = frames
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))?
                .expect("fixture stream open");
            match event {
                Event::Frame(frame) => output.push(frame),
                _ => panic!("expected contract fixture frame"),
            }
            if output.len() == 1 {
                assert!(session.call(8, followup, json!({})));
            }
        }
        drop(session);
        forwarder.join().expect("contract fixture forwarder");
        Ok(output)
    }

    #[test]
    fn image_notifications_from_the_opt_in_process_reach_bounded_decode() -> Result<()> {
        use crate::{
            media::{fixtures::*, load_preview},
            model::{Account, Change, delivery},
        };
        let root = tempfile::tempdir()?;
        let cache = cache_dir(root.path(), ACI)?;
        write(&cache, &encode(image::ImageFormat::Png, 9, 4)?)?;
        let data = root.path().join("signal-cli");
        std::fs::File::create(data.join("synthetic-images"))?;
        let frames = v01410_frames_at(&data, "subscribeReceive", 12, true)?;
        let account = Account::parse(&frames[0]["result"][0]).unwrap();
        let mut receive = Receive::Starting(Vec::new());
        assert!(receive.acknowledge(&frames[1]["result"]).is_some());
        for (frame, group, outgoing) in [
            (2, None, false),
            (3, Some("Z3JvdXA="), false),
            (7, None, true),
            (8, Some("Z3JvdXA="), true),
        ] {
            let frame = receive
                .route(frames[frame].clone(), &account.address)
                .unwrap()
                .unwrap();
            let received = delivery(&frame).unwrap();
            assert_eq!(received.peer.group_id(), group);
            assert!(matches!(received.change, Change::Message(m) if m.outgoing == outgoing));
            if outgoing && group.is_none() {
                assert_eq!(received.peer.id, account.key); // Note to Self
            }
            let image = received.image.unwrap();
            assert_eq!(
                load_preview(root.path(), &account.key, &image)?.dimensions(),
                (9, 4)
            );
        }
        assert!(delivery(&frames[4]).is_none()); // view-once
        assert!(delivery(&frames[5]).is_none()); // expiring
        assert!(delivery(&frames[6]).unwrap().image.is_none()); // ordinary ID is never a cache handle
        assert!(delivery(&frames[9]).is_none()); // synced view-once
        assert!(delivery(&frames[10]).is_none()); // synced expiring
        assert!(delivery(&frames[11]).unwrap().image.is_none()); // synced edit
        Ok(())
    }

    #[test]
    fn v01410_accountless_discovery_and_account_scoped_error() -> Result<()> {
        let frames = v01410_frames("accountless", "listGroups", 2)?;
        assert_eq!(frames[0], json!({"jsonrpc":"2.0","id":7,"result":[]}));
        assert_eq!(frames[1]["id"], 8);
        assert_eq!(frames[1]["error"]["code"], -32602);
        assert!(frames[1].get("result").is_none());
        Ok(())
    }

    #[test]
    fn v01410_delivers_receive_notification_before_subscription_ack() -> Result<()> {
        let frames = v01410_frames("early-receive", "subscribeReceive", 3)?;
        let account = crate::model::Account::parse(&frames[0]["result"][0]).unwrap();
        assert_eq!(frames[0]["id"], 7);
        assert_eq!(account.address, account.key);
        let delivery = crate::model::delivery(&frames[1]).unwrap();
        assert_eq!(delivery.account.as_deref(), Some(account.address.as_str()));
        assert_eq!(frames[1]["params"]["subscription"], 0);
        assert!(frames[1].get("id").is_none());
        assert_eq!(frames[2], json!({"jsonrpc":"2.0","id":8,"result":0}));
        let mut receive = Receive::Starting(Vec::new());
        let mut wrong_account = frames[1].clone();
        wrong_account["params"]["result"]["account"] = json!("other");
        let mut missing_account = frames[1].clone();
        missing_account["params"]["result"]
            .as_object_mut()
            .unwrap()
            .remove("account");
        let mut wrong_subscription = frames[1].clone();
        wrong_subscription["params"]["subscription"] = json!(1);
        for frame in [
            wrong_account,
            missing_account,
            wrong_subscription.clone(),
            frames[1].clone(),
        ] {
            assert!(receive.route(frame, &account.address).unwrap().is_none());
        }
        assert!(receive.acknowledge(&json!("0")).is_none());
        assert_eq!(
            receive
                .acknowledge(&frames[2]["result"])
                .unwrap()
                .collect::<Vec<_>>(),
            [frames[1].clone()]
        );
        assert!(
            receive
                .route(wrong_subscription, &account.address)
                .unwrap()
                .is_none()
        );
        assert!(
            receive
                .route(frames[1].clone(), &account.address)
                .unwrap()
                .is_some()
        );
        Ok(())
    }

    #[test]
    fn early_receive_buffer_rejects_saturation() {
        let frame = json!({"params":{"subscription":0,"result":{"account":"fixture"}}});
        let mut receive = Receive::Starting(Vec::new());
        for _ in 0..MAX_EARLY_RECEIVES {
            assert!(receive.route(frame.clone(), "fixture").unwrap().is_none());
        }
        assert!(receive.route(frame, "fixture").is_err());
    }

    #[test]
    fn retry_discards_late_events_from_the_previous_connection() {
        let event = || {
            Event::Frame(json!({"method":"receive","params":{
                "subscription":0, "result":{"account":"fixture"}
            }}))
        };
        assert!(event().for_connection(1, Some(1)).is_some());
        assert!(event().for_connection(1, None).is_none());
        // The same backend account and subscription ID can recur after Retry.
        assert!(event().for_connection(1, Some(2)).is_none());
        assert!(Event::Closed.for_connection(1, Some(2)).is_none());
        assert!(Event::ProtocolError.for_connection(1, Some(2)).is_none());
        assert!(event().for_connection(2, Some(2)).is_some());
    }

    #[test]
    fn frames_require_a_delimiter_and_have_a_size_limit() {
        let mut bytes = Vec::new();
        let mut exact = vec![b' '; MAX_FRAME_BYTES];
        exact.push(b'\n');
        exact.extend_from_slice(b"{}\n");
        let mut input = BufReader::with_capacity(4096, exact.as_slice());
        assert_eq!(read_frame(&mut input, &mut bytes), Ok(true));
        assert_eq!(bytes.len(), MAX_FRAME_BYTES);
        assert_eq!(read_frame(&mut input, &mut bytes), Ok(true));
        assert_eq!(bytes, b"{}");
        assert_eq!(read_frame(&mut input, &mut bytes), Ok(false));
        assert_eq!(read_frame(&mut b"{}".as_slice(), &mut bytes), Err(()));
        exact[MAX_FRAME_BYTES] = b' ';
        assert_eq!(read_frame(&mut exact.as_slice(), &mut bytes), Err(()));
        assert!(bytes.len() <= MAX_FRAME_BYTES);
    }

    #[test]
    fn malformed_subprocess_output_is_reported_without_exposing_the_line() -> Result<()> {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mock-malformed-signal-cli.py");
        for scenario in ["malformed", "oversized", "partial"] {
            let (session, rx) = Session::start(fixture.as_os_str(), Path::new(scenario), false)?;
            let output = events(session, rx, "malformed");
            assert!(matches!(output.as_slice(), [Event::ProtocolError]));
        }
        Ok(())
    }

    #[test]
    fn teardown_reaps_child_even_when_event_queue_is_full() -> Result<()> {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mock-malformed-signal-cli.py");
        let (mut session, rx) =
            Session::start(fixture.as_os_str(), Path::new("saturation"), false)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while rx.len() < EVENT_BUFFER && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(rx.len(), EVENT_BUFFER);
        let stopped = session.stop();
        let (done, reaped) = mpsc::channel();
        let forwarder = thread::spawn(move || {
            let _ = done.send(stopped.recv_blocking());
        });
        let result = reaped.recv_timeout(Duration::from_secs(2));
        drop(rx);
        result??;
        forwarder.join().expect("reaper completion forwarder");
        Ok(())
    }

    #[test]
    fn subprocess_exit_is_reported_as_closed() -> Result<()> {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mock-exit-signal-cli.py");
        let (session, rx) = Session::start(fixture.as_os_str(), Path::new("."), false)?;
        let output = events(session, rx, "closed");
        assert!(matches!(output.as_slice(), [Event::Closed]));
        Ok(())
    }
}
