//! The PCs that Moonlight knows, and their games.
//!
//! Moonlight keeps both in the registry, so they are there at once, also
//! when a PC is off. [`look`] asks the PC itself whether it is on and what
//! runs on it, which needs no pairing. [`fetch`] gets its games, through
//! Moonlight.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tv_platform::{dirs, process, registry};

/// Where Moonlight's settings are, below `HKEY_CURRENT_USER`.
const KEY: &str = r"Software\Moonlight Game Streaming Project\Moonlight";
/// The program to run instead of the installed Moonlight.
const PROGRAM: &str = "BEAVERTV_MOONLIGHT";

/// The port of Sunshine for requests without encryption.
const PORT: u32 = 47989;
/// A PC on the home network answers much sooner.
const PATIENCE: Duration = Duration::from_secs(3);

/// Moonlight gives up by itself before this, unless it hangs.
const LIST: Duration = Duration::from_secs(40);

/// Every Moonlight writes its whole list of PCs back. Two at the same time
/// could undo a pairing, so the ones without a stream wait for each other.
static MOONLIGHT: Mutex<()> = Mutex::new(());

pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    MOONLIGHT.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub id: u32,
    pub name: String,
    /// The cover that Moonlight has stored.
    pub picture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub uuid: String,
    pub name: String,
    /// `address:port`, the likely one first.
    pub addresses: Vec<String>,
    pub games: Vec<Game>,
}

/// What a PC says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub uuid: String,
    pub name: String,
    /// The game that runs on it, 0 for none.
    pub running: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    Games(Vec<Game>),
    NotPaired,
    NoAnswer,
}

/// The installed Moonlight.
pub fn program() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(PROGRAM) {
        return Some(path.into());
    }
    let folder = std::env::var_os("ProgramFiles").map(PathBuf::from)?;
    let usual = folder.join(r"Moonlight Game Streaming\Moonlight.exe");
    if usual.is_file() {
        return Some(usual);
    }
    process::find_executable("Moonlight")
}

/// The PCs that Moonlight knows, paired or not.
pub fn known() -> Vec<Host> {
    // Moonlight has only the backup for a moment while it saves.
    ["hostsbackup", "hosts"]
        .iter()
        .map(|list| read(&format!(r"{KEY}\{list}")))
        .find(|hosts| !hosts.is_empty())
        .unwrap_or_default()
}

fn read(list: &str) -> Vec<Host> {
    entries(list)
        .filter_map(|host| {
            let uuid = setting(&host, "uuid")?;
            let games = entries(&format!(r"{host}\apps"))
                .filter(|app| setting(app, "hidden").as_deref() != Some("true"))
                .filter_map(|app| {
                    let id = registry::number(&app, "id")?;
                    Some(game(&uuid, id, setting(&app, "name")?))
                })
                .collect();
            let addresses = [
                ("localaddress", "localport"),
                ("manualaddress", "manualport"),
            ]
            .iter()
            .filter_map(|(address, port)| {
                let address = setting(&host, address)?;
                let port = registry::number(&host, port).unwrap_or(PORT);
                Some(format!("{address}:{port}"))
            })
            .collect();
            Some(Host {
                addresses,
                name: setting(&host, "hostname").unwrap_or_else(|| "PC".into()),
                games: sorted(games),
                uuid,
            })
        })
        .collect()
}

/// The keys of a stored list: `1`, `2`, up to its `size`.
fn entries(list: &str) -> impl Iterator<Item = String> + use<> {
    let size = registry::number(list, "size").unwrap_or(0);
    let list = list.to_string();
    (1..=size).map(move |i| format!(r"{list}\{i}"))
}

fn setting(key: &str, name: &str) -> Option<String> {
    let text = registry::text(key, name)?;
    // Qt doubles an @ at the start, because it marks other types.
    let text = match text.strip_prefix("@@") {
        Some(rest) => format!("@{rest}"),
        None => text,
    };
    (!text.is_empty()).then_some(text)
}

fn game(uuid: &str, id: u32, name: String) -> Game {
    let picture = dirs::cache_dir(r"Moonlight Game Streaming Project\Moonlight")
        .join("boxart")
        .join(uuid)
        .join(format!("{id}.png"));
    let stored = std::fs::metadata(&picture).is_ok_and(|m| m.len() > 0);
    Game {
        id,
        name,
        picture: stored.then(|| picture.to_string_lossy().into_owned()),
    }
}

fn sorted(mut games: Vec<Game>) -> Vec<Game> {
    games.sort_by_cached_key(|g| (g.name.to_lowercase(), g.id));
    games
}

/// Ask a PC about itself, at the first address that answers.
pub fn look(addresses: &[String]) -> Option<Info> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(PATIENCE))
        .build()
        .into();
    addresses.iter().find_map(|address| {
        let mut reply = agent
            .get(format!("http://{address}/serverinfo"))
            .call()
            .ok()?;
        info(&reply.body_mut().read_to_string().ok()?)
    })
}

