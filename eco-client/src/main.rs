//! ECO client: `eco-client [folder]`, where the folder is that of the original client, with `data` and `server.lst`.
//! Without one the client looks for it, see [`system::game_folder`].

// No console window beside that of the game.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actor;
mod adverts;
mod airship;
mod arena;
mod autorun;
mod bag;
mod balloon;
mod bar;
mod boards;
mod bonds;
mod boosts;
mod bottom;
mod camera;
mod cards;
mod character;
mod chip_shop;
mod clipboard;
mod corner;
mod create;
mod create_ui;
mod cube_ui;
mod custom_ui;
mod defence;
mod dem_ui;
mod demic;
mod depths;
mod dock;
mod doll;
mod dual_ui;
mod easy_ai;
mod edge;
mod effect;
mod event;
mod exchange;
mod faction;
mod field;
mod fight;
mod figure;
mod files;
mod fitting;
mod flare;
mod flight;
mod furniture;
mod fusion;
mod gallery;
mod garden_ui;
mod gifts;
mod goals;
mod golem;
mod ground;
mod guest_ui;
mod hud;
mod icons;
mod info;
mod item_change;
mod item_info;
mod item_more;
mod journey;
mod loading;
mod login_ui;
mod look;
mod machine;
mod macros;
mod making;
mod mall;
mod menu;
mod missions;
mod navi;
mod net;
mod noises;
mod note;
mod numbers;
mod old_pets;
mod online;
mod options;
mod options_ui;
mod partner_ui;
mod partners;
mod places;
mod placing;
mod pointer;
mod quests;
mod recipe_ui;
mod recycle;
mod refine;
mod roads;
mod rows;
mod scene;
mod scenery;
mod search;
mod select;
mod select_ui;
mod settings;
mod shop;
mod show;
mod side;
mod signs;
mod skill_info;
mod skills;
mod social;
mod social_ui;
mod solid;
mod sound;
mod spark;
mod stall;
mod status_ui;
mod stock;
mod storage;
mod synthesis;
mod system;
mod talk_show;
mod talk_ui;
mod text;
mod tints;
mod trade;
mod trains;
mod truetype;
mod tryon;
mod ui;
mod values;
mod viewer;
mod waits;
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
    let home = std::env::home_dir().unwrap_or_default();
    let mut args = std::env::args_os().skip(1);
    let game = match args.next().map(PathBuf::from) {
        Some(game) if args.next().is_none() && system::is_game(&game) => game,
        Some(_) => {
            eprintln!(
                "Pemakaian: eco-client [folder client asli, yang berisi data/ dan server.lst]"
            );
            return ExitCode::FAILURE;
        }
        None => match system::game_folder(&home.join(".eco-client.folder")) {
            Some(game) => game,
            None => return ExitCode::SUCCESS,
        },
    };
    if let Err(e) = viewer::run(&game, home.join(".eco-client.ini")) {
        eprintln!("Gagal: {e}");
        system::tell(&format!("The client had to stop: {e}"));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
