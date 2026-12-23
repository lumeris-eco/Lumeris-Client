//! The clipboard of the system, for the lines that are typed in.
//!
//! From eco.exe: the keys `0x553ff9`, copying `0x9a6220`, the windows' own `0x9204b0`.

use crate::system;
use std::io::{Read, Write};
use std::process::Stdio;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};
use winit::keyboard::{Key, ModifiersState};

/// No line here takes more, in bytes.
const MOST: u64 = 1 << 16;

enum Job {
    Copy(String),
    Paste(Sender<String>),
}

/// One thread does all, so that what was copied is there when it is pasted.
static JOBS: Mutex<Option<Sender<Job>>> = Mutex::new(None);

fn start(job: Job) {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let jobs = jobs.get_or_insert_with(|| {
        let (sender, receiver) = channel();
        std::thread::spawn(move || receiver.into_iter().for_each(work));
        sender
    });
    let _ = jobs.send(job);
}

/// With the programs that every Mac and every Windows has for it.
fn work(job: Job) {
    // Without this they take the text for another encoding when no terminal has started the client.
    let program = |name| {
        let mut program = system::program(name);
        program.env("LC_CTYPE", "UTF-8");
        program
    };
    match job {
        Job::Copy(text) => {
            let name = if cfg!(windows) { "clip" } else { "pbcopy" };
            if let Ok(mut child) = program(name).stdin(Stdio::piped()).spawn() {
                let _ = child.stdin.take().map(|mut i| i.write_all(text.as_bytes()));
                let _ = child.wait();
            }
        }
        Job::Paste(back) => {
            let mut text = Vec::new();
            let mut paste = program(if cfg!(windows) {
                "powershell"
            } else {
                "pbpaste"
            });
            if cfg!(windows) {
                let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8;[Console]::Write((Get-Clipboard -Raw))";
                paste.args(["-NoProfile", "-Command", script]);
            }
            if let Ok(mut child) = paste.stdout(Stdio::piped()).spawn() {
                let _ = child
                    .stdout
                    .take()
                    .map(|o| o.take(MOST).read_to_end(&mut text));
                let _ = child.wait();
            }
            let _ = back.send(String::from_utf8_lossy(&text).into_owned());
        }
    }
}

pub fn copy(text: String) {
    start(Job::Copy(text));
}

/// What is there comes later.
pub fn paste() -> Receiver<String> {
    let (sender, receiver) = channel();
    start(Job::Paste(sender));
    receiver
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
}

/// What a key does with the clipboard. `edits`: Ctrl+C and Ctrl+X copy and cut, else they are for macros. The original has no Command key;
/// here it does the same in any case.
pub fn edit(key: &Key, held: ModifiersState, edits: [bool; 2]) -> Option<Edit> {
    let Key::Character(key) = key else {
        return None;
    };
    let command = held.super_key();
    if held.alt_key() || !command && !held.control_key() {
        return None;
    }
    match key.to_lowercase().as_str() {
        "v" => Some(Edit::Paste),
        "c" if command || edits[0] => Some(Edit::Copy),
        "x" if command || edits[1] => Some(Edit::Cut),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let key = |c: &str, held, edits| edit(&Key::Character(c.into()), held, edits);
        let (ctrl, command) = (ModifiersState::CONTROL, ModifiersState::SUPER);
        assert_eq!(key("v", ctrl, [false; 2]), Some(Edit::Paste));
        assert_eq!(key("c", ctrl, [false, true]), None);
        assert_eq!(key("x", ctrl, [false, true]), Some(Edit::Cut));
        assert_eq!(key("C", command, [false; 2]), Some(Edit::Copy));
        assert_eq!(key("v", ctrl | ModifiersState::ALT, [true; 2]), None);
        assert_eq!(key("v", ModifiersState::empty(), [true; 2]), None);
    }
}