/// What the user typed, with the usual port if there is none.
pub fn with_port(address: &str) -> String {
    match address.rsplit_once(':') {
        Some((_, port)) if port.parse::<u16>().is_ok() => address.into(),
        _ => format!("{address}:{PORT}"),
    }
}

/// The start of this PC's own address (`192.168.1.`): the others on the
/// network have the same.
pub fn network() -> Option<String> {
    // Nothing is sent: this only picks the network card.
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let own = socket.local_addr().ok()?.ip().to_string();
    let (network, _) = own.rsplit_once('.')?;
    Some(format!("{network}."))
}

fn info(xml: &str) -> Option<Info> {
    let field = |name: &str| {
        let (_, rest) = xml.split_once(&format!("<{name}>"))?;
        let (value, _) = rest.split_once(&format!("</{name}>"))?;
        // The five that XML knows. `&amp;` is last, or it could make others.
        let marks = [
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&apos;", "'"),
            ("&amp;", "&"),
        ];
        let text = marks
            .iter()
            .fold(value.to_string(), |t, (from, to)| t.replace(from, to));
        Some(text)
    };
    Some(Info {
        uuid: field("uniqueid")?,
        name: field("hostname")?,
        running: field("currentgame")
            .and_then(|id| id.parse().ok())
            .unwrap_or(0),
    })
}

/// Ask a PC for its games.
pub fn fetch(program: &Path, uuid: &str) -> Fetched {
    let output = {
        let _alone = one_at_a_time();
        process::output(Command::new(program).args(["list", uuid, "--csv"]), LIST)
    };
    let output = match output {
        Ok(output) => output,
        Err(e) => {
            tv_platform::log!("Moonlight did not list the games: {e}");
            return Fetched::NoAnswer;
        }
    };
    if !output.status.success() {
        // Moonlight translates the other message, but not this one. Its code
        // is 1 when the answer was broken, and else the same for both.
        let error = String::from_utf8_lossy(&output.stderr);
        return if error.contains("Failed to connect") || output.status.code() == Some(1) {
            Fetched::NoAnswer
        } else {
            Fetched::NotPaired
        };
    }
    // Moonlight prints in the old code page of Windows, so a name can miss
    // letters. The registry has them all.
    let known = known().into_iter().find(|h| h.uuid == uuid);
    let known = known.map(|h| h.games).unwrap_or_default();
    let games = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(parse)
        .map(|(id, name)| {
            let stored = known.iter().find(|g| g.id == id);
            game(uuid, id, stored.map_or(name, |g| g.name.clone()))
        })
        .collect();
    Fetched::Games(sorted(games))
}

/// A line of the list: `"Name",ID,HDR,Collector,Hidden,Direct,"Picture"`.
/// A name can have quotes and commas in it. Hidden games are left out.
fn parse(line: &str) -> Option<(u32, String)> {
    let (rest, _picture) = line.trim_end().rsplit_once(",\"")?;
    let mut fields = rest.rsplitn(6, ',');
    let hidden = fields.nth(1)?;
    let id = fields.nth(2)?.parse().ok()?;
    let name = fields.next()?.strip_prefix('"')?.strip_suffix('"')?;
    (hidden != "true").then(|| (id, name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list_of_games() {
        let list = "Name, ID, HDR Support, App Collection Game, Hidden, Direct Launch, Boxart URL\n\
             \"Desktop\",881448767,false,false,false,false,\"qrc:/res/no_app_image.png\"\r\n\
             \"Say \"Hi\", twice\",7,true,false,false,true,\"C:/a, b/7.png\"\n\
             \"Secret\",8,false,false,true,false,\"x\"\n";
        let games: Vec<_> = list.lines().filter_map(parse).collect();
        let want = [(881448767, "Desktop"), (7, "Say \"Hi\", twice")];
        assert_eq!(games, want.map(|(id, name)| (id, name.to_string())));
    }

    #[test]
    fn reads_what_a_pc_says_about_itself() {
        let xml = "<?xml version=\"1.0\"?>\n<root status_code=\"200\"><hostname>Tom &amp; PC</hostname>\
             <uniqueid>AB-12</uniqueid><PairStatus>0</PairStatus>\
             <currentgame>881448767</currentgame></root>";
        let want = Info {
            uuid: "AB-12".into(),
            name: "Tom & PC".into(),
            running: 881448767,
        };
        assert_eq!(info(xml), Some(want));
        assert_eq!(info("<html>a router</html>"), None);
    }

    #[test]
    fn a_typed_address_gets_the_usual_port() {
        assert_eq!(with_port("192.168.1.5"), "192.168.1.5:47989");
        assert_eq!(with_port("gamepc"), "gamepc:47989");
        assert_eq!(with_port("192.168.1.5:5000"), "192.168.1.5:5000");
    }

    #[test]
    fn games_are_in_the_order_of_the_alphabet() {
        let games = ["b", "C", "a"].map(|n| game("no-such-pc", 1, n.into()));
        let names: Vec<_> = sorted(games.into()).into_iter().map(|g| g.name).collect();
        assert_eq!(names, ["a", "b", "C"]);
    }
}
