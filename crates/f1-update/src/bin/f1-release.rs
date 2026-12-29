//! For whoever publishes releases: make the signing key, and sign a release.
//!
//! `f1-release keygen <private key file> <public key file>`
//! `f1-release manifest <version> <dir> <platform>=<file name>...`
//!   (the private key in `F1_SIGNING_KEY`)

use f1_update::release::{self, Manifest, APP, MANIFEST, SIGNATURE};
use std::path::Path;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let write = |path: &Path, text: &str| std::fs::write(path, text).map_err(|e| format!("{e}"));
    match args.first().map(String::as_str) {
        Some("keygen") if args.len() == 3 => {
            let (private, public) = (Path::new(&args[1]), Path::new(&args[2]));
            if private.exists() {
                return Err(format!(
                    "{} already exists; a new key would cut off every released game",
                    private.display()
                ));
            }
            let (secret, open) = release::generate()?;
            write(private, &format!("{secret}\n"))?;
            write(
                public,
                &format!(
                    "# Public key that release manifests must be signed with (64 hex digits).\n\
                     # Written by scripts/make-signing-key.\n{open}\n"
                ),
            )
        }
        Some("manifest") if args.len() >= 4 => {
            let version = args[1].trim_start_matches('v');
            semver::Version::parse(version).map_err(|e| format!("version {version}: {e}"))?;
            let dir = Path::new(&args[2]);
            let files = args[3..]
                .iter()
                .map(|a| {
                    let (platform, name) = a.split_once('=').ok_or("platform=file")?;
                    let data = std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
                    Ok(release::entry(platform, name, &data))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let manifest = Manifest {
                app: APP.into(),
                version: version.into(),
                files,
            };
            let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
            let private = std::env::var("F1_SIGNING_KEY")
                .map_err(|_| "F1_SIGNING_KEY is not set (see docs/RELEASE.md)")?;
            let (signature, key) = release::sign(&private, text.as_bytes())?;
            // A release signed with another key would be refused by every game.
            if release::public_key(include_str!("../../release-key.pub")) != Some(key) {
                return Err("F1_SIGNING_KEY does not belong to crates/f1-update/release-key.pub".into());
            }
            write(&dir.join(MANIFEST), &text)?;
            write(&dir.join(SIGNATURE), &signature)
        }
        _ => Err("usage: f1-release keygen <private> <public> | manifest <version> <dir> <platform>=<file>...".into()),
    }
}
