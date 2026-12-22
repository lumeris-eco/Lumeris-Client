//! ECO client: `eco-client [folder]`, where the folder is that of the original client, with `data` and `server.lst`.

mod actor;
mod bag;
mod balloon;
mod bar;
mod bottom;
mod camera;
mod character;
mod corner;
mod create;
mod create_ui;
mod doll;
mod effect;
mod event;
mod field;
mod fight;
mod flare;
mod gallery;
mod ground;
mod hud;
mod info;
mod item_info;
mod loading;
mod login_ui;
mod look;
mod menu;
mod net;
mod noises;
mod numbers;
mod online;
mod options;
mod options_ui;
mod places;
mod pointer;
mod quests;
mod scenery;
mod search;
mod select;
mod select_ui;
mod settings;
mod shop;
mod show;
mod signs;
mod skills;
mod social;
mod social_ui;
mod sound;
mod spark;
mod status_ui;
mod stock;
mod storage;
mod text;
mod trade;
mod ui;
mod values;
mod viewer;
mod walk;
mod walls;
mod weather;
mod wipe;
mod words;
mod world_map;
mod worn;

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
