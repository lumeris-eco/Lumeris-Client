//! What is kept from one start to the next: `eco.ini` (`0x87fa20`). And the servers in `server.lst` (`0x885560`).
//!
//! The client writes its changes back to `eco.ini`. This one leaves the original's files alone and keeps its own.

use crate::options::Options;
use crate::places::Places;
use eco_assets::table::parse_table;
use std::io::Result;
use std::path::{Path, PathBuf};

/// Name, and the `host:port` addresses of which any will do.
pub type Server = (String, Vec<String>);

pub struct Settings {
    pub user: String,
    pub keep_user: bool,
    /// An address of the server and of the world that were chosen last.
    pub server: String,
    pub world: String,
    pub options: Options,
    /// The set of macros of each character.
    pub macros: [String; 4],
    /// The set for the icons of states of each character, -1 for none, and whether the time counts.
    pub icons: [(i32, bool); 4],
    /// The partner beside the item information is folded away.
    pub no_partner: bool,
    /// Of the windows in a map.
    pub places: Places,
    /// The page of the shortcut bar, and whether its other rows are open.
    pub bar: [usize; 3],
    own: PathBuf,
}

const ICON_NAMES: [[&str; 2]; 4] = [
    ["StatusIcon1", "StatusIconTimePri1"],
    ["StatusIcon2", "StatusIconTimePri2"],
    ["StatusIcon3", "StatusIconTimePri3"],
    ["StatusIcon4", "StatusIconTimePri4"],
];
const MACRO_NAMES: [&str; 4] = ["MacroName1", "MacroName2", "MacroName3", "MacroName4"];

pub fn decode(bytes: &[u8]) -> String {
    match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(text) => {
            let units = text.chunks_exact(2);
            let units: Vec<_> = units.map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The value of a key, or None if it is missing.
fn value<'a>(ini: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut lines = ini.lines().map(str::trim);
    lines.find(|l| l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(section))?;
    let inside = lines.take_while(|l| !l.starts_with('['));
    let mut pairs = inside.filter_map(|l| l.split_once('='));
    pairs.find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim())
}

const BAR: [&str; 3] = ["tgl", "expbtn1", "expbtn2"];

impl Settings {
    /// `own`: the file of this client, which wins over the original's.
    pub fn open(game: &Path, own: PathBuf) -> Self {
        // Without a file the defaults below count, as in `defaultoption.csv`.
        let read = |path: &Path| std::fs::read(path).map_or(String::new(), |b| decode(&b));
        let (first, second) = (read(&own), read(&game.join("eco.ini")));
        let get = |section: &str, key: &str| {
            let found = value(&first, section, key).or_else(|| value(&second, section, key));
            found.map(str::to_owned)
        };
        let text = |section, key| get(section, key).unwrap_or_default();
        Self {
            user: text("Login", "ID"),
            keep_user: text("Env", "KeepID") == "1",
            server: text("Network", "LoginSvName"),
            world: text("Network", "HostName"),
            macros: MACRO_NAMES.map(|key| text("Env", key)),
            // Only of this client, as its sets are its own.
            icons: ICON_NAMES.map(|[set, time]| {
                let number = |key| value(&first, "Render", key)?.parse::<i32>().ok();
                (number(set).unwrap_or(-1), number(time) == Some(1))
            }),
            no_partner: text("ItemInfo", "Style") == "0",
            options: Options::read(get, second.is_empty()),
            places: Places::read(|section, key| value(&first, section, key).map(str::to_owned)),
            bar: BAR.map(|key| {
                let n = value(&first, "Shortcut", key).and_then(|n| n.parse().ok());
                n.unwrap_or(0)
            }),
            own,
        }
    }

    /// The folder with what the player wrote about monsters.
    pub fn memo_folder(&self) -> PathBuf {
        self.own.with_extension("memos")
    }

    /// The folder with the macros and shortcuts, next to the settings.
    pub fn macro_folder(&self) -> PathBuf {
        self.own.with_extension("macros")
    }

    /// The folder with the sets for the icons of states.
    pub fn icon_folder(&self) -> PathBuf {
        self.own.with_extension("statusicon")
    }

    /// What was on the bar before it was saved with the macros: a file for each character, or before that one for all.
    pub fn old_bar(&self, character: usize) -> Option<String> {
        let own = self.own.with_extension("bars");
        let own = std::fs::read_to_string(own.join(format!("Chara{}.bar", character + 1))).ok();
        let all = || std::fs::read_to_string(self.own.with_extension("bar")).ok();
        own.or_else(|| all().filter(|_| !self.macro_folder().exists()))
    }

