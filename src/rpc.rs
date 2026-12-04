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
    Closed,
}

pub struct Session {
    child: Child,
    tx: Sender<Value>,
}

impl Session {
    pub fn start(binary: &OsStr, data: &Path) -> Result<(Self, Receiver<Event>)> {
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
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context(
                "Could not launch signal-cli. Install it or set SIGNAL_CLI to its executable.",
            )?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let (events, rx) = async_channel::bounded(256);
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
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if let Ok(frame) = serde_json::from_str(&line)
                    && events.send_blocking(Event::Frame(frame)).is_err()
                {
                    return;
                }
            }
            let _ = events.send_blocking(Event::Closed);
        });
        Ok((Self { child, tx }, rx))
    }

    pub fn call(&self, id: u64, method: &str, params: Value) -> bool {
        self.tx
            .try_send(json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))
            .is_ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.tx.close();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
