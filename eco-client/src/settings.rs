//! What the login window starts with: `eco.ini` (`0x87fa20`) and the servers in `server.lst` (`0x885560`).
//!
//! The client writes its changes back to `eco.ini`. This one leaves the original's files alone and keeps its own.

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
    /// Size of the picture.
    pub size: (u32, u32),
    own: PathBuf,
}

fn decode(bytes: &[u8]) -> String {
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

impl Settings {
    /// `own`: the file of this client, which wins over the original's.
    pub fn open(game: &Path, own: PathBuf) -> Self {
        // Without a file the defaults below count, as in `defaultoption.csv`.
        let read = |path: &Path| std::fs::read(path).map_or(String::new(), |b| decode(&b));
        let (first, second) = (read(&own), read(&game.join("eco.ini")));
        let get = |section, key| {
            let found = value(&first, section, key).or_else(|| value(&second, section, key));
            found.unwrap_or("").to_owned()
        };
        let pixels = |key, default| {
            let n = get("Windowed", key).parse().ok();
            n.filter(|n| (640..=8192).contains(n)).unwrap_or(default)
        };
        Self {
            user: get("Login", "ID"),
            keep_user: get("Env", "KeepID") == "1",
            server: get("Network", "LoginSvName"),
            world: get("Network", "HostName"),
            size: (pixels("WinX", 1024), pixels("WinY", 768)),
            own,
        }
    }

    /// The password is never written. Without `keep_user` neither is the name.
    pub fn save(&self) -> Result<()> {
        let user = if self.keep_user { &self.user } else { "" };
        let text = format!(
            "[Login]\nID={user}\n[Env]\nKeepID={}\n[Network]\nLoginSvName={}\nHostName={}\n",
            u8::from(self.keep_user),
            self.server,
            self.world
        );
        std::fs::write(&self.own, text)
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
            (s.user.as_str(), s.keep_user, s.size),
            ("a", true, (1280, 768))
        );
        s.user = "b".into();
        s.server = "h:1".into();
        s.save().unwrap();
        let s = Settings::open(&dir, own.clone());
        assert_eq!((s.user.as_str(), s.server.as_str()), ("b", "h:1"));
        Settings {
            keep_user: false,
            ..s
        }
        .save()
        .unwrap();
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
