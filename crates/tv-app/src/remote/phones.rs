//! Which phones may use the remote. A phone gets a key of its own for a code
//! that the TV shows, and the TV keeps only the key's checksum.

use catfyn_core::util::random_hex;
use std::path::PathBuf;
use tv_platform::{dirs, fs, system};

/// More than a family has. The one that was not here for longest makes room.
const MOST: usize = 16;
/// Wrong codes until there is another code.
const GUESSES: u8 = 10;
const NAME: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    /// Only for as long as the app runs.
    pub id: usize,
    pub name: String,
    /// The checksum of its key.
    sum: String,
}

#[derive(Debug, Default)]
pub struct Phones {
    pub on: bool,
    /// The port from the first time on: the phones know it.
    pub port: Option<u16>,
    list: Vec<Phone>,
    next: usize,
    /// While the TV shows it. It works once.
    code: Option<String>,
    wrong: u8,
    file: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The TV shows no code.
    Closed,
    Wrong,
}

impl Phones {
    pub fn load() -> Self {
        let file = dirs::config_dir(dirs::APP).join("remote.conf");
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        Self {
            file: Some(file),
            ..Self::parse(&text)
        }
    }

    fn parse(text: &str) -> Self {
        let mut phones = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "on" => phones.on = value == "yes",
                "port" => phones.port = value.parse().ok(),
                "phone" => {
                    if let Some((sum, name)) = value.split_once(' ') {
                        phones.add(sum.into(), name);
                    }
                }
                _ => {}
            }
        }
        phones
    }

    fn text(&self) -> String {
        let on = if self.on { "yes" } else { "no" };
        let mut text = format!("on = {on}\n");
        if let Some(port) = self.port {
            text.push_str(&format!("port = {port}\n"));
        }
        for phone in &self.list {
            text.push_str(&format!("phone = {} {}\n", phone.sum, phone.name));
        }
        text
    }

    pub fn save(&self) {
        if let Some(file) = &self.file
            && let Err(e) = fs::write_settings(file, &self.text())
        {
            tv_platform::log!("the phones could not be saved: {e}");
        }
    }

    pub fn list(&self) -> &[Phone] {
        &self.list
    }

    fn add(&mut self, sum: String, name: &str) -> usize {
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(NAME)
            .collect();
        let name = match name.trim() {
            "" => "Phone".into(),
            name => name.to_string(),
        };
        if self.list.len() >= MOST {
            self.list.remove(0);
        }
        let id = self.next;
        self.next += 1;
        self.list.push(Phone { id, name, sum });
        id
    }

    /// The phone that has this key.
    pub fn who(&self, key: &str) -> Option<&Phone> {
        if key.is_empty() {
            return None;
        }
        let sum = system::sha256(key.as_bytes()).ok()?;
        self.list.iter().find(|p| p.sum == sum)
    }

    /// It is here again, so it is the last one to make room.
    pub fn used(&mut self, id: usize) {
        if let Some(i) = self.list.iter().position(|p| p.id == id)
            && i + 1 < self.list.len()
        {
            let phone = self.list.remove(i);
            self.list.push(phone);
            self.save();
        }
    }

    pub fn forget(&mut self, id: usize) {
        self.list.retain(|p| p.id != id);
        self.save();
    }

    pub fn forget_all(&mut self) {
        self.list.clear();
        self.save();
    }

    /// The code to show on the TV.
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    pub fn new_code(&mut self) {
        let mut bytes = [0; 4];
        self.wrong = 0;
        self.code = match system::fill_random(&mut bytes) {
            Ok(()) => Some(format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000)),
            Err(e) => {
                tv_platform::log!("no code for phones: {e}");
                None
            }
        };
    }

    pub fn no_code(&mut self) {
        self.code = None;
    }

    /// A phone read the code. Its key comes back. `old` is the key it had.
    pub fn pair(&mut self, code: &str, name: &str, old: &str) -> Result<String, Refused> {
        let wanted = self.code.as_deref().ok_or(Refused::Closed)?;
        if code != wanted {
            self.wrong += 1;
            if self.wrong >= GUESSES {
                self.new_code();
            }
            return Err(Refused::Wrong);
        }
        let key = random_hex(16).map_err(|_| Refused::Closed)?;
        let sum = system::sha256(key.as_bytes()).map_err(|_| Refused::Closed)?;
        if let Some(id) = self.who(old).map(|p| p.id) {
            self.list.retain(|p| p.id != id);
        }
        self.add(sum, name);
        self.save();
        // The next phone needs the next one.
        self.new_code();
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_works_once_and_only_while_it_shows() {
        let mut phones = Phones::default();
        assert_eq!(phones.pair("", "iPhone", ""), Err(Refused::Closed));
        phones.new_code();
        let code = phones.code().unwrap().to_string();
        assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
        let key = phones.pair(&code, "iPhone", "").unwrap();
        assert_eq!(key.len(), 32);
        assert_eq!(phones.who(&key).unwrap().name, "iPhone");
        assert_eq!(phones.who("").or(phones.who("0")), None);
        assert_ne!(phones.code(), Some(code.as_str()));
        // The same phone again.
        let code = phones.code().unwrap().to_string();
        let new = phones.pair(&code, "iPhone\r\n", &key).unwrap();
        assert!(phones.list().len() == 1 && phones.who(&key).is_none());
        phones.no_code();
        assert_eq!(phones.pair(&code, "x", ""), Err(Refused::Closed));

        // The app starts again. The key itself is nowhere in the file.
        let text = phones.text();
        assert!(!text.contains(&new));
        let mut later = Phones::parse(&text);
        assert_eq!(later.who(&new).unwrap().name, "iPhone");
        later.forget_all();
        assert_eq!(later.who(&new), None);
    }

    #[test]
    fn nobody_can_guess_for_long() {
        let mut phones = Phones::default();
        phones.new_code();
        let code = phones.code().unwrap().to_string();
        for _ in 0..GUESSES {
            assert_eq!(phones.pair("nothing", "x", ""), Err(Refused::Wrong));
        }
        // One time in a million it is the same one.
        assert!(phones.code() != Some(code.as_str()) && phones.code().is_some());
    }

    #[test]
    fn the_settings_come_back() {
        let mut phones =
            Phones::parse("on = yes\nport = 8766\nphone = aa My phone\nphone = bb\nx\n");
        assert_eq!((phones.on, phones.port), (true, Some(8766)));
        assert_eq!(
            phones.text(),
            "on = yes\nport = 8766\nphone = aa My phone\n"
        );
        for i in 0..MOST {
            phones.add(i.to_string(), "");
        }
        assert!(phones.list().len() == MOST && phones.list()[0].name == "Phone");
        // Whoever was here lately stays.
        phones.used(phones.list()[0].id);
        phones.add("new".into(), "");
        let sums: Vec<_> = phones.list().iter().map(|p| p.sum.as_str()).collect();
        assert_eq!(sums[MOST - 2..], ["0", "new"]);
        assert!(!Phones::parse("").on);
    }
}
