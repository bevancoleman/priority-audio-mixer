//! `pamctl`: command line client for `pamd`.
//!
//! Anything the GUI can do should be doable here, so the daemon can be driven and tested
//! without it.

use std::{fmt::Write as _, process::ExitCode};

use clap::{Parser, Subcommand};
use pam_runtime::{
    Status,
    ipc::{BUS_NAME, INTERFACE, OBJECT_PATH},
};
use zbus::{Connection, Proxy};

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
#[allow(clippy::doc_markdown)] // these doc comments are the `--help` text, so no backticks
enum Command {
    /// Show the profile, who has the microphone, and what each app is doing.
    Status {
        /// Print the raw JSON instead.
        #[arg(long)]
        json: bool,
    },
    /// Show the apps and what rule role each has.
    Apps,
    /// Switch to a profile.
    Profile {
        /// Profile id.
        name: String,
    },
    /// Stop ducking and put volumes back.
    Pause,
    /// Start ducking again.
    Resume,
    /// Print the config the daemon is running on.
    Config,
    /// Change a profile setting and save it. Takes effect at once.
    ///
    /// Settings: speech_start, speech_keep, speech_min_ms, attack_ms, hold_ms, release_ms,
    /// duck.chat, duck.game, duck.media. Levels are 0 to 1, times are milliseconds.
    Set {
        /// The setting, for example `speech_start`.
        key: String,
        /// The new value.
        value: String,
        /// The profile to change. Defaults to the one in use.
        #[arg(long)]
        profile: Option<String>,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run(Cli::parse().command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("pamctl: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command: Command) -> Result<(), String> {
    let conn = Connection::session()
        .await
        .map_err(|e| format!("no session bus: {e}"))?;
    let proxy = Proxy::new(&conn, BUS_NAME, OBJECT_PATH, INTERFACE)
        .await
        .map_err(explain)?;
    match command {
        Command::Status { json } => {
            let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
            if json {
                println!("{text}");
            } else {
                print!("{}", render(&parse(&text)?));
            }
        }
        Command::Apps => {
            let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
            print!("{}", render_apps(&parse(&text)?));
        }
        Command::Profile { name } => {
            proxy
                .call::<_, _, ()>("SetProfile", &(name.as_str(),))
                .await
                .map_err(explain)?;
            println!("profile is now {name}");
        }
        Command::Pause => {
            proxy
                .call::<_, _, ()>("SetPaused", &(true,))
                .await
                .map_err(explain)?;
            println!("ducking paused");
        }
        Command::Resume => {
            proxy
                .call::<_, _, ()>("SetPaused", &(false,))
                .await
                .map_err(explain)?;
            println!("ducking resumed");
        }
        Command::Set {
            key,
            value,
            profile,
        } => {
            let profile = if let Some(p) = profile {
                p
            } else {
                let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
                parse(&text)?.profile
            };
            proxy
                .call::<_, _, ()>(
                    "SetProfileField",
                    &(profile.as_str(), key.as_str(), value.as_str()),
                )
                .await
                .map_err(explain)?;
            println!("{profile}: {key} = {value}");
        }
        Command::Config => {
            let text: String = proxy.call("GetConfig", &()).await.map_err(explain)?;
            print!("{text}");
        }
    }
    Ok(())
}

fn parse(text: &str) -> Result<Status, String> {
    serde_json::from_str(text).map_err(|e| format!("the daemon sent something unexpected: {e}"))
}

/// A message a person can act on, for the failures that are likely.
#[allow(clippy::needless_pass_by_value)] // so it can be passed straight to `map_err`
fn explain(e: zbus::Error) -> String {
    explain_text(&e.to_string())
}

fn explain_text(text: &str) -> String {
    if text.contains("ServiceUnknown") || text.contains("was not provided") {
        "pamd is not running. Start it with `pamd`.".to_owned()
    } else if text.contains("InvalidArgs") {
        text.rsplit(": ").next().unwrap_or(text).to_owned()
    } else {
        text.to_owned()
    }
}

fn percent(gain: f32) -> String {
    format!("{:.0}%", gain * 100.0)
}

/// The text of `pamctl status`.
fn render(s: &Status) -> String {
    let mut out = format!(
        "profile      {}\nmicrophone   {}\nducking      {}\n\n",
        s.profile,
        s.talk_target,
        if s.paused { "paused" } else { "on" }
    );
    out.push_str(&render_apps(s));
    out
}

/// A table of the apps.
fn render_apps(s: &Status) -> String {
    let width = s.apps.iter().map(|a| a.id.len()).max().unwrap_or(0).max(3);
    let mut out = format!(
        "{:<width$}  {:<6}  {:<7}  STATE\n",
        "APP", "ROLE", "STREAMS"
    );
    for a in &s.apps {
        let state = if a.speaking {
            "speaking".to_owned()
        } else if a.streams == 0 {
            "not playing".to_owned()
        } else if a.gain < 0.995 {
            format!("lowered to {}", percent(a.gain))
        } else {
            "playing".to_owned()
        };
        let role = format!("{:?}", a.role).to_lowercase();
        let _ = writeln!(
            out,
            "{:<width$}  {role:<6}  {:<7}  {state}",
            a.id, a.streams
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use pam_config::Role;
    use pam_runtime::AppStatus;

    use super::*;

    fn status() -> Status {
        let app = |id: &str, role, streams, speaking, gain| AppStatus {
            id: id.into(),
            label: id.into(),
            role,
            streams,
            speaking,
            gain,
        };
        Status {
            version: Status::VERSION,
            profile: "ops".into(),
            talk_target: "discord".into(),
            paused: false,
            apps: vec![
                app("mumble", Role::Chat, 1, true, 1.0),
                app("game", Role::Game, 1, false, 0.3),
                app("music", Role::Media, 2, false, 1.0),
                app("discord", Role::Chat, 0, false, 1.0),
            ],
        }
    }

    #[test]
    fn the_status_table_says_what_each_app_is_doing() {
        let text = render(&status());
        assert!(text.contains("profile      ops"), "{text}");
        assert!(text.contains("microphone   discord"));
        assert!(text.contains("ducking      on"));
        let line = |id: &str| text.lines().find(|l| l.starts_with(id)).unwrap().to_owned();
        assert!(line("mumble").ends_with("speaking"));
        assert!(line("game").ends_with("lowered to 30%"));
        assert!(line("music").ends_with("playing"));
        assert!(line("discord").ends_with("not playing"));
    }

    #[test]
    fn a_paused_daemon_says_so() {
        let mut s = status();
        s.paused = true;
        assert!(render(&s).contains("ducking      paused"));
    }

    #[test]
    fn a_missing_daemon_gets_a_plain_message() {
        let text = "org.freedesktop.DBus.Error.ServiceUnknown: The name is not activatable";
        assert!(explain_text(text).starts_with("pamd is not running"));
    }

    #[test]
    fn a_refused_argument_shows_only_the_reason() {
        let text = "org.freedesktop.DBus.Error.InvalidArgs: no profile `nope`";
        assert_eq!(explain_text(text), "no profile `nope`");
    }
}
