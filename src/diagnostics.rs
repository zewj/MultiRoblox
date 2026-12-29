//! The report behind "Export diagnostics" and `--doctor`. People paste it into public issues, so
//! names, links and notes stay out of it and all other text is redacted.

use crate::backend::{Audit, InstanceView, LockStatus, PlayerStatus, Snapshot, SystemInfo};
use crate::config::{self, Behaviour, Config, Interface, Rules};
use crate::error::ErrorInfo;
use crate::instance::{InstanceId, InstanceState};
use crate::logging::LogLine;
use crate::redact;
use chrono::{DateTime, Local, SecondsFormat};
use serde::Serialize;
use std::cmp::Reverse;
use std::path::Path;

pub struct Facts<'a> {
    pub system: SystemInfo,
    pub processors: u32,
    pub config: &'a Config,
    /// `None` before the first check.
    pub player: Option<&'a PlayerStatus>,
    /// Link schemes and the command Windows runs for each.
    pub handlers: &'a [(&'static str, Option<String>)],
    pub snapshot: &'a Snapshot,
    pub audit: Option<&'a Audit>,
    pub log: &'a [LogLine],
}

/// Pretty JSON, in the order someone would read it.
pub fn report(facts: &Facts<'_>) -> String {
    let private = Private::known_from(facts);
    let report = Report {
        version: env!("CARGO_PKG_VERSION"),
        created: stamp(Local::now()),
        system: System {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            processors: facts.processors,
            elevated: facts.system.elevated,
            simulated: facts.system.features.simulated,
        },
        player: Player::new(facts.player, &private),
        link_handlers: facts
            .handlers
            .iter()
            .map(|(scheme, command)| Handler {
                scheme,
                command: command.as_deref().map(|command| private.hide(command)),
            })
            .collect(),
        lock: Lock::new(&facts.snapshot.lock, &private),
        watching: facts.snapshot.watching,
        last_scan: facts.audit.map(Scan::new),
        clients: facts
            .snapshot
            .instances
            .iter()
            .map(|client| Client::new(client, &private))
            .collect(),
        last_error: facts
            .audit
            .and_then(|audit| audit.last_error.as_ref())
            .map(|error| Failure::new(error, &private)),
        settings: Settings {
            file: private.hide_path(&config::file()),
            schema_version: facts.config.schema_version,
            profiles: facts.config.profiles.len(),
            recent_places: facts.config.recent.len(),
            custom_player: facts.config.client.exe.is_some(),
            joins_through_link_handler: facts.config.client.use_protocol_handler,
            rules: &facts.config.rules,
            interface: &facts.config.interface,
            behaviour: &facts.config.behaviour,
        },
        log: facts
            .log
            .iter()
            .map(|line| Line {
                at: stamp(line.at),
                level: line.severity.label(),
                client: line.instance,
                text: private.hide(&line.text),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&report).expect("plain structs always serialise")
}

pub fn file_name() -> String {
    format!(
        "multiroblox-diagnostics-{}.json",
        Local::now().format("%Y-%m-%d")
    )
}

fn stamp(at: DateTime<Local>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, false)
}

#[derive(Serialize)]
struct Report<'a> {
    version: &'static str,
    created: String,
    system: System,
    player: Player,
    link_handlers: Vec<Handler<'a>>,
    lock: Lock,
    watching: bool,
    last_scan: Option<Scan<'a>>,
    clients: Vec<Client>,
    last_error: Option<Failure>,
    settings: Settings<'a>,
    log: Vec<Line>,
}

#[derive(Serialize)]
struct System {
    os: &'static str,
    arch: &'static str,
    processors: u32,
    elevated: bool,
    simulated: bool,
}

#[derive(Serialize)]
struct Player {
    status: &'static str,
    path: Option<String>,
}

impl Player {
    fn new(player: Option<&PlayerStatus>, private: &Private) -> Self {
        let (status, path) = match player {
            None => ("not checked yet", None),
            Some(PlayerStatus::Chosen(path)) => ("chosen in settings", Some(path)),
            Some(PlayerStatus::ChosenMissing(path)) => {
                ("chosen in settings but missing", Some(path))
            }
            Some(PlayerStatus::Found(path)) => ("found automatically", Some(path)),
            Some(PlayerStatus::HandlerOnly) => ("not found, only a link handler", None),
            Some(PlayerStatus::Missing) => ("not found", None),
        };
        Self {
            status,
            path: path.map(|path| private.hide_path(path)),
        }
    }
}

#[derive(Serialize)]
struct Handler<'a> {
    scheme: &'a str,
    command: Option<String>,
}

#[derive(Serialize)]
struct Lock {
    status: &'static str,
    since: Option<String>,
    error: Option<Failure>,
}

