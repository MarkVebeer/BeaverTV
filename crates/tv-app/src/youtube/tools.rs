//! yt-dlp finds a video's streams and Deno runs YouTube's scripts for it.
//! Both are downloaded on the first start into the app's own data folder.
//! YouTube changes often, so a newer yt-dlp is looked for once a day, and a
//! newer Deno once a week. A download is only used when it has the checksum
//! that its makers published. Whatever goes wrong, the ones that are here stay.

use super::{download, now};
use cattube_core::player::{self, DENO, Tool, YT_DLP};
use cattube_core::process::{Cmd, find_executable};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// How long a tool may take to say its version. The first start is slow:
/// Defender reads all of it.
const FIRST_START: Duration = Duration::from_secs(60);

/// What is being done for a tool now, for the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// "yt-dlp"
    name: &'static str,
    work: Work,
    /// The tool is not here yet, so something may wait for it.
    pub needed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Work {
    Looking,
    /// Bytes so far, and all of them when that is known.
    Downloading(u64, Option<u64>),
    Unpacking,
}

impl Step {
    /// How far the download is, from 0 to 1.
    pub fn share(&self) -> Option<f32> {
        match self.work {
            Work::Looking => Some(0.0),
            Work::Downloading(done, all) => all.map(|all| done as f32 / all.max(1) as f32),
            Work::Unpacking => Some(1.0),
        }
    }
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let name = self.name;
        let mb = |bytes: u64| bytes.div_ceil(1_000_000);
        match self.work {
            Work::Looking => write!(f, "Looking for {name}"),
            Work::Downloading(done, Some(all)) => {
                write!(f, "Downloading {name}: {} of {} MB", mb(done), mb(all))
            }
            Work::Downloading(done, None) => write!(f, "Downloading {name}: {} MB", mb(done)),
            Work::Unpacking => write!(f, "Unpacking {name}"),
        }
    }
}

static STEP: Mutex<Option<Step>> = Mutex::new(None);

/// What [`ensure`] does now. `None` when it is not at work.
pub fn step() -> Option<Step> {
    STEP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_step(step: Option<Step>) {
    *STEP.lock().unwrap_or_else(|e| e.into_inner()) = step;
}

/// yt-dlp is there, so videos can play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// "yt-dlp 2026.12.01"
    pub version: String,
    /// What did not work this time.
    pub trouble: Option<String>,
    /// Nothing is missing.
    pub whole: bool,
}

/// Make sure both tools are there and current. With `look`, look for a newer
/// yt-dlp now. It takes as long as the downloads do, so run it on a job
/// thread. A second call waits for the first.
pub fn ensure(data: &Path, look: bool) -> Result<Ready, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let done = ensure_both(data, look);
    set_step(None);
    done
}

fn ensure_both(data: &Path, look: bool) -> Result<Ready, String> {
    std::fs::create_dir_all(data).map_err(|e| format!("Could not make the app's folder ({e})"))?;
    let mut trouble = None;
    let yt_dlp = Place::yt_dlp(data);
    if look || !yt_dlp.is_here() || !yt_dlp.checked_within(player::UPDATE_EVERY) {
        trouble = yt_dlp.update(&unzip).err();
    }
    // An older version of this app had yt-dlp as a single program.
    if yt_dlp.is_here() {
        let _ = std::fs::remove_file(data.join("yt-dlp.exe"));
    }
    if !player::yt_dlp_path(data).is_file() {
        return Err(trouble.unwrap_or_else(|| "yt-dlp is missing".into()));
    }
    let deno = Place::deno(data);
    let missing = js_runtime(data).is_none();
    if missing || (deno.is_here() && !deno.checked_within(player::UPDATE_DENO_EVERY)) {
        trouble = trouble.or(deno.update(&unzip).err());
    }
    Ok(Ready {
        version: version(data),
        trouble,
        whole: js_runtime(data).is_some(),
    })
}

/// A tool and where it lives.
struct Place<'a> {
    tool: &'a Tool,
    data: &'a Path,
    /// The program in the zip.
    program: &'static str,
    /// What is kept from the zip: its whole folder, or only the program.
    kept: PathBuf,
}

