//! What the player keeps is written by a thread, so that no frame waits for the disk.

use std::io::Result;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, PoisonError};

type Job = Box<dyn FnOnce() + Send>;

/// One thread does all, in the order it was asked for.
static JOBS: Mutex<Option<Sender<Job>>> = Mutex::new(None);

fn later(job: Job) {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let jobs = jobs.get_or_insert_with(|| {
        let (sender, receiver) = channel::<Job>();
        std::thread::spawn(move || receiver.into_iter().for_each(|job| job()));
        sender
    });
    let _ = jobs.send(job);
}

fn tell(file: PathBuf, work: impl FnOnce(&PathBuf) -> Result<()> + Send + 'static) {
    later(Box::new(move || {
        if let Err(e) = work(&file) {
            eprintln!("{} tidak tersimpan: {e}", file.display());
        }
    }));
}

pub fn write(file: PathBuf, text: String) {
    tell(file, |file| {
        file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::write(file, text)
    });
}

pub fn remove(file: PathBuf) {
    tell(file, |file| std::fs::remove_file(file));
}

/// Waits until everything is on the disk: before the game ends, and before files are read again.
pub fn settle() {
    let (done, wait) = channel::<()>();
    later(Box::new(move || drop(done)));
    let _ = wait.recv();
}