impl Lock {
    fn new(lock: &LockStatus, private: &Private) -> Self {
        let (status, since, error) = match lock {
            LockStatus::Released => ("released", None, None),
            LockStatus::Held { since } => ("held", Some(stamp(*since)), None),
            LockStatus::Blocked(error) => ("held by something else", None, Some(error)),
            LockStatus::Failed(error) => ("failed", None, Some(error)),
        };
        Self {
            status,
            since,
            error: error.map(|error| Failure::new(error, private)),
        }
    }
}

#[derive(Serialize)]
struct Failure {
    summary: String,
    cause: String,
    code: String,
}

impl Failure {
    fn new(error: &ErrorInfo, private: &Private) -> Self {
        Self {
            summary: private.hide(&error.summary),
            cause: private.hide(&error.cause),
            code: private.hide(&error.code),
        }
    }
}

#[derive(Serialize)]
struct Scan<'a> {
    at: String,
    took_ms: f64,
    launched_pids: &'a [u32],
    adopted_pids: &'a [u32],
}

impl<'a> Scan<'a> {
    fn new(audit: &'a Audit) -> Self {
        Self {
            at: stamp(audit.scanned_at),
            took_ms: (audit.scan_took.as_secs_f64() * 10_000.0).round() / 10.0,
            launched_pids: &audit.launched,
            adopted_pids: &audit.adopted,
        }
    }
}

#[derive(Serialize)]
struct Client {
    id: InstanceId,
    state: &'static str,
    exit: Option<String>,
    error: Option<Failure>,
    adopted: bool,
    pid: Option<u32>,
    path: String,
    has_window: bool,
    uptime_seconds: Option<u64>,
    memory_bytes: Option<u64>,
    cpu_percent: Option<f64>,
    /// Which automatic restart comes next, as "2 of 3".
    restart: Option<String>,
}

impl Client {
    fn new(client: &InstanceView, private: &Private) -> Self {
        let (exit, error) = match &client.state {
            InstanceState::Exited(info) => (Some(info.describe()), None),
            InstanceState::Failed(error) => (None, Some(Failure::new(error, private))),
            InstanceState::Idle
            | InstanceState::Queued
            | InstanceState::PreparingLock
            | InstanceState::Spawning
            | InstanceState::Running
            | InstanceState::Stopping => (None, None),
        };
        Self {
            id: client.id,
            state: client.state.label(),
            exit,
            error,
            adopted: client.adopted,
            pid: client.pid,
            path: private.hide(&client.path),
            has_window: client.has_window,
            uptime_seconds: client.uptime.map(|uptime| uptime.as_secs()),
            memory_bytes: client.memory,
            cpu_percent: client.cpu.map(|cpu| (f64::from(cpu) * 10.0).round() / 10.0),
            restart: client
                .retry
                .map(|retry| format!("{} of {}", retry.attempt, retry.of)),
        }
    }
}

#[derive(Serialize)]
struct Settings<'a> {
    file: String,
    schema_version: u32,
    profiles: usize,
    recent_places: usize,
    custom_player: bool,
    joins_through_link_handler: bool,
    // These three hold switches and numbers only. Text would have to go through `Private`.
    rules: &'a Rules,
    interface: &'a Interface,
    behaviour: &'a Behaviour,
}

#[derive(Serialize)]
struct Line {
    at: String,
    level: &'static str,
    client: Option<InstanceId>,
    text: String,
}

/// Names that log lines and paths may contain, and what the report says instead.
struct Private(Vec<(String, String)>);

impl Private {
    fn known_from(facts: &Facts<'_>) -> Self {
        let clients = facts
            .snapshot
            .instances
            .iter()
            .map(|client| (client.label.trim(), format!("client {}", client.id)));
        let profiles = facts
            .config
            .profiles
            .iter()
            .map(|profile| (profile.alias.trim(), "a profile".to_owned()));
        let mut names: Vec<_> = clients
            .chain(profiles)
            .filter(|(name, _)| !name.is_empty() && !is_default_label(name))
            .map(|(name, stand_in)| (name.to_owned(), stand_in))
            .collect();
        // Profile folders aren't always under "Users".
        for variable in ["USERNAME", "USER"] {
            if let Ok(user) = std::env::var(variable)
                && !user.is_empty()
            {
                names.push((user, "[user]".to_owned()));
            }
        }
        // "Farm 2" has to go before "Farm".
        names.sort_by_key(|(name, _)| Reverse(name.len()));
        Self(names)
    }

    fn hide(&self, text: &str) -> String {
        let mut text = redact::line(text).into_owned();
        for (name, stand_in) in &self.0 {
            if text.contains(name.as_str()) {
                text = swap_words(&text, name, stand_in);
            }
        }
        text
    }

    fn hide_path(&self, path: &Path) -> String {
        self.hide(&path.to_string_lossy())
    }
}

