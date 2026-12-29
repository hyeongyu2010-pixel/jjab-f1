//! The updater against a release server on this machine, with a test key.

use super::*;
use crate::install::Program;
use crate::release::{entry, generate, sign, File};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const NAME: &str = "JJAB-F1-windows-x64.exe";
const GAME: &[u8] = b"the new game, version 0.2.0";

/// Path to (status, body, bytes to claim).
type Pages = Arc<Mutex<HashMap<String, (u16, Vec<u8>, usize)>>>;

struct Server {
    base: String,
    pages: Pages,
    private: String,
    config: Config,
}

impl Server {
    fn new() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let pages: Pages = Arc::default();
        let served = pages.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(&stream).lines();
                let request = lines.next().and_then(Result::ok).unwrap_or_default();
                for line in lines.by_ref() {
                    if line.map_or(true, |l| l.is_empty()) {
                        break;
                    }
                }
                let path = request.split(' ').nth(1).unwrap_or("").to_string();
                let (status, body, length) = served
                    .lock()
                    .expect("pages")
                    .get(&path)
                    .cloned()
                    .unwrap_or((404, Vec::new(), 0));
                let location = if status == 302 {
                    format!("Location: {}\r\n", String::from_utf8_lossy(&body))
                } else {
                    String::new()
                };
                let mut out = &stream;
                let _ = write!(
                    out,
                    "HTTP/1.1 {status} x\r\n{location}Content-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                let _ = out.write_all(&body);
            }
        });
        let (private, public) = generate().expect("key");
        let config = Config::local(&base, release::unhex(&public).expect("hex"));
        Server {
            base,
            pages,
            private,
            config,
        }
    }

    fn page(&self, path: &str, body: &[u8]) {
        let page = (200, body.to_vec(), body.len());
        self.pages.lock().expect("pages").insert(path.into(), page);
    }

    /// A release tagged `tag` whose manifest says `version` and lists `file`,
    /// signed with `private`.
    fn publish(&self, tag: &str, version: &str, file: File, private: &str) {
        let manifest = Manifest {
            app: APP.into(),
            version: version.into(),
            files: vec![file],
        };
        let manifest = serde_json::to_vec(&manifest).expect("json");
        let signature = sign(private, &manifest).expect("sign").0;
        let asset = |name: &str, size: usize| {
            serde_json::json!({
                "name": name,
                "size": size,
                "browser_download_url": format!("{}/dl/{name}", self.base),
            })
        };
        let listing = serde_json::json!({
            "tag_name": tag,
            "body": "notes",
            "assets": [
                asset(NAME, GAME.len()),
                asset(MANIFEST, manifest.len()),
                asset(SIGNATURE, signature.len()),
            ],
        });
        self.page("/latest", listing.to_string().as_bytes());
        self.page(&format!("/dl/{MANIFEST}"), &manifest);
        self.page(&format!("/dl/{SIGNATURE}"), signature.as_bytes());
        self.page(&format!("/dl/{NAME}"), GAME);
    }

    fn good(&self) {
        self.publish(
            "v0.2.0",
            "0.2.0",
            entry("windows-x64", NAME, GAME),
            &self.private,
        );
    }

    fn check(&self) -> Result<Option<Release>, Error> {
        check(&self.config, "0.1.0")
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("jjab-f1-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("folder");
    dir
}

fn fetch_to(server: &Server, release: &Release, to: &Path) -> Result<(), Error> {
    download(
        &server.config,
        release,
        to,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

#[test]
fn a_good_release_is_fetched_and_put_in_place() {
    let server = Server::new();
    server.good();
    let release = server.check().expect("check").expect("newer");
    assert_eq!(
        (release.version.as_str(), release.notes.as_str()),
        ("0.2.0", "notes")
    );
    // Any file name, as a player may have renamed it.
    let dir = folder("good");
    let exe = dir.join("jjab-f1-new.exe");
    std::fs::write(&exe, b"old").expect("write");
    let program = Program::file(exe.clone());
    let new = program.prepare().expect("writable").join(&release.name);
    fetch_to(&server, &release, &new).expect("download");
    assert_eq!(std::fs::read(&new).expect("read"), GAME);
    // The stand-in for the new version confirms itself and ends.
    let confirm = program.clone();
    program
        .install_for_test(&new, |_| {
            confirm.confirm();
            quick_exit(0)
        })
        .expect("install");
    assert_eq!(std::fs::read(&exe).expect("read"), GAME);
    program.clean();
    assert!(!dir.join("jjab-f1-new.exe.old").exists());
    assert!(!program.staging().exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_new_version_that_dies_is_rolled_back() {
    let dir = folder("rollback");
    let exe = dir.join("game.exe");
    let new = dir.join("new");
    std::fs::write(&exe, b"old").expect("write");
    std::fs::write(&new, b"broken").expect("write");
    let program = Program::file(exe.clone());
    let mut starts = 0;
    let result = program.install_for_test(&new, |_| {
        starts += 1;
        quick_exit(1)
    });
    assert!(result.is_err());
    // The broken one once, then the old one again.
    assert_eq!(starts, 2);
    assert_eq!(std::fs::read(&exe).expect("read"), b"old");
    let _ = std::fs::remove_dir_all(dir);
}

fn quick_exit(code: u8) -> std::io::Result<std::process::Child> {
    let mut command = std::process::Command::new(if cfg!(windows) { "cmd" } else { "sh" });
    let flag = if cfg!(windows) { "/C" } else { "-c" };
    command.args([flag, &format!("exit {code}")]).spawn()
}

#[test]
fn nothing_newer_and_downgrades_are_refused() {
    let server = Server::new();
    server.good();
    assert_eq!(check(&server.config, "0.2.0"), Ok(None));
    assert_eq!(check(&server.config, "1.0.0"), Ok(None));
    // A newer tag over an older signed manifest.
    server.publish(
        "v0.3.0",
        "0.0.9",
        entry("windows-x64", NAME, GAME),
        &server.private,
    );
    assert_eq!(server.check(), Err(Error::Refused("version")));
}

#[test]
fn unsigned_wrongly_signed_and_foreign_releases_are_refused() {
    let server = Server::new();
    server.publish(
        "v0.2.0",
        "0.2.0",
        entry("windows-x64", NAME, GAME),
        &generate().expect("key").0,
    );
    assert_eq!(server.check(), Err(Error::Refused("signature")));
    server.good();
    server.page(&format!("/dl/{SIGNATURE}"), b"");
    assert_eq!(server.check(), Err(Error::Refused("signature")));
    // Signed, then changed.
    server.good();
    server.page(&format!("/dl/{MANIFEST}"), br#"{"app":"jjab-f1"}"#);
    assert_eq!(server.check(), Err(Error::Refused("signature")));
    server.publish(
        "v0.2.0",
        "0.2.0",
        entry("macos-universal", NAME, GAME),
        &server.private,
    );
    assert_eq!(server.check(), Err(Error::Refused("platform")));
}

#[test]
fn a_wrong_file_is_not_kept() {
    let server = Server::new();
    server.good();
    let release = server.check().expect("check").expect("newer");
    let dir = folder("hash");
    let to = dir.join(NAME);
    let clean = |to: &Path| !to.exists() && !to.with_extension("part").exists();
    // The same size, other contents.
    let mut other = GAME.to_vec();
    other[0] ^= 1;
    server.page(&format!("/dl/{NAME}"), &other);
    assert_eq!(
        fetch_to(&server, &release, &to),
        Err(Error::Refused("hash"))
    );
    assert!(clean(&to));
    // The connection drops half way.
    server.pages.lock().expect("pages").insert(
        format!("/dl/{NAME}"),
        (200, GAME[..10].to_vec(), GAME.len()),
    );
    assert_eq!(fetch_to(&server, &release, &to), Err(Error::Unreachable));
    assert!(clean(&to));
    // Longer than promised.
    server.page(&format!("/dl/{NAME}"), &[0; 100]);
    assert_eq!(
        fetch_to(&server, &release, &to),
        Err(Error::Refused("size"))
    );
    assert!(clean(&to));
    // Cancelled.
    server.good();
    let cancel = AtomicBool::new(true);
    let result = download(&server.config, &release, &to, &cancel, &mut |_| {});
    assert_eq!(result, Err(Error::Cancelled));
    assert!(clean(&to));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn redirects_stay_on_known_hosts() {
    let server = Server::new();
    server.good();
    let release = server.check().expect("check").expect("newer");
    let dir = folder("redirect");
    let to = dir.join(NAME);
    server.page("/moved", GAME);
    let redirect = |to: String| {
        let page = (302, to.into_bytes(), 0);
        server
            .pages
            .lock()
            .expect("pages")
            .insert(format!("/dl/{NAME}"), page);
    };
    redirect(format!("{}/moved", server.base));
    fetch_to(&server, &release, &to).expect("followed");
    redirect("http://example.com/game".into());
    assert_eq!(
        fetch_to(&server, &release, &to),
        Err(Error::Refused("redirect"))
    );
    let real = Config::release();
    assert!(allowed(&real, "https://objects.githubusercontent.com/a"));
    for url in [
        "http://github.com/a",
        "https://evilgithubusercontent.com/a",
        "https://github.com.evil.example/a",
        "https://github.com@evil.example/a",
        "https://127.0.0.1/a",
    ] {
        assert!(!allowed(&real, url), "{url}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_folder_that_cannot_be_written_is_told_apart() {
    let dir = folder("locked");
    let exe = dir.join("game.exe");
    std::fs::write(&exe, b"old").expect("write");
    // A file where the staging folder should be stands in for a folder the
    // player may not write to.
    std::fs::write(dir.join(".jjab-f1-update"), b"").expect("write");
    assert!(Program::file(exe).prepare().is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_a_release_key_nothing_is_accepted() {
    let mut config = Server::new().config;
    config.key = None;
    assert!(!config.ready());
    assert_eq!(check(&config, "0.1.0"), Err(Error::NotReady));
}