    /// The folder of the texts that partners say.
    pub fn talks(&self) -> PathBuf {
        self.own.with_extension("partner")
    }

    /// The password is never written. Without `keep_user` neither is the name.
    pub fn save(&self) {
        let user = if self.keep_user {
            self.user.clone()
        } else {
            String::new()
        };
        let mut values = vec![
            ("Login", "ID", user),
            ("Env", "KeepID", u8::from(self.keep_user).to_string()),
            ("Network", "LoginSvName", self.server.clone()),
            ("Network", "HostName", self.world.clone()),
        ];
        let style = u8::from(!self.no_partner).to_string();
        values.push(("ItemInfo", "Style", style));
        for (key, name) in MACRO_NAMES.into_iter().zip(&self.macros) {
            values.push(("Env", key, name.clone()));
        }
        for ([set, time], (n, on)) in ICON_NAMES.into_iter().zip(self.icons) {
            values.push(("Render", set, n.to_string()));
            values.push(("Render", time, u8::from(on).to_string()));
        }
        values.extend(self.options.write());
        values.extend(self.places.write());
        let bar = BAR.into_iter().zip(self.bar);
        values.extend(bar.map(|(key, n)| ("Shortcut", key, n.to_string())));
        let mut text = String::new();
        // Each section once, as only the first of a name is read.
        while let Some(&(section, ..)) = values.first() {
            text += &format!("[{section}]\n");
            values.retain(|(other, key, value)| {
                if *other == section {
                    text += &format!("{key}={value}\n");
                }
                *other != section
            });
        }
        crate::files::write(self.own.clone(), text);
    }
}

/// One server per line: `name,host:port,host:port`. A line that starts with `#` is left out.
pub fn servers(game: &Path) -> Result<Vec<Server>> {
    // The same form as the game's tables, though read by a function of its own.
    let lines = parse_table(&std::fs::read(game.join("server.lst"))?);
    let servers = lines.into_iter().filter_map(|mut cells| {
        let addresses = cells
            .drain(1.min(cells.len())..)
            .map(|a| a.trim().to_owned());
        let addresses: Vec<_> = addresses.filter(|a| !a.is_empty()).collect();
        let name = cells.pop()?;
        (!addresses.is_empty()).then_some((name, addresses))
    });
    Ok(servers.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_settings_win_and_the_original_stays() {
        let dir = std::env::temp_dir().join(format!("eco-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ini = "[Windowed]\r\nWinX=1280\r\nWinY=9\r\n[Login]\r\nID=a\r\n[Env]\r\nKeepID=1\r\n";
        let utf16: Vec<u8> = ini.encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(dir.join("eco.ini"), [&[0xFF, 0xFE][..], &utf16].concat()).unwrap();
        let list = "#x,1:1\r\nLumeris,127.0.0.1:12000\r\nTwo, a:1,b:2\r\nbroken";
        std::fs::write(dir.join("server.lst"), list).unwrap();

        let own = dir.join("own.ini");
        let mut s = Settings::open(&dir, own.clone());
        assert_eq!(
            (s.user.as_str(), s.keep_user, s.options.window),
            ("a", true, (1280, 9))
        );
        s.user = "b".into();
        s.server = "h:1".into();
        s.options.rows[2][1] = 7;
        assert!(!s.no_partner);
        s.no_partner = true;
        s.icons[2] = (4, true);
        (s.macros[1], s.bar) = ("Chara 2".into(), [2, 0, 1]);
        s.save();
        crate::files::settle();
        let s = Settings::open(&dir, own.clone());
        assert_eq!((s.user.as_str(), s.server.as_str()), ("b", "h:1"));
        assert!(s.no_partner);
        assert_eq!((s.options.rows[2][1], s.keep_user), (7, true));
        assert_eq!(s.icons[1..3], [(-1, false), (4, true)]);
        assert_eq!((s.macros[1].as_str(), s.bar), ("Chara 2", [2, 0, 1]));
        Settings {
            keep_user: false,
            ..s
        }
        .save();
        crate::files::settle();
        assert_eq!(Settings::open(&dir, own).user, "");

        let servers = servers(&dir).unwrap();
        assert_eq!(
            servers[0],
            ("Lumeris".into(), vec!["127.0.0.1:12000".into()])
        );
        assert_eq!(servers[1], ("Two".into(), vec!["a:1".into(), "b:2".into()]));
        assert_eq!(servers.len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
