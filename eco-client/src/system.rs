//! Finding the game folder, and questions to the player before the client has a window of its own. The original lies in
//! the game folder and needs neither.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The program with this name, without a console window of its own on Windows.
pub fn program(name: &str) -> Command {
    let mut program = Command::new(name);
    program.stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        program.creation_flags(CREATE_NO_WINDOW);
    }
    program
}

pub fn is_game(folder: &Path) -> bool {
    folder.join("data/xls/table.hed").is_file()
}

/// The game folder: where the client was started, where it lies, the one of the last time, or what the player chooses.
/// None if they choose none.
pub fn game_folder(kept: &Path) -> Option<PathBuf> {
    let last = std::fs::read_to_string(kept).ok().map(PathBuf::from);
    let near = std::env::current_exe().ok().map(|exe| beside(&exe));
    let known = [Some(PathBuf::from(".")), near, last];
    if let Some(found) = known.into_iter().flatten().find(|f| is_game(f)) {
        return Some(found);
    }
    let mut question = "Choose your Emil Chronicle Online folder (the one with \"data\" in it).";
    loop {
        let folder = choose_folder(question)?;
        if is_game(&folder) {
            // Without it the question only comes again.
            if let Some(text) = folder.to_str() {
                let _ = std::fs::write(kept, text);
            }
            return Some(folder);
        }
        question = "The game was not found there. Choose the folder that has \"data\" in it.";
    }
}

/// The folder in which the program lies, or its bundle on a Mac.
fn beside(exe: &Path) -> PathBuf {
    let bundle = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"));
    let folder = bundle.unwrap_or(exe).parent();
    folder.unwrap_or(Path::new(".")).to_owned()
}

/// Runs the script with the text, which it must not take for a part of itself.
fn ask(mac: &str, windows: &str, text: &str) -> Option<String> {
    let mut asked = if cfg!(windows) {
        let mut shell = program("powershell");
        let start =
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8;Add-Type -A System.Windows.Forms;";
        shell.args([
            "-NoProfile",
            "-STA",
            "-Command",
            &format!("{start}{windows}"),
        ]);
        shell.env("ECO_TEXT", text);
        shell
    } else {
        let mut script = program("osascript");
        script.args(["-e", "on run a", "-e", mac, "-e", "end run", text]);
        script
    };
    let output = asked.output().ok().filter(|o| o.status.success())?;
    let answer = String::from_utf8(output.stdout).ok()?;
    let answer = answer.trim_end_matches(['\r', '\n']);
    (!answer.is_empty()).then(|| answer.to_owned())
}

fn choose_folder(question: &str) -> Option<PathBuf> {
    let mac = "POSIX path of (choose folder with prompt (item 1 of a))";
    let windows = "$d=New-Object Windows.Forms.FolderBrowserDialog;$d.Description=$env:ECO_TEXT;\
        $o=New-Object Windows.Forms.Form -Property @{TopMost=$true};\
        if($d.ShowDialog($o) -eq 'OK'){$d.SelectedPath}";
    ask(mac, windows, question).map(PathBuf::from)
}

/// Shows why the client ends, as nobody sees its lines when it was not started from a terminal.
pub fn tell(text: &str) {
    let mac = "display alert \"Lumeris Client\" message (item 1 of a)";
    let windows = "[void][Windows.Forms.MessageBox]::Show($env:ECO_TEXT,'Lumeris Client')";
    ask(mac, windows, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_beside_the_program() {
        let of = |exe: &str| beside(Path::new(exe));
        assert_eq!(of("/games/eco/eco-client"), Path::new("/games/eco"));
        let bundle = "/games/eco/Lumeris Client.app/Contents/MacOS/eco-client";
        assert_eq!(of(bundle), Path::new("/games/eco"));
    }

    #[test]
    fn a_game_folder_is_known_by_its_tables() {
        assert!(is_game(Path::new("../..")));
        assert!(!is_game(Path::new("..")));
    }
}
