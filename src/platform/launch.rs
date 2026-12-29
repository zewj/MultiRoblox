//! Finding the Roblox player and starting it.

use super::processes::PLAYER;
use super::shell;
use crate::backend::{LaunchRequest, Target};
use crate::error::{Action, BackendError};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use tracing::warn;

/// Roblox itself and the bootstrappers that keep it in a folder of their own.
const INSTALLERS: [&str; 5] = [
    "Roblox",
    "Bloxstrap",
    "Fishstrap",
    "Voidstrap",
    "Froststrap",
];

#[derive(Debug, PartialEq, Eq)]
enum Plan<'a> {
    Run {
        exe: PathBuf,
        args: Vec<&'a str>,
    },
    /// Leave it to the program registered for Roblox links.
    Handler(String),
}

/// Returns the process when we started it ourselves.
pub fn start(request: LaunchRequest<'_>) -> Result<Option<Child>, BackendError> {
    match plan(request, newest_player)? {
        Plan::Run { exe, args } => run(&exe, &args).map(Some),
        Plan::Handler(link) => {
            if !request.args.is_empty() {
                warn!(
                    "No RobloxPlayerBeta.exe was found, so Roblox opens through its link handler, without the extra arguments"
                );
            }
            shell::open(link, Action::OpenLink).map(|()| None)
        }
    }
}

fn plan(
    request: LaunchRequest<'_>,
    newest: impl FnOnce() -> Option<PathBuf>,
) -> Result<Plan<'_>, BackendError> {
    let link = match request.target {
        Target::Home => None,
        Target::Link(link) => Some(link.as_str()),
    };
    let through_handler = link.is_some() && request.use_protocol_handler && request.args.is_empty();
    let exe = match request.exe {
        Some(exe) if exe.is_file() => Some(exe.to_owned()),
        Some(_) => return Err(BackendError::ClientMissing),
        None if through_handler => None,
        None => newest(),
    };
    let Some(exe) = exe else {
        return Ok(Plan::Handler(one_argument(link.unwrap_or("roblox://"))));
    };
    let mut args = vec!["--app"];
    args.extend(link.into_iter().flat_map(|link| ["--deeplink", link]));
    args.extend(request.args.iter().map(String::as_str));
    Ok(Plan::Run { exe, args })
}

/// Windows copies a link into the handler's command line as it is, where a space or a quote would
/// start another argument.
fn one_argument(link: &str) -> String {
    let encode = |c| match c {
        '\0'..=' ' | '"' | '\\' => format!("%{:02X}", u32::from(c)),
        _ => c.to_string(),
    };
    link.chars().map(encode).collect()
}

fn run(exe: &Path, args: &[&str]) -> Result<Child, BackendError> {
    Command::new(exe).args(args).spawn().map_err(|error| {
        match (error.kind(), error.raw_os_error()) {
            // An update moved it away since we looked.
            (io::ErrorKind::NotFound, _) => BackendError::ClientMissing,
            (_, Some(code)) => BackendError::Os {
                action: Action::StartClient,
                code: code.unsigned_abs(),
            },
            _ => BackendError::file(Action::StartClient, &error),
        }
    })
}

/// The most recently changed player in the usual install folders.
pub fn newest_player() -> Option<PathBuf> {
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut players = Vec::new();
    let mut versions = Vec::new();
    for folder in local
        .iter()
        .flat_map(|local| INSTALLERS.map(|name| local.join(name)))
    {
        players.push(folder.join("Roblox").join("Player").join(PLAYER));
        versions.push(folder.join("Versions"));
    }
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        let programs = env::var_os(variable).map(PathBuf::from);
        versions.extend(programs.map(|folder| folder.join("Roblox").join("Versions")));
    }
    newest_of(players, &versions)
}