impl<'a> Place<'a> {
    fn yt_dlp(data: &'a Path) -> Self {
        Self {
            tool: &YT_DLP,
            data,
            program: "yt-dlp.exe",
            kept: player::yt_dlp_dir(data),
        }
    }

    fn deno(data: &'a Path) -> Self {
        Self {
            tool: &DENO,
            data,
            program: "deno.exe",
            kept: player::own_deno_path(data),
        }
    }

    /// "yt-dlp.new" and so on, next to the tool.
    fn file(&self, ending: &str) -> PathBuf {
        let name = self.program.trim_end_matches(".exe");
        self.data.join(format!("{name}.{ending}"))
    }

    fn is_here(&self) -> bool {
        self.kept.is_file() || self.kept.join(self.program).is_file()
    }

    fn checked_within(&self, time: Duration) -> bool {
        std::fs::read_to_string(self.file("checked"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            // A time to come is from a clock that was wrong.
            .and_then(|at| now().checked_sub(at))
            .is_some_and(|age| age <= time.as_secs())
    }

    /// Get the newest one, unless it is here. After an error the next call
    /// tries again.
    fn update(&self, unzip: &dyn Fn(&Path, &Path) -> Result<(), String>) -> Result<(), String> {
        let old = self.file("old.exe");
        // The power went out between the two steps of `replace`.
        if !self.kept.exists() && old.exists() {
            let _ = std::fs::rename(&old, &self.kept);
        }
        let here = self.is_here();
        let doing = |work| {
            set_step(Some(Step {
                name: self.tool.name,
                work,
                needed: !here,
            }));
        };
        let failed = |e| {
            let what = if here { "update" } else { "get" };
            tv_platform::log!("could not {what} {}: {e}", self.tool.name);
            e
        };
        doing(Work::Looking);
        let newest = newest(self.tool).map_err(failed)?;
        let have = std::fs::read_to_string(self.file("version")).unwrap_or_default();
        if !here || newest != have {
            self.get(&newest, here, &doing, unzip).map_err(failed)?;
            let _ = std::fs::write(self.file("version"), newest);
        }
        let _ = std::fs::write(self.file("checked"), now().to_string());
        Ok(())
    }

    /// Download a release, check it, unpack it under another name, and only
    /// then put it in its place.
    fn get(
        &self,
        tag: &str,
        here: bool,
        doing: &dyn Fn(Work),
        unzip: &dyn Fn(&Path, &Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let (zip, new, old) = (self.file("zip"), self.file("new"), self.file("old.exe"));
        let clean = || {
            let _ = std::fs::remove_file(&zip);
            let _ = std::fs::remove_dir_all(&new);
            // Never the only one that is left.
            if self.kept.exists() {
                let _ = std::fs::remove_dir_all(&old);
                let _ = std::fs::remove_file(&old);
            }
        };
        clean();
        let steps = || {
            let sums = download::text(&self.tool.address(tag, self.tool.sums))?;
            let from = self.tool.address(tag, self.tool.file);
            download::save(&from, &zip, &mut |done, all| {
                doing(Work::Downloading(done, all));
            })?;
            doing(Work::Unpacking);
            check(self.tool, &zip, &sums)?;
            std::fs::create_dir_all(&new).map_err(|e| e.to_string())?;
            unzip(&zip, &new)?;
            let program = new.join(self.program);
            if !program.is_file() {
                return Err(format!("The download of {} was not whole", self.tool.name));
            }
            // The one that is here works, so the new one has to as well.
            if here && run_version(&program).is_none() {
                return Err(format!("The new {} does not start", self.tool.name));
            }
            let whole_folder = !self.kept.ends_with(self.program);
            replace(if whole_folder { &new } else { &program }, &self.kept, &old)
        };
        let done = steps();
        clean();
        done
    }
}

/// The tag of the newest release.
fn newest(tool: &Tool) -> Result<String, String> {
    let page = download::target(&tool.latest())?;
    player::release_tag(&page)
        .map(String::from)
        .ok_or_else(|| "GitHub did not name the newest version".into())
}

/// Whether the zip is the one that its makers published.
fn check(tool: &Tool, zip: &Path, sums: &str) -> Result<(), String> {
    let wanted = tool
        .sum(sums)
        .ok_or_else(|| format!("There is no checksum for {}", tool.name))?;
    let found = std::fs::read(zip)
        .and_then(|bytes| tv_platform::system::sha256(&bytes))
        .map_err(|e| e.to_string())?;
    if found != wanted {
        return Err(format!("The download of {} was damaged", tool.name));
    }
    Ok(())
}

fn unzip(zip: &Path, to: &Path) -> Result<(), String> {
    let said = match player::unzip_cmd(zip, to).run() {
        Ok(done) if done.success() => return Ok(()),
        Ok(done) => done.failure_reason(),
        Err(e) => e.to_string(),
    };
    tv_platform::log!("tar failed: {said}");
    let said = said.to_lowercase();
    Err(
        if said.contains("no space") || said.contains("disk space") {
            download::DISK_FULL.into()
        } else {
            "Could not unpack the download".into()
        },
    )
}

/// Put `new` in the place of `now`, which goes to `old`. When that does not
/// work, everything stays. It fails while `now` runs.
fn replace(new: &Path, now: &Path, old: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Could not replace {} ({e})", now.display());
    if now.exists() {
        rename(now, old).map_err(failed)?;
    }
    rename(new, now).map_err(|e| {
        let _ = rename(old, now);
        failed(e)
    })
}

/// A virus scanner holds a program for a moment after it was unpacked or ran,
/// and Windows then does not let it move.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..20 {
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
    std::fs::rename(from, to)
}

/// The JavaScript runtime for yt-dlp (`deno:C:\\…`), if there is one yet.
pub fn js_runtime(data: &Path) -> Option<String> {
    player::js_runtime(data, &|n| find_executable(n))
}

/// A video did not open: get what is newer or missing, unless that was looked
/// for just now. True when there is something new.
pub fn update_after_failure(data: &Path) -> bool {
    let just_now = Place::yt_dlp(data).checked_within(Duration::from_secs(3600));
    if just_now && js_runtime(data).is_some() {
        return false;
    }
    let state = || {
        let version = std::fs::read_to_string(Place::yt_dlp(data).file("version"));
        (version.unwrap_or_default(), js_runtime(data))
    };
    let before = state();
    // The trouble is in the log.
    let _ = ensure(data, !just_now);
    state() != before
}

fn version(data: &Path) -> String {
    run_version(&player::yt_dlp_path(data))
        .map_or_else(|| "yt-dlp does not start".into(), |v| format!("yt-dlp {v}"))
}

/// What a program says about its version. `None` when it does not start.
fn run_version(program: &Path) -> Option<String> {
    let ask = Cmd::new(program.display().to_string())
        .arg("--version")
        .timeout(FIRST_START);
    let said = ask.run().ok().filter(|o| o.success())?;
    Some(said.stdout.lines().next()?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// GitHub, as far as this file needs it: a page for the newest release,
    /// its zip ("abc") and its checksum.
    struct GitHub {
        tag: &'static str,
        sum: &'static str,
        zip: &'static str,
        down: bool,
    }

    fn serve(github: &Arc<Mutex<GitHub>>) -> Tool {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let home = format!("http://{}", listener.local_addr().unwrap());
        let github = github.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                lines.find(|l| l.as_ref().is_ok_and(String::is_empty));
                let g = github.lock().unwrap();
                let path = request.split(' ').nth(1).unwrap();
                let answers = HashMap::from([
                    (format!("/tag/{}", g.tag), "a page".to_string()),
                    (format!("/download/{}/tool.zip", g.tag), g.zip.into()),
                    (
                        format!("/download/{}/sums", g.tag),
                        format!("{}  tool.zip\n", g.sum),
                    ),
                ]);
                let (status, to, body) = match answers.get(path) {
                    _ if g.down => (503, "", ""),
                    None if path == "/latest" => (302, g.tag, ""),
                    None => (404, "", ""),
                    Some(body) => (200, "", body.as_str()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nLocation: /tag/{to}\r\nConnection: close\r\n\
                     Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Tool {
            name: "yt-dlp",
            releases: home.leak(),
            file: "tool.zip",
            sums: "sums",
        }
    }

    #[test]
    fn an_update_that_fails_leaves_the_old_one() {
        let data = std::env::temp_dir().join(format!("tv-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let github = Arc::new(Mutex::new(GitHub {
            tag: "1",
            sum: ABC,
            zip: "abc",
            down: true,
        }));
        let tool = serve(&github);
        let place = Place {
            tool: &tool,
            ..Place::yt_dlp(&data)
        };
        let program = data.join("yt-dlp/yt-dlp.exe");
        // "Unpacks" a program that starts, or one that does not.
        let works = |_: &Path, to: &Path| {
            let fake = crate::youtube::stress::fake_yt_dlp();
            std::fs::copy(fake, to.join("yt-dlp.exe")).unwrap();
            Ok(())
        };
        let broken = |_: &Path, to: &Path| {
            std::fs::write(to.join("yt-dlp.exe"), "not a program").map_err(|e| e.to_string())
        };
        let empty = |_: &Path, _: &Path| Ok(());

        assert!(place.update(&broken).is_err() && !place.is_here());
        assert!(!place.checked_within(Duration::from_secs(60)));
        github.lock().unwrap().down = false;
        place.update(&broken).unwrap();
        let first = std::fs::read(&program).unwrap();
        assert!(place.checked_within(Duration::from_secs(60)));

        // Nothing new: nothing is unpacked.
        place.update(&|_, _| panic!("no download")).unwrap();

        let still_the_first = |why: &str, error: Result<(), String>| {
            let error = error.unwrap_err();
            assert!(error.contains(why), "{error}");
            assert_eq!(std::fs::read(&program).unwrap(), first);
            let names = std::fs::read_dir(&data).unwrap().count();
            assert_eq!(names, 3, "the tool, its version and when it was checked");
        };
        github.lock().unwrap().tag = "2";
        still_the_first("does not start", place.update(&broken));
        still_the_first("not whole", place.update(&empty));
        still_the_first(
            "full",
            place.update(&|_, _| Err(download::DISK_FULL.into())),
        );
        github.lock().unwrap().zip = "abd";
        still_the_first("damaged", place.update(&works));
        github.lock().unwrap().down = true;
        still_the_first("GitHub", place.update(&works));

        *github.lock().unwrap() = GitHub {
            tag: "2",
            sum: ABC,
            zip: "abc",
            down: false,
        };
        place.update(&works).unwrap();
        assert_ne!(std::fs::read(&program).unwrap(), first);
        assert_eq!(step().unwrap().to_string(), "Unpacking yt-dlp");

        // The power went out with the old one already moved away.
        std::fs::rename(&place.kept, place.file("old.exe")).unwrap();
        place.update(&|_, _| panic!("no download")).unwrap();
        assert!(place.is_here());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn the_progress_reads_as_a_sentence() {
        let step = |work| Step {
            name: "Deno",
            work,
            needed: true,
        };
        let half = step(Work::Downloading(20_500_000, Some(41_000_000)));
        assert_eq!(half.to_string(), "Downloading Deno: 21 of 41 MB");
        assert_eq!(half.share(), Some(0.5));
        let unknown = step(Work::Downloading(1, None));
        assert_eq!(unknown.to_string(), "Downloading Deno: 1 MB");
        assert_eq!(unknown.share(), None);
    }

    #[test]
    fn yt_dlp_is_looked_for_again_after_a_day() {
        let data = std::env::temp_dir().join(format!("tv-checked-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let place = Place::yt_dlp(&data);
        let hour = Duration::from_secs(3600);
        assert!(!place.checked_within(hour));
        for (at, recent) in [(now(), true), (now() - 7200, false), (now() + 7200, false)] {
            std::fs::write(place.file("checked"), at.to_string()).unwrap();
            assert_eq!(place.checked_within(hour), recent);
        }
        std::fs::remove_dir_all(data).unwrap();
    }
}