/// "Roblox" or "Roblox #3", which say nothing about anybody.
fn is_default_label(name: &str) -> bool {
    name.strip_prefix("Roblox").is_some_and(|rest| {
        rest.is_empty()
            || rest
                .trim_start()
                .strip_prefix('#')
                .is_some_and(|number| number.chars().all(|c| c.is_ascii_digit()))
    })
}

/// Whole words only, so a client called "a" doesn't shred the log.
fn swap_words(text: &str, name: &str, stand_in: &str) -> String {
    let joined = |neighbour: Option<char>| neighbour.is_some_and(char::is_alphanumeric);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (start, _) in text.match_indices(name) {
        let end = start + name.len();
        if joined(text[..start].chars().next_back()) || joined(text[end..].chars().next()) {
            continue;
        }
        out.push_str(&text[done..start]);
        out.push_str(stand_in);
        done = end;
    }
    out.push_str(&text[done..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Features, Retry};
    use crate::config::{Client as Player, Game, Profile};
    use crate::error::{Action, BackendError};
    use crate::instance::{ExitCause, ExitInfo};
    use crate::logging::Severity;
    use serde_json::Value;
    use std::path::PathBuf;
    use std::time::Duration;

    /// None of these may ever be readable in a report.
    const SECRETS: [&str; 13] = [
        "Some Person",
        "5550199",
        "TICKETVALUE",
        "COOKIEVALUE",
        "Grandma's laptop",
        "Secret farm",
        "hidden-tag",
        "ARGVALUE",
        "Remember the milk",
        "Blox Hideout",
        "Old hideout",
        "9988776655",
        "Quiet corner",
    ];

    const HOME: &str = r"C:\Users\Some Person\AppData\Local";
    const COOKIE: &str = "_|WARNING:-DO-NOT-SHARE-THIS.--x|_COOKIEVALUE";

    fn line(seq: u64, instance: Option<InstanceId>, text: &str) -> LogLine {
        LogLine {
            seq,
            at: Local::now(),
            severity: Severity::Info,
            instance,
            text: text.into(),
        }
    }

    fn error() -> ErrorInfo {
        let denied = BackendError::Os {
            action: Action::CloseClient,
            code: 5,
        };
        ErrorInfo {
            cause: format!(r"{HOME}\x.exe refused roblox://placeId=1&linkCode=5550199"),
            ..denied.info(None)
        }
    }

    fn client(id: InstanceId, label: &str, state: InstanceState) -> InstanceView {
        InstanceView {
            id,
            label: label.into(),
            state,
            adopted: false,
            place: Some("Quiet corner".into()),
            pid: Some(4100),
            path: format!(r"{HOME}\Roblox\RobloxPlayerBeta.exe"),
            has_window: true,
            uptime: Some(Duration::from_millis(61_500)),
            memory: Some(734_003_200),
            cpu: Some(12.34),
            retry: Some(Retry { attempt: 2, of: 3 }),
        }
    }

    fn config() -> Config {
        let mut config = Config {
            recent: vec![Game {
                name: "Old hideout".into(),
                link: "roblox://placeId=9988776655&linkCode=5550199".into(),
            }],
            client: Player {
                exe: Some(PathBuf::from(format!(r"{HOME}\Custom.exe"))),
                use_protocol_handler: true,
            },
            ..Config::default()
        };
        config.put_profile(Profile {
            alias: "Secret farm".into(),
            link: Some("roblox://placeId=9988776655&linkCode=5550199".into()),
            exe: Some(PathBuf::from(format!(r"{HOME}\Farm.exe"))),
            args: "--token=ARGVALUE".into(),
            tags: vec!["hidden-tag".into()],
            notes: format!("Remember the milk {COOKIE}"),
            ..Profile::default()
        });
        config
    }

    fn loaded_report() -> String {
        let crashed = ExitInfo {
            code: Some(0xC000_0005),
            cause: ExitCause::Closed,
        };
        let snapshot = Snapshot {
            instances: vec![
                client(7, "Grandma's laptop", InstanceState::Running),
                client(8, "Secret farm 2", InstanceState::Failed(error())),
                client(9, "Roblox #3", InstanceState::Exited(crashed)),
            ],
            lock: LockStatus::Blocked(error()),
            watching: true,
            batch: vec![7, 8],
            held: 0,
        };
        let audit = Audit {
            scanned_at: Local::now(),
            scan_took: Duration::from_micros(8_460),
            launched: vec![4100],
            adopted: vec![5200],
            last_error: Some(error()),
        };
        let log = [
            line(1, Some(7), "Launched Grandma's laptop (Place 42)"),
            line(2, Some(8), "Launched Secret farm 2 from Secret farm"),
            line(3, None, "Opened roblox://placeId=1&linkCode=5550199"),
            line(4, None, "roblox-player:1+gameinfo:TICKETVALUE+x"),
            line(5, None, COOKIE),
            line(6, None, &format!(r#"Ran "{HOME}\a.exe""#)),
            line(7, Some(9), "Roblox #3 closed"),
        ];
        let player = PlayerStatus::Chosen(PathBuf::from(format!(r"{HOME}\Custom.exe")));
        report(&Facts {
            system: SystemInfo {
                elevated: true,
                features: Features {
                    simulated: false,
                    tiling: true,
                    autostart: true,
                },
            },
            processors: 16,
            config: &config(),
            player: Some(&player),
            handlers: &[
                ("roblox", Some(format!(r#""{HOME}\Bloxstrap.exe" "%1""#))),
                ("roblox-player", None),
            ],
            snapshot: &snapshot,
            audit: Some(&audit),
            log: &log,
        })
    }

    #[test]
    fn nothing_private_is_in_the_report() {
        let text = loaded_report();
        for secret in SECRETS {
            assert!(!text.contains(secret), "{secret} is in\n{text}");
        }
    }

    #[test]
    fn the_report_is_json_that_still_explains_the_problem() {
        let text = loaded_report();
        let value: Value = serde_json::from_str(&text).unwrap();
        let at = |pointer: &str| value.pointer(pointer).cloned().unwrap_or_default();

        assert_eq!(at("/version"), env!("CARGO_PKG_VERSION"));
        assert_eq!(at("/system/elevated"), true);
        assert_eq!(
            at("/player/path"),
            r"%USERPROFILE%\AppData\Local\Custom.exe"
        );
        assert_eq!(
            at("/link_handlers/0/command"),
            r#""%USERPROFILE%\AppData\Local\Bloxstrap.exe" "%1""#
        );
        assert_eq!(at("/link_handlers/1/command"), Value::Null);
        assert_eq!(at("/lock/status"), "held by something else");
        assert_eq!(at("/lock/error/code"), "ERROR_ACCESS_DENIED (5)");
        assert_eq!(at("/last_scan/took_ms"), 8.5);
        assert_eq!(at("/last_scan/adopted_pids/0"), 5200);
        assert_eq!(at("/last_error/code"), "ERROR_ACCESS_DENIED (5)");
        assert_eq!(at("/clients/0/uptime_seconds"), 61);
        assert_eq!(at("/clients/0/cpu_percent"), 12.3);
        assert_eq!(at("/clients/0/restart"), "2 of 3");
        assert_eq!(at("/clients/1/error/code"), "ERROR_ACCESS_DENIED (5)");
        assert_eq!(
            at("/clients/2/exit"),
            "Closed unexpectedly, exit code 0xC0000005"
        );
        assert_eq!(at("/settings/profiles"), 1);
        assert_eq!(at("/settings/custom_player"), true);
        assert_eq!(at("/settings/rules/stagger_ms"), 2000);
    }

    #[test]
    fn log_lines_name_clients_by_number() {
        let value: Value = serde_json::from_str(&loaded_report()).unwrap();
        let line = |n: usize| value["log"][n]["text"].clone();
        assert_eq!(line(0), "Launched client 7 (Place 42)");
        assert_eq!(line(1), "Launched client 8 from a profile");
        assert_eq!(line(6), "Roblox #3 closed");
        assert_eq!(value["log"][0]["client"], 7);
        assert_eq!(value["log"][0]["level"], "INFO");
    }

    #[test]
    fn sections_come_in_reading_order() {
        let text = loaded_report();
        let order = [
            "version",
            "created",
            "system",
            "player",
            "link_handlers",
            "lock",
            "watching",
            "last_scan",
            "clients",
            "last_error",
            "settings",
            "log",
        ];
        let places: Vec<_> = order
            .iter()
            .map(|key| text.find(&format!("\n  \"{key}\":")).expect(key))
            .collect();
        assert!(places.is_sorted(), "{places:?}");
    }

    #[test]
    fn names_are_only_swapped_as_whole_words() {
        assert_eq!(swap_words("a cat ate a", "a", "X"), "X cat ate X");
        assert_eq!(swap_words("Alt, Alts (Alt)", "Alt", "X"), "X, Alts (X)");
        assert_eq!(swap_words("ünalt alt", "alt", "X"), "ünalt X");
        assert!(is_default_label("Roblox") && is_default_label("Roblox #12"));
        assert!(!is_default_label("Roblox alt") && !is_default_label("Roblox #1 farm"));
    }

    #[test]
    fn the_file_is_named_after_the_day() {
        let name = file_name();
        let day = name
            .strip_prefix("multiroblox-diagnostics-")
            .and_then(|rest| rest.strip_suffix(".json"))
            .unwrap();
        assert!(chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok());
    }
}