fn newest_of(mut players: Vec<PathBuf>, versions: &[PathBuf]) -> Option<PathBuf> {
    let folders = versions
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok());
    players.extend(
        folders
            .flatten()
            .flatten()
            .map(|entry| entry.path().join(PLAYER)),
    );
    players
        .into_iter()
        .filter_map(|player| {
            let data = fs::metadata(&player).ok().filter(fs::Metadata::is_file)?;
            Some((data.modified().ok(), player))
        })
        .max_by_key(|(changed, _)| *changed)
        .map(|(_, player)| player)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    const LINK: &str = "roblox://placeId=1818&accessCode=secret";
    const FOUND: &str = r"C:\Versions\version-1\RobloxPlayerBeta.exe";

    struct Case {
        link: bool,
        exe: Option<PathBuf>,
        args: Vec<String>,
        handler: bool,
        found: bool,
    }

    impl Case {
        fn plan(&self) -> Result<(String, Vec<String>), BackendError> {
            let target = match self.link {
                true => Target::Link(LINK.into()),
                false => Target::Home,
            };
            let request = LaunchRequest {
                target: &target,
                exe: self.exe.as_deref(),
                args: &self.args,
                use_protocol_handler: self.handler,
            };
            let newest = || self.found.then(|| FOUND.into());
            plan(request, newest).map(|plan| match plan {
                Plan::Run { exe, args } => (
                    exe.display().to_string(),
                    args.into_iter().map(str::to_owned).collect(),
                ),
                Plan::Handler(link) => ("handler".to_owned(), vec![link]),
            })
        }
    }

    const PLAIN: Case = Case {
        link: false,
        exe: None,
        args: Vec::new(),
        handler: false,
        found: true,
    };

    fn ran(exe: &str, args: &[&str]) -> Result<(String, Vec<String>), BackendError> {
        Ok((exe.into(), args.iter().map(|&arg| arg.into()).collect()))
    }

    #[test]
    fn home_starts_the_newest_player_or_the_handler() {
        assert_eq!(PLAIN.plan(), ran(FOUND, &["--app"]));
        let handler = Case {
            handler: true,
            ..PLAIN
        };
        assert_eq!(handler.plan(), ran(FOUND, &["--app"]));
        let missing = Case {
            found: false,
            ..PLAIN
        };
        assert_eq!(missing.plan(), ran("handler", &["roblox://"]));
    }

    #[test]
    fn links_follow_the_setting() {
        let link = Case {
            link: true,
            ..PLAIN
        };
        assert_eq!(link.plan(), ran(FOUND, &["--app", "--deeplink", LINK]));
        let handler = Case {
            link: true,
            handler: true,
            ..PLAIN
        };
        assert_eq!(handler.plan(), ran("handler", &[LINK]));
        let missing = Case {
            link: true,
            found: false,
            ..PLAIN
        };
        assert_eq!(missing.plan(), ran("handler", &[LINK]));
    }

    #[test]
    fn arguments_need_a_direct_start() {
        let args = vec!["--fps".to_owned(), "60".to_owned()];
        let handler = Case {
            link: true,
            handler: true,
            args: args.clone(),
            ..PLAIN
        };
        assert_eq!(
            handler.plan(),
            ran(FOUND, &["--app", "--deeplink", LINK, "--fps", "60"])
        );
        let missing = Case {
            args,
            found: false,
            ..PLAIN
        };
        assert_eq!(missing.plan(), ran("handler", &["roblox://"]));
    }

    #[test]
    fn a_chosen_player_always_wins_and_must_exist() {
        let ours = env::current_exe().unwrap();
        let chosen = Case {
            link: true,
            handler: true,
            exe: Some(ours.clone()),
            ..PLAIN
        };
        let expected = ran(&ours.display().to_string(), &["--app", "--deeplink", LINK]);
        assert_eq!(chosen.plan(), expected);
        let moved = Case {
            exe: Some(ours.with_file_name("gone.exe")),
            ..PLAIN
        };
        assert_eq!(moved.plan(), Err(BackendError::ClientMissing));
        let folder = Case {
            exe: Some(env::temp_dir()),
            ..PLAIN
        };
        assert_eq!(folder.plan(), Err(BackendError::ClientMissing));
    }

    #[test]
    fn failed_starts_never_repeat_the_link() {
        let missing = env::temp_dir().join("multiroblox-no-such-player.exe");
        let error = run(&missing, &["--app", "--deeplink", LINK]).unwrap_err();
        assert_eq!(error, BackendError::ClientMissing);
        // A text file isn't a program.
        let text = env::temp_dir().join(format!("multiroblox-{}.exe", std::process::id()));
        fs::write(&text, "not a program").unwrap();
        let error = run(&text, &["--app", "--deeplink", LINK]).unwrap_err();
        fs::remove_file(&text).unwrap();
        assert!(
            matches!(
                error,
                BackendError::Os {
                    action: Action::StartClient,
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(!format!("{error:?} {error}").contains("secret"));
    }

    #[test]
    fn the_newest_player_wins_wherever_it_is() {
        let root = env::temp_dir().join(format!("multiroblox-players-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let versions = root.join("Roblox").join("Versions");
        let direct = root
            .join("Bloxstrap")
            .join("Roblox")
            .join("Player")
            .join(PLAYER);
        let now = SystemTime::now();
        let place = |path: PathBuf, age: u64| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let file = fs::File::create(&path).unwrap();
            file.set_modified(now - Duration::from_secs(age)).unwrap();
            path
        };
        let old = place(versions.join("version-a").join(PLAYER), 300);
        let new = place(versions.join("version-b").join(PLAYER), 100);
        fs::create_dir_all(versions.join("version-c-without-a-player")).unwrap();
        fs::create_dir_all(versions.join("version-d").join(PLAYER)).unwrap();
        let direct = place(direct, 200);

        let missing = root.join("Nothing");
        let search = |players: &[&PathBuf], versions: &[&PathBuf]| {
            let players = players.iter().map(|&path| path.clone()).collect();
            let versions: Vec<PathBuf> = versions.iter().map(|&path| path.clone()).collect();
            newest_of(players, &versions)
        };
        let both = search(&[&direct], &[&missing, &versions]);
        assert_eq!(both.as_ref(), Some(&new), "not {old:?}");
        assert_eq!(search(&[&direct], &[&missing]), Some(direct));
        assert_eq!(search(&[&missing], &[]), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_player_found_here_is_a_real_one() {
        if let Some(player) = newest_player() {
            assert!(player.is_file());
            assert!(player.ends_with(PLAYER));
        }
    }

    #[test]
    fn a_link_stays_one_argument_for_the_handler() {
        let raw = r#"roblox://placeId=1&launchData={"a":"b c"} --content D:\x"#;
        let target = Target::Link(raw.into());
        let request = LaunchRequest {
            target: &target,
            exe: None,
            args: &[],
            use_protocol_handler: true,
        };
        let one = "roblox://placeId=1&launchData={%22a%22:%22b%20c%22}%20--content%20D:%5Cx";
        assert_eq!(plan(request, || None), Ok(Plan::Handler(one.into())));
    }
}
