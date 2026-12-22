//! ECO client: `eco-client [folder]`, where the folder is that of the original client, with `data` and `server.lst`.

mod character;
mod corner;
mod info;
mod login_ui;
mod look;
mod net;
mod online;
mod options;
mod options_ui;
mod select;
mod select_ui;
mod settings;
mod sound;
mod text;
mod ui;
mod viewer;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let game = args
        .next()
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    if args.next().is_some() || !game.join("data").is_dir() {
        eprintln!("Pemakaian: eco-client [folder client asli, yang berisi data/ dan server.lst]");
        return ExitCode::FAILURE;
    }
    let home = std::env::home_dir().unwrap_or_default();
    if let Err(e) = viewer::run(&game, home.join(".eco-client.ini")) {
        eprintln!("Gagal: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
