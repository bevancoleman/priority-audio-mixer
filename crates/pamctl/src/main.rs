//! `pamctl`: command line client for `pamd`.
//!
//! Anything the GUI can do should be doable here, so the daemon can be driven and tested
//! without it.

use std::{fmt::Write as _, process::ExitCode};

use clap::{Parser, Subcommand};
use futures_util::StreamExt;
use pam_checks::{Finding, Fix, Severity};
use pam_runtime::{
    Detection, Status,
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
enum ProfileCommand {
    /// List the profiles. The one in use is marked.
    List,
    /// Add a profile with ordinary settings.
    Add {
        /// The name to show.
        name: String,
    },
    /// Copy a profile under a new name: same priority, duck levels and detection settings.
    Clone {
        /// Id of the profile to copy.
        source: String,
        /// The name to show for the copy.
        name: String,
    },
    /// Change the name a profile is shown with. Its id stays the same.
    Rename {
        /// Profile id.
        profile: String,
        /// The new name.
        name: String,
    },
    /// Delete a profile. Not the last one, and not one a hotkey switches to.
    Delete {
        /// Profile id.
        profile: String,
    },
}

/// What `edit-app` changes.
#[derive(Debug, clap::Args)]
struct EditAppArgs {
    /// The app's id, as `pamctl apps` shows it.
    app: String,
    /// A new name to show.
    #[arg(long)]
    label: Option<String>,
    /// A new role: chat, game or media. Refused for a chat the microphone or a hotkey uses.
    #[arg(long)]
    role: Option<String>,
    /// Recognise it by this exact program binary instead.
    #[arg(long, conflicts_with_all = ["name", "flatpak"])]
    binary: Option<String>,
    /// Recognise it by this Flatpak app id instead.
    #[arg(long)]
    flatpak: Option<String>,
    /// Recognise it by this stream name instead.
    #[arg(long)]
    name: Option<String>,
}

#[derive(Debug, clap::Args)]
struct LeaveAloneArgs {
    /// The app's id, as `pamctl apps` shows it.
    app: String,
    /// The profile (the one in use if you leave this out).
    #[arg(long)]
    profile: Option<String>,
    /// Stop leaving it alone.
    #[arg(long)]
    off: bool,
}

/// What a hotkey is and does. On `edit`, anything left out stays as it is.
#[derive(Debug, clap::Args)]
struct HotkeyFields {
    /// The name to show.
    #[arg(long)]
    label: Option<String>,
    /// The key to ask for, such as F9 or Ctrl+Shift+F10. An empty one leaves it without a key.
    #[arg(long)]
    key: Option<String>,
    /// hold (active while the key is down) or toggle (each press flips it).
    #[arg(long)]
    mode: Option<String>,
    /// talk-to, mute-all or profile.
    #[arg(long)]
    kind: Option<String>,
    /// A chat id for talk-to, a profile id for profile.
    #[arg(long)]
    target: Option<String>,
    /// For talk-to: also run the chat's own remote control (Mumble's rpc).
    #[arg(long)]
    rpc: Option<bool>,
}

#[derive(Debug, Subcommand)]
enum HotkeyCommand {
    /// Show every hotkey: its key, what it does and how it is registered.
    List,
    /// Add a hotkey.
    Add {
        /// The name to show; the id is made from it.
        name: String,
        #[command(flatten)]
        fields: HotkeyFields,
    },
    /// Change a hotkey. Anything you leave out stays as it is.
    Edit {
        /// The hotkey's id, as `pamctl hotkey list` shows it.
        id: String,
        #[command(flatten)]
        fields: HotkeyFields,
    },
    /// Remove a hotkey.
    Remove {
        /// The hotkey's id, as `pamctl hotkey list` shows it.
        id: String,
    },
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
    /// List, add, clone, rename and delete profiles.
    #[command(subcommand)]
    Profiles(ProfileCommand),
    /// Switch to a profile.
    Profile {
        /// Profile id.
        name: String,
    },
    /// Switch the whole mixer off: no ducking and no microphone switching, every volume and
    /// microphone put back. It is saved, so it stays off after a restart until `resume`.
    Pause,
    /// Switch the mixer on again.
    Resume,
    /// Print the config the daemon is running on.
    Config,
    /// Show a live level meter for each chat, with the speech thresholds drawn on it. Use it
    /// with `set` to tune detection: type, speak, and watch where each lands. Ctrl-C to stop.
    Levels,
    /// Pick the speech thresholds for you. It listens for 5 seconds while you type (and make
    /// the other noises that should not duck anything), then 5 seconds while you talk, and
    /// sets the levels between the two.
    Tune {
        /// The profile to change. Defaults to the one in use.
        #[arg(long)]
        profile: Option<String>,
        /// Apply the result without asking.
        #[arg(long, short)]
        yes: bool,
    },
    /// Add an app the daemon does not know yet, so it is ducked (or ducks) from now on.
    AddApp {
        /// The name to show.
        label: String,
        /// chat, game or media.
        role: String,
        /// The program's exact binary name, as `pamctl apps` or the GUI's "other apps" shows it.
        #[arg(long, conflicts_with_all = ["name", "flatpak"])]
        binary: Option<String>,
        /// The Flatpak app id of a sandboxed program, such as `com.mojang.Minecraft`. Better than
        /// `--binary` for those, which only say `java`.
        #[arg(long)]
        flatpak: Option<String>,
        /// The stream's name, for programs that have no binary.
        #[arg(long)]
        name: Option<String>,
    },
    /// Change an app: rename it, move it to another role, or recognise it another way.
    /// Anything you leave out stays as it is.
    EditApp(EditAppArgs),
    /// List, add, change or remove the hotkeys (the keys that talk to a chat, mute everything or
    /// switch profile).
    #[command(subcommand)]
    Hotkey(HotkeyCommand),
    /// Have a profile leave an app alone: never turn it down, and (for a chat) not mute its
    /// microphone when the talk target changes. Only the "mute all" key still mutes it.
    LeaveAlone(LeaveAloneArgs),
    /// Unmute a chat's microphone, whoever muted it (for the "muted by something else" warning).
    Unmute {
        /// The chat's id, as `pamctl apps` shows it.
        chat: String,
    },
    /// Remove an app from the config. Refused while a profile sends the microphone to it by
    /// default or a hotkey talks to it.
    RemoveApp {
        /// The app's id, as `pamctl apps` shows it.
        app: String,
    },
    /// Show the daemon's recent log: what it detected and decided. Times are UTC.
    Log {
        /// Show lines at least this serious: error, warn, info or debug.
        #[arg(long, default_value = "info")]
        level: String,
        /// Keep running and print new lines as they come.
        #[arg(long, short)]
        follow: bool,
    },
    /// Run the setup checks and say what is wrong. Exits 0 when all is well (or only notes),
    /// 1 for warnings and 2 for errors, so scripts can use it.
    Check,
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

/// Switch the mixer off or on, and say what that means.
async fn set_paused(proxy: &Proxy<'_>, paused: bool) -> Result<(), String> {
    proxy
        .call::<_, _, ()>("SetPaused", &(paused,))
        .await
        .map_err(explain)?;
    println!("{}", paused_message(paused));
    Ok(())
}

/// What `pause` and `resume` print.
const fn paused_message(paused: bool) -> &'static str {
    if paused {
        "paused: no ducking and no microphone switching, until you run `pamctl resume`"
    } else {
        "resumed"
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
        Command::Profiles(action) => return profiles(&proxy, action).await,
        Command::Profile { name } => {
            proxy
                .call::<_, _, ()>("SetProfile", &(name.as_str(),))
                .await
                .map_err(explain)?;
            println!("profile is now {name}");
        }
        Command::Pause => set_paused(&proxy, true).await?,
        Command::Resume => set_paused(&proxy, false).await?,
        Command::Levels => return levels(&proxy).await,
        Command::AddApp {
            label,
            role,
            binary,
            name,
            flatpak,
        } => return add_app(&proxy, &label, &role, [binary, name, flatpak]).await,
        Command::EditApp(args) => return edit_app(&proxy, args).await,
        Command::Hotkey(command) => return hotkey(&proxy, command).await,
        Command::LeaveAlone(args) => return leave_alone(&proxy, args).await,
        Command::Unmute { chat } => return unmute(&proxy, &chat).await,
        Command::RemoveApp { app } => return remove_app(&proxy, &app).await,
        Command::Log { level, follow } => return log(&proxy, &level, follow).await,
        Command::Tune { profile, yes } => return tune(&proxy, profile, yes).await,
        Command::Check => {
            proxy
                .call::<_, _, ()>("RunChecks", &())
                .await
                .map_err(explain)?;
            let text: String = proxy.call("GetFindings", &()).await.map_err(explain)?;
            let findings: Vec<Finding> = serde_json::from_str(&text)
                .map_err(|e| format!("the daemon sent something unexpected: {e}"))?;
            print!("{}", render_findings(&findings));
            return match pam_checks::worst(&findings) {
                Severity::Error => Err(String::from("there are errors")),
                Severity::Warn => Err(String::from("there are warnings")),
                _ => Ok(()),
            };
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

async fn unmute(proxy: &Proxy<'_>, chat: &str) -> Result<(), String> {
    let n: u32 = proxy
        .call("UnmuteMicrophone", &(chat,))
        .await
        .map_err(explain)?;
    println!("unmuted {n} microphone stream(s) of `{chat}`");
    Ok(())
}

/// A hotkey's fields as the daemon takes them; `current` fills in what is not given.
fn hotkey_form(
    fields: HotkeyFields,
    label: Option<String>,
    current: Option<&pam_runtime::HotkeyStatus>,
) -> String {
    let HotkeyFields {
        label: given,
        key,
        mode,
        kind,
        target,
        rpc,
    } = fields;
    let label = given
        .or(label)
        .or_else(|| current.map(|c| c.label.clone()))
        .unwrap_or_default();
    let trigger = key
        .or_else(|| current.map(|c| c.trigger.clone()))
        .unwrap_or_default();
    let mode = mode
        .or_else(|| current.map(|c| c.mode.clone()))
        .unwrap_or_else(|| "hold".into());
    let kind = kind
        .or_else(|| current.map(|c| c.kind.clone()))
        .unwrap_or_else(|| "talk-to".into());
    let target = target
        .or_else(|| current.map(|c| c.target.clone()))
        .unwrap_or_default();
    let rpc = rpc.or_else(|| current.map(|c| c.rpc)).unwrap_or(true);
    serde_json::json!({
        "label": label, "trigger": trigger, "mode": mode,
        "kind": kind, "target": target, "rpc": rpc,
    })
    .to_string()
}

async fn hotkey(proxy: &Proxy<'_>, command: HotkeyCommand) -> Result<(), String> {
    match command {
        HotkeyCommand::List => {
            let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
            print!("{}", render_hotkeys(&parse(&text)?));
        }
        HotkeyCommand::Add { name, fields } => {
            let form = hotkey_form(fields, Some(name), None);
            let id: String = proxy
                .call("AddHotkey", &(form.as_str(),))
                .await
                .map_err(explain)?;
            println!("added `{id}`");
        }
        HotkeyCommand::Edit { id, fields } => {
            let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
            let status = parse(&text)?;
            let Some(current) = status.hotkeys.iter().find(|h| h.id == id) else {
                return Err(format!("there is no hotkey `{id}`"));
            };
            let form = hotkey_form(fields, None, Some(current));
            proxy
                .call::<_, _, ()>("EditHotkey", &(id.as_str(), form.as_str()))
                .await
                .map_err(explain)?;
            println!("changed `{id}`");
        }
        HotkeyCommand::Remove { id } => {
            proxy
                .call::<_, _, ()>("RemoveHotkey", &(id.as_str(),))
                .await
                .map_err(explain)?;
            println!("removed `{id}`");
        }
    }
    Ok(())
}

/// The hotkeys as a table.
fn render_hotkeys(s: &Status) -> String {
    if s.hotkeys.is_empty() {
        return "no hotkeys\n".to_owned();
    }
    let mut out = format!(
        "{:<18} {:<14} {:<7} {:<16} {}\n",
        "ID", "KEY", "MODE", "DOES", "STATE"
    );
    for h in &s.hotkeys {
        let does = match h.kind.as_str() {
            "talk-to" => format!("talk to {}", h.target),
            "profile" => format!("profile {}", h.target),
            _ => "mute all".to_owned(),
        };
        let key = if h.trigger.is_empty() {
            "-"
        } else {
            h.trigger.as_str()
        };
        let state = match h.backend.as_str() {
            "portal" if !h.bound.is_empty() && !h.bound.eq_ignore_ascii_case(&h.trigger) => {
                format!("portal, bound to {}", h.bound)
            }
            other => other.to_owned(),
        };
        let seen = if h.fired { ", seen" } else { "" };
        let _ = writeln!(
            out,
            "{:<18} {key:<14} {:<7} {does:<16} {state}{seen}",
            h.id, h.mode
        );
    }
    out
}

async fn leave_alone(proxy: &Proxy<'_>, args: LeaveAloneArgs) -> Result<(), String> {
    let LeaveAloneArgs { app, profile, off } = args;
    let leave = !off;
    let app = app.as_str();
    let profile = if let Some(p) = profile {
        p
    } else {
        let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
        parse(&text)?.profile
    };
    proxy
        .call::<_, _, ()>("LeaveAlone", &(profile.as_str(), app, leave))
        .await
        .map_err(explain)?;
    let verb = if leave {
        "now leaves"
    } else {
        "no longer leaves"
    };
    println!("profile `{profile}` {verb} `{app}` alone");
    Ok(())
}

async fn remove_app(proxy: &Proxy<'_>, app: &str) -> Result<(), String> {
    proxy
        .call::<_, _, ()>("RemoveApp", &(app,))
        .await
        .map_err(explain)?;
    println!("removed `{app}`");
    Ok(())
}

async fn edit_app(proxy: &Proxy<'_>, args: EditAppArgs) -> Result<(), String> {
    let EditAppArgs {
        app,
        label,
        role,
        binary,
        flatpak,
        name,
    } = args;
    let nothing = label.is_none()
        && role.is_none()
        && binary.is_none()
        && name.is_none()
        && flatpak.is_none();
    if nothing {
        return Err(
            "nothing to change: give --label, --role, --binary, --flatpak or --name".into(),
        );
    }
    proxy
        .call::<_, _, ()>(
            "EditApp",
            &(
                app.as_str(),
                label.unwrap_or_default().as_str(),
                role.unwrap_or_default().as_str(),
                binary.unwrap_or_default().as_str(),
                name.unwrap_or_default().as_str(),
                flatpak.unwrap_or_default().as_str(),
            ),
        )
        .await
        .map_err(explain)?;
    println!("changed `{app}`");
    Ok(())
}

async fn add_app(
    proxy: &Proxy<'_>,
    label: &str,
    role: &str,
    [binary, name, flatpak]: [Option<String>; 3],
) -> Result<(), String> {
    let id: String = proxy
        .call(
            "AddApp",
            &(
                label,
                role,
                binary.unwrap_or_default().as_str(),
                name.unwrap_or_default().as_str(),
                flatpak.unwrap_or_default().as_str(),
            ),
        )
        .await
        .map_err(explain)?;
    println!("added `{id}` as {role}");
    Ok(())
}

async fn profiles(proxy: &Proxy<'_>, action: ProfileCommand) -> Result<(), String> {
    match action {
        ProfileCommand::List => {
            let text: String = proxy.call("GetConfig", &()).await.map_err(explain)?;
            let config = pam_config::Config::from_toml(&text).map_err(|e| e.to_string())?;
            print!("{}", render_profiles(&config));
        }
        ProfileCommand::Add { name } => {
            let id: String = proxy
                .call("AddProfile", &(name.as_str(),))
                .await
                .map_err(explain)?;
            println!("added `{id}`. Switch to it with `pamctl profile {id}`.");
        }
        ProfileCommand::Clone { source, name } => {
            let id: String = proxy
                .call("CloneProfile", &(source.as_str(), name.as_str()))
                .await
                .map_err(explain)?;
            println!("copied `{source}` as `{id}`. Switch to it with `pamctl profile {id}`.");
        }
        ProfileCommand::Rename { profile, name } => {
            proxy
                .call::<_, _, ()>("RenameProfile", &(profile.as_str(), name.as_str()))
                .await
                .map_err(explain)?;
            println!("`{profile}` is now shown as {name}");
        }
        ProfileCommand::Delete { profile } => {
            proxy
                .call::<_, _, ()>("DeleteProfile", &(profile.as_str(),))
                .await
                .map_err(explain)?;
            println!("deleted `{profile}`");
        }
    }
    Ok(())
}

fn render_profiles(config: &pam_config::Config) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for p in &config.profiles {
        let mark = if p.id == config.active_profile {
            "*"
        } else {
            " "
        };
        let _ = writeln!(
            out,
            "{mark} {:<16} {}   priority: {}",
            p.id,
            p.label,
            p.priority.join(" > ")
        );
    }
    out
}

/// The live meter. Renews the daemon's 30 second lease while it runs, and re-reads the
/// thresholds now and then so a `pamctl set` in another terminal shows up.
async fn levels(proxy: &Proxy<'_>) -> Result<(), String> {
    let mut signals = proxy.receive_signal("Levels").await.map_err(explain)?;
    let watch = |on: bool| async move {
        proxy
            .call::<_, _, ()>("WatchLevels", &(on,))
            .await
            .map_err(explain)
    };
    watch(true).await?;
    let mut detection = fetch_detection(proxy).await?;
    let mut last_height = 0;
    let mut renew = tokio::time::interval(std::time::Duration::from_secs(10));
    let mut refresh = tokio::time::interval(std::time::Duration::from_secs(1));
    println!("Speech starts at | and holds at : (settings of the profile in use). Ctrl-C to stop.");
    loop {
        tokio::select! {
            Some(message) = signals.next() => {
                let Ok((peaks,)) = message.body().deserialize::<(Vec<(String, f64)>,)>() else {
                    continue;
                };
                let block = render_levels(&peaks, &detection);
                if last_height > 0 {
                    print!("\x1b[{last_height}A");
                }
                for line in block.lines() {
                    println!("\x1b[2K{line}");
                }
                last_height = block.lines().count();
            }
            _ = renew.tick() => watch(true).await?,
            _ = refresh.tick() => {
                if let Ok(d) = fetch_detection(proxy).await {
                    detection = d;
                }
            }
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    watch(false).await
}

#[derive(Debug, serde::Deserialize)]
struct LogLine {
    seq: u64,
    time_ms: u64,
    level: String,
    text: String,
}

fn render_log_line(line: &LogLine) -> String {
    let seconds = line.time_ms / 1000 % 86_400;
    format!(
        "{:02}:{:02}:{:02} {:<5} {}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        line.level,
        line.text
    )
}

async fn log(proxy: &Proxy<'_>, level: &str, follow: bool) -> Result<(), String> {
    let mut signals = proxy.receive_signal("LogLines").await.map_err(explain)?;
    if follow {
        proxy
            .call::<_, _, ()>("WatchLog", &(true,))
            .await
            .map_err(explain)?;
    }
    let text: String = proxy
        .call("GetLog", &(0_u64, level))
        .await
        .map_err(explain)?;
    let lines: Vec<LogLine> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut newest = 0;
    for line in &lines {
        println!("{}", render_log_line(line));
        newest = line.seq;
    }
    if !follow {
        return Ok(());
    }
    let limit = ["error", "warn", "info", "debug"]
        .iter()
        .position(|l| *l == level.to_lowercase())
        .unwrap_or(2);
    let mut renew = tokio::time::interval(std::time::Duration::from_secs(20));
    loop {
        tokio::select! {
            _ = renew.tick() => {
                proxy.call::<_, _, ()>("WatchLog", &(true,)).await.map_err(explain)?;
            }
            Some(message) = signals.next() => {
                let Ok((text,)) = message.body().deserialize::<(String,)>() else { continue };
                let Ok(lines) = serde_json::from_str::<Vec<LogLine>>(&text) else { continue };
                let seen = newest;
                for line in lines.iter().filter(|l| l.seq > seen) {
                    newest = line.seq;
                    let rank = ["ERROR", "WARN", "INFO", "DEBUG"]
                        .iter()
                        .position(|l| *l == line.level)
                        .unwrap_or(4);
                    if rank <= limit {
                        println!("{}", render_log_line(line));
                    }
                }
            }
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

/// Seconds of each recording.
const TUNE_SECONDS: u64 = 5;

type Samples = std::collections::HashMap<String, Vec<f32>>;

/// Record each chat's level for `seconds`, starting now.
async fn record(signals: &mut zbus::proxy::SignalStream<'_>, seconds: u64) -> Samples {
    // Throw away whatever piled up while the user was reading.
    while futures_util::FutureExt::now_or_never(signals.next())
        .flatten()
        .is_some()
    {}
    let mut samples = Samples::new();
    let end = tokio::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while let Ok(Some(message)) = tokio::time::timeout_at(end, signals.next()).await {
        if let Ok((peaks,)) = message.body().deserialize::<(Vec<(String, f64)>,)>() {
            for (chat, level) in peaks {
                #[allow(clippy::cast_possible_truncation)] // a level between 0 and 1
                samples.entry(chat).or_default().push(level as f32);
            }
        }
    }
    samples
}

async fn countdown(what: &str) {
    println!("\n{what}");
    for n in (1..=3).rev() {
        print!("  starting in {n} ...\r");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    println!("  recording for {TUNE_SECONDS} seconds ...   ");
}

async fn tune(proxy: &Proxy<'_>, profile: Option<String>, yes: bool) -> Result<(), String> {
    let mut signals = proxy.receive_signal("Levels").await.map_err(explain)?;
    proxy
        .call::<_, _, ()>("WatchLevels", &(true,))
        .await
        .map_err(explain)?;
    let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
    let profile = profile.unwrap_or(parse(&text)?.profile);

    countdown(
        "1/2  Type for a while, and make any other noise that should NOT duck your audio. Do not talk.",
    )
    .await;
    let noise = record(&mut signals, TUNE_SECONDS).await;
    countdown("2/2  Now talk normally, as you would in a call.").await;
    let voice = record(&mut signals, TUNE_SECONDS).await;
    proxy
        .call::<_, _, ()>("WatchLevels", &(false,))
        .await
        .map_err(explain)?;

    let (chat, s) = pam_engine::calibrate::suggest_for_loudest(&noise, &voice)?;
    println!(
        "\nHeard on `{chat}`: noise up to {:.3}, voice around {:.3}.",
        s.noise, s.voice
    );
    println!(
        "Suggested for profile `{profile}`:  speech_start = {:.3}   speech_keep = {:.3}   speech_min_ms = {}",
        s.start, s.keep, s.min_ms
    );
    if s.tight {
        println!(
            "Your voice is only a little louder than the noise, so expect some mistakes. Moving the microphone away from the keyboard would help more than any setting."
        );
    }
    if !yes && !confirm("Apply these? [Y/n] ") {
        println!("Not applied.");
        return Ok(());
    }
    for (key, value) in [
        ("speech_start", format!("{:.3}", s.start)),
        ("speech_keep", format!("{:.3}", s.keep)),
        ("speech_min_ms", s.min_ms.to_string()),
    ] {
        proxy
            .call::<_, _, ()>("SetProfileField", &(profile.as_str(), key, value.as_str()))
            .await
            .map_err(explain)?;
    }
    println!("Saved. Check it with `pamctl levels`.");
    Ok(())
}

/// Ask a yes or no question, yes by default.
fn confirm(question: &str) -> bool {
    print!("{question}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok()
        && !matches!(answer.trim().to_lowercase().as_str(), "n" | "no")
}

async fn fetch_detection(proxy: &Proxy<'_>) -> Result<Detection, String> {
    let text: String = proxy.call("GetState", &()).await.map_err(explain)?;
    Ok(parse(&text)?.detection)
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

const fn mark(s: Severity) -> &'static str {
    match s {
        Severity::Ok => "ok   ",
        Severity::Info => "info ",
        Severity::Warn => "WARN ",
        Severity::Error => "ERROR",
    }
}

/// The text of `pamctl check`: problems first, what to do under each, then what is fine.
fn render_findings(findings: &[Finding]) -> String {
    let mut sorted: Vec<&Finding> = findings.iter().collect();
    sorted.sort_by_key(|f| std::cmp::Reverse(f.severity));
    let mut out = String::new();
    for f in sorted {
        let _ = writeln!(out, "{} {:<3} {}", mark(f.severity), f.id, f.title);
        if f.severity > Severity::Ok {
            let _ = writeln!(out, "          {}", f.cause);
            match &f.fix {
                Some(Fix::StartUnits(units)) => {
                    let _ = writeln!(
                        out,
                        "          fix: systemctl --user start {}",
                        units.join(" ")
                    );
                }
                Some(Fix::Instructions(text)) => {
                    let _ = writeln!(out, "          fix: {text}");
                }
                Some(Fix::RestoreNow) => {
                    let _ = writeln!(out, "          fix: pamctl pause, then pamctl resume");
                }
                Some(Fix::Unmute(chat)) => {
                    let _ = writeln!(out, "          fix: pamctl unmute {chat}");
                }
                Some(Fix::Open(_)) | None => {}
            }
        }
    }
    let _ = writeln!(
        out,
        "\n{}",
        match pam_checks::worst(findings) {
            Severity::Ok | Severity::Info => "Nothing needs fixing.",
            Severity::Warn => "Some things may not work.",
            Severity::Error => "Something is not working.",
        }
    );
    out
}

/// How wide the meter is, and what level its right edge is. Voices sit well under 0.5.
const METER_WIDTH: u32 = 40;
const METER_MAX: f64 = 0.5;

/// One chat's meter: `#` up to the level, `|` at the start threshold and `:` at the keep one.
fn meter(level: f64, detection: &Detection) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to the width
    let cell = |x: f64| {
        ((x / METER_MAX) * f64::from(METER_WIDTH))
            .round()
            .clamp(0.0, f64::from(METER_WIDTH)) as u32
    };
    let filled = cell(level);
    let start = cell(f64::from(detection.start)).min(METER_WIDTH - 1);
    let keep = cell(f64::from(detection.keep)).min(METER_WIDTH - 1);
    (0..METER_WIDTH)
        .map(|i| match (i == start, i == keep, i < filled) {
            (true, _, _) => '|',
            (_, true, _) => ':',
            (_, _, true) => '#',
            _ => '.',
        })
        .collect()
}

/// The text of one frame of `pamctl levels`.
fn render_levels(peaks: &[(String, f64)], detection: &Detection) -> String {
    let width = peaks.iter().map(|(id, _)| id.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (id, level) in peaks {
        let note = if *level >= f64::from(detection.start) {
            "  over start"
        } else if *level >= f64::from(detection.keep) {
            "  over hold"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "{id:<width$}  [{}] {level:.3}{note}",
            meter(*level, detection)
        );
    }
    out
}

fn percent(gain: f32) -> String {
    format!("{:.0}%", gain * 100.0)
}

/// The text of `pamctl status`.
fn render(s: &Status) -> String {
    let mut out = format!(
        "profile      {}\nmicrophone   {}\nmixer        {}\n\n",
        s.profile,
        microphone(s),
        if s.paused {
            "paused (no ducking, no microphone switching)"
        } else {
            "on"
        }
    );
    out.push_str(&render_apps(s));
    out
}

/// Where the microphone goes: the chats that really have it open, and why that is not the target
/// when it is not.
fn microphone(s: &Status) -> String {
    // Paused, nothing is switched: whoever has a microphone open hears you.
    if s.paused {
        return if s.hearing.is_empty() {
            "nobody has an open microphone".to_owned()
        } else {
            format!("{} (paused)", s.hearing.join(" and "))
        };
    }
    if s.hearing.len() == 1 && s.hearing[0] == s.talk_target {
        return s.talk_target.clone();
    }
    let why = s.apps.iter().find(|a| a.id == s.talk_target).map(|a| {
        if !a.mic.is_empty() {
            "its microphone is muted"
        } else if a.running {
            "open, but not in a voice channel"
        } else {
            "not running"
        }
    });
    let target = why.map_or_else(String::new, |w| format!(" ({}: {w})", s.talk_target));
    if s.hearing.is_empty() {
        format!("nobody{target}")
    } else {
        format!("{}{target}", s.hearing.join(" and "))
    }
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
            if a.running {
                "running, no audio yet"
            } else {
                "not running"
            }
            .to_owned()
        } else if a.gain < 0.995 {
            format!("lowered to {}", percent(a.gain))
        } else if a.role == pam_config::Role::Chat {
            // A chat has a stream while you are in its channel, talking or not.
            "connected".to_owned()
        } else {
            "streaming audio".to_owned()
        };
        let role = format!("{:?}", a.role).to_lowercase();
        let note = if s.leave_alone.contains(&a.id) {
            " (left alone)"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "{:<width$}  {role:<6}  {:<7}  {state}{note}",
            a.id, a.streams
        );
    }
    if !s.others.is_empty() {
        out.push_str("\nMaking sound, but matching no app (add one with `pamctl add-app`):\n");
        for o in &s.others {
            let how = match (o.match_by.as_str(), &o.flatpak, &o.binary, &o.name) {
                ("flatpak", Some(app), _, _) => format!("--flatpak {app}"),
                ("name", _, _, Some(name)) => format!("--name \"{name}\""),
                (_, _, Some(binary), _) => format!("--binary {binary}"),
                _ => String::new(),
            };
            let _ = writeln!(out, "  {:<24} {} stream(s)   {how}", o.label, o.streams);
            if let (Some(role), Some(reason)) = (&o.suggested_role, &o.reason) {
                let _ = writeln!(out, "      looks like a {role} ({reason})");
            }
        }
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
            volume: None,
            own_volume: None,
            icon: None,
            running: streams > 0,
            match_by: String::new(),
            match_value: String::new(),
            mic: String::new(),
        };
        Status {
            ducking: pam_runtime::Ducking::default(),
            cues: pam_runtime::Cues::default(),
            ignored: Vec::new(),
            leave_alone: Vec::new(),
            hotkeys: Vec::new(),
            version: Status::VERSION,
            profile: "ops".into(),
            talk_target: "discord".into(),
            default_target: "discord".into(),
            hearing: vec!["discord".into()],
            paused: false,
            profiles: vec![],
            priority: vec!["mumble".into(), "discord".into()],
            others: vec![],
            detection: Detection {
                start: 0.12,
                keep: 0.06,
                min_ms: 250,
                hold_ms: 500,
            },
            apps: vec![
                app("mumble", Role::Chat, 1, true, 1.0),
                app("game", Role::Game, 1, false, 0.3),
                app("music", Role::Media, 2, false, 1.0),
                app("discord", Role::Chat, 0, false, 1.0),
            ],
        }
    }

    fn hotkey(id: &str, trigger: &str, kind: &str, backend: &str) -> pam_runtime::HotkeyStatus {
        pam_runtime::HotkeyStatus {
            id: id.into(),
            label: id.into(),
            trigger: trigger.into(),
            mode: "hold".into(),
            kind: kind.into(),
            target: "mumble".into(),
            active: false,
            rpc: true,
            backend: backend.into(),
            bound: String::new(),
            fired: false,
        }
    }

    #[test]
    fn the_hotkey_table_says_what_each_key_does_and_how_it_is_registered() {
        let mut s = status();
        assert_eq!(render_hotkeys(&s), "no hotkeys\n");
        let mut moved = hotkey("talk", "F9", "talk-to", "portal");
        moved.bound = "F10".into();
        moved.fired = true;
        s.hotkeys = vec![
            moved,
            hotkey("quiet", "", "mute-all", "unbound"),
            hotkey("night", "F5", "profile", "evdev"),
            hotkey("same", "F6", "talk-to", "portal"),
        ];
        let text = render_hotkeys(&s);
        assert!(text.contains("talk to mumble"), "{text}");
        assert!(text.contains("mute all"), "{text}");
        assert!(text.contains("profile mumble"), "{text}");
        assert!(text.contains("portal, bound to F10, seen"), "{text}");
        let quiet = text.lines().find(|l| l.starts_with("quiet")).unwrap();
        assert!(
            quiet.contains(" - "),
            "an unbound key shows a dash: {quiet}"
        );
        let same = text.lines().find(|l| l.starts_with("same")).unwrap();
        assert!(!same.contains("bound to"), "{same}");
    }

    #[test]
    fn a_hotkey_form_takes_what_was_given_then_what_it_had_then_a_default() {
        let none = || HotkeyFields {
            label: None,
            key: None,
            mode: None,
            kind: None,
            target: None,
            rpc: None,
        };
        let blank: serde_json::Value =
            serde_json::from_str(&hotkey_form(none(), Some("Named".into()), None)).unwrap();
        assert_eq!(blank["label"], "Named");
        assert_eq!(blank["mode"], "hold");
        assert_eq!(blank["kind"], "talk-to");
        assert_eq!(blank["rpc"], true);
        let current = hotkey("talk", "F9", "profile", "evdev");
        let kept: serde_json::Value =
            serde_json::from_str(&hotkey_form(none(), None, Some(&current))).unwrap();
        assert_eq!(kept["trigger"], "F9");
        assert_eq!(kept["kind"], "profile");
        assert_eq!(kept["target"], "mumble");
        let changed: serde_json::Value = serde_json::from_str(&hotkey_form(
            HotkeyFields {
                label: Some("New".into()),
                key: Some("F1".into()),
                mode: Some("toggle".into()),
                rpc: Some(false),
                ..none()
            },
            None,
            Some(&current),
        ))
        .unwrap();
        assert_eq!(changed["label"], "New");
        assert_eq!(changed["trigger"], "F1");
        assert_eq!(changed["mode"], "toggle");
        assert_eq!(changed["rpc"], false);
    }

    #[test]
    fn a_log_line_shows_the_time_of_day_in_utc() {
        let line = LogLine {
            seq: 1,
            // 1970-01-02 03:04:05 UTC.
            time_ms: (86_400 + 3 * 3600 + 4 * 60 + 5) * 1000,
            level: "WARN".into(),
            text: "something".into(),
        };
        assert_eq!(render_log_line(&line), "03:04:05 WARN  something");
    }

    #[test]
    fn errors_from_the_daemon_are_turned_into_plain_advice() {
        assert_eq!(
            explain_text("org.freedesktop.DBus.Error.ServiceUnknown: nobody"),
            "pamd is not running. Start it with `pamd`."
        );
        assert_eq!(
            explain_text("org.freedesktop.DBus.Error.InvalidArgs: no profile `x`"),
            "no profile `x`"
        );
        assert_eq!(explain_text("something else"), "something else");
    }

    #[test]
    fn the_check_report_puts_problems_first_and_says_how_to_fix_each() {
        let finding = |id: &str, severity, fix| Finding {
            id: id.into(),
            severity,
            title: format!("title {id}"),
            cause: format!("cause {id}"),
            fix,
            subject: None,
        };
        let findings = vec![
            finding("S1", Severity::Ok, None),
            finding(
                "S2",
                Severity::Error,
                Some(Fix::StartUnits(vec!["a".into(), "b".into()])),
            ),
            finding(
                "S3",
                Severity::Warn,
                Some(Fix::Instructions("do this".into())),
            ),
            finding("S4", Severity::Warn, Some(Fix::RestoreNow)),
            finding("S5", Severity::Warn, Some(Fix::Unmute("mumble".into()))),
            finding("S6", Severity::Info, Some(Fix::Open("sound".into()))),
        ];
        let text = render_findings(&findings);
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("{needle} in {text}"))
        };
        assert!(at("S2") < at("S3") && at("S3") < at("S1"), "{text}");
        assert!(text.contains("fix: systemctl --user start a b"), "{text}");
        assert!(text.contains("fix: do this"), "{text}");
        assert!(
            text.contains("fix: pamctl pause, then pamctl resume"),
            "{text}"
        );
        assert!(text.contains("fix: pamctl unmute mumble"), "{text}");
        assert!(text.contains("Something is not working."), "{text}");
        assert!(
            !text.contains("cause S1"),
            "what is fine is not explained: {text}"
        );
        assert!(render_findings(&findings[..1]).contains("Nothing needs fixing."));
        assert!(render_findings(&findings[2..3]).contains("Some things may not work."));
    }

    #[test]
    fn the_level_meter_draws_the_level_and_both_thresholds() {
        let detection = Detection {
            start: 0.2,
            keep: 0.1,
            min_ms: 300,
            hold_ms: 800,
        };
        let quiet = meter(0.0, &detection);
        assert_eq!(quiet.chars().count(), METER_WIDTH as usize);
        assert_eq!(quiet.matches('|').count(), 1);
        assert_eq!(quiet.matches(':').count(), 1);
        assert_eq!(quiet.matches('#').count(), 0);
        let loud = meter(0.4, &detection);
        assert!(loud.matches('#').count() > 20, "{loud}");
        // Off the end of the scale is clamped, not a panic.
        assert_eq!(meter(9.0, &detection).chars().count(), METER_WIDTH as usize);
        assert_eq!(meter(-1.0, &detection).matches('#').count(), 0);
    }

    #[test]
    fn the_levels_frame_says_when_a_chat_is_over_a_threshold() {
        let detection = Detection {
            start: 0.2,
            keep: 0.1,
            min_ms: 300,
            hold_ms: 800,
        };
        let text = render_levels(
            &[
                ("mumble".into(), 0.3),
                ("discord".into(), 0.15),
                ("x".into(), 0.0),
            ],
            &detection,
        );
        let line = |id: &str| text.lines().find(|l| l.starts_with(id)).unwrap().to_owned();
        assert!(line("mumble").ends_with("over start"), "{text}");
        assert!(line("discord").ends_with("over hold"), "{text}");
        assert!(line("x").ends_with("0.000"), "{text}");
        assert_eq!(render_levels(&[], &detection), "");
    }

    #[test]
    fn a_gain_is_shown_as_a_whole_percent() {
        assert_eq!(percent(0.35), "35%");
        assert_eq!(percent(1.0), "100%");
    }

    #[test]
    fn the_microphone_line_says_where_the_sound_really_goes_and_why_it_is_not_the_target() {
        let mut s = status();
        // discord is the target and has its microphone open.
        assert_eq!(microphone(&s), "discord");
        // discord is not running, so mumble, the only one capturing, hears you.
        s.hearing = vec!["mumble".into()];
        assert_eq!(microphone(&s), "mumble (discord: not running)");
        // discord is open but has not joined a voice channel, so it has no microphone stream.
        let discord = |s: &mut Status| {
            s.apps
                .iter_mut()
                .find(|a| a.id == "discord")
                .unwrap()
                .running = true;
        };
        discord(&mut s);
        assert_eq!(
            microphone(&s),
            "mumble (discord: open, but not in a voice channel)"
        );
        // discord is in a call but its microphone is muted by something else.
        s.apps.iter_mut().find(|a| a.id == "discord").unwrap().mic = "muted-other".into();
        assert_eq!(microphone(&s), "mumble (discord: its microphone is muted)");
        s.hearing.clear();
        assert!(microphone(&s).starts_with("nobody"));
    }

    #[test]
    fn the_status_table_says_what_each_app_is_doing() {
        let text = render(&status());
        assert!(text.contains("profile      ops"), "{text}");
        assert!(text.contains("microphone   discord"));
        assert!(text.contains("mixer        on"));
        let line = |id: &str| text.lines().find(|l| l.starts_with(id)).unwrap().to_owned();
        assert!(line("mumble").ends_with("speaking"));
        assert!(line("game").ends_with("lowered to 30%"));
        assert!(line("music").ends_with("streaming audio"));
        assert!(line("discord").ends_with("not running"));
    }

    #[test]
    fn an_app_that_is_running_without_audio_and_unclaimed_streams_are_shown() {
        let mut s = status();
        s.apps
            .iter_mut()
            .find(|a| a.id == "discord")
            .unwrap()
            .running = true;
        s.others.push(pam_runtime::OtherStream {
            key: "starcitizen.exe".into(),
            label: "StarCitizen.exe".into(),
            binary: Some("StarCitizen.exe".into()),
            name: None,
            flatpak: None,
            role: None,
            match_by: "binary".into(),
            icon: None,
            streams: 2,
            pids: vec![],
            suggested_role: Some("game".into()),
            reason: Some("launched by Steam".into()),
        });
        let text = render_apps(&s);
        let line = |id: &str| text.lines().find(|l| l.starts_with(id)).unwrap().to_owned();
        assert!(line("discord").ends_with("running, no audio yet"), "{text}");
        assert!(text.contains("pamctl add-app"), "{text}");
        assert!(
            text.contains("2 stream(s)   --binary StarCitizen.exe"),
            "{text}"
        );
        assert!(
            text.contains("looks like a game (launched by Steam)"),
            "{text}"
        );
        assert!(
            !render_apps(&status()).contains("add-app"),
            "nothing unclaimed, nothing said"
        );
    }

    #[test]
    fn the_meter_fills_to_the_level_and_marks_the_thresholds() {
        let d = status().detection;
        let quiet = meter(0.0, &d);
        assert_eq!(quiet.chars().count(), METER_WIDTH as usize);
        assert_eq!(quiet.matches('#').count(), 0);
        assert_eq!(quiet.matches('|').count(), 1);
        assert_eq!(quiet.matches(':').count(), 1);
        assert!(quiet.find(':') < quiet.find('|'), "keep is left of start");

        let loud = meter(0.5, &d);
        assert!(loud.ends_with('#'), "{loud}");
        let voice = meter(0.19, &d);
        let past_start = voice
            .chars()
            .skip(voice.find('|').unwrap() + 1)
            .any(|c| c == '#');
        assert!(
            past_start,
            "a 0.19 voice is drawn past the start mark: {voice}"
        );
    }

    #[test]
    fn a_frame_says_whether_each_chat_is_over_the_thresholds() {
        let d = status().detection;
        let text = render_levels(
            &[
                ("mumble".into(), 0.19),
                ("discord".into(), 0.07),
                ("other".into(), 0.0),
            ],
            &d,
        );
        let line = |id: &str| text.lines().find(|l| l.starts_with(id)).unwrap().to_owned();
        assert!(line("mumble").ends_with("0.190  over start"), "{text}");
        assert!(line("discord").ends_with("0.070  over hold"));
        assert!(line("other").ends_with("0.000"));
    }

    fn finding(id: &str, severity: Severity, title: &str, fix: Option<Fix>) -> Finding {
        Finding {
            id: id.into(),
            severity,
            title: title.into(),
            cause: format!("because of {id}"),
            fix,
            subject: None,
        }
    }

    #[test]
    fn the_check_report_puts_problems_first_with_the_fix_under_each() {
        let text = render_findings(&[
            finding("S2", Severity::Ok, "WirePlumber is running", None),
            finding(
                "S1",
                Severity::Error,
                "Cannot reach the audio server",
                Some(Fix::StartUnits(vec![
                    "pipewire".into(),
                    "wireplumber".into(),
                ])),
            ),
            finding("S14", Severity::Info, "EasyEffects is also running", None),
        ]);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("ERROR S1"), "{text}");
        assert!(lines[1].contains("because of S1"));
        assert!(lines[2].contains("systemctl --user start pipewire wireplumber"));
        assert!(lines[3].starts_with("info  S14"));
        assert!(text.contains("ok    S2"));
        assert!(text.trim_end().ends_with("Something is not working."));
    }

    #[test]
    fn the_check_report_for_a_healthy_system_says_so() {
        let text = render_findings(&[finding("S1", Severity::Ok, "Audio server found", None)]);
        assert!(text.trim_end().ends_with("Nothing needs fixing."), "{text}");
        assert!(!text.contains("because of"), "no cause for what is fine");
    }

    fn recording(chat: &str, levels: &[f32]) -> Samples {
        Samples::from([(chat.to_owned(), levels.to_vec())])
    }

    #[test]
    fn tuning_uses_the_chat_that_heard_the_voice() {
        let mut voice = recording("mumble", &[0.0, 0.2, 0.3, 0.25, 0.28]);
        voice.insert("discord".into(), vec![0.0; 5]);
        let mut noise = recording("mumble", &[0.0, 0.05, 0.09, 0.04, 0.0]);
        noise.insert("discord".into(), vec![0.0; 5]);
        let (chat, s) = pam_engine::calibrate::suggest_for_loudest(&noise, &voice).unwrap();
        assert_eq!(chat, "mumble");
        assert!(s.start > 0.09 && s.start < 0.25, "{s:?}");
    }

    #[test]
    fn tuning_says_so_when_nothing_was_heard_or_nothing_separates() {
        let nothing = Samples::new();
        assert!(
            pam_engine::calibrate::suggest_for_loudest(&nothing, &nothing)
                .unwrap_err()
                .contains("no levels arrived")
        );

        let same = recording("mumble", &[0.1, 0.2, 0.2, 0.2]);
        let err = pam_engine::calibrate::suggest_for_loudest(&same, &same).unwrap_err();
        assert!(err.contains("Move the microphone"), "{err}");
    }

    #[test]
    fn the_profile_list_marks_the_one_in_use() {
        let config = pam_config::Config::from_toml(pam_config::DEFAULT_TOML).unwrap();
        let text = render_profiles(&config);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("* ops"), "{text}");
        assert!(lines[1].starts_with("  casual"), "{text}");
        assert!(lines[0].contains("mumble > discord"), "{text}");
    }

    #[test]
    fn a_log_line_shows_the_time_the_level_and_the_sentence() {
        let line = LogLine {
            seq: 1,
            // 2026-12-20 22:09:19 UTC
            time_ms: 1_797_804_559_262,
            level: "INFO".into(),
            text: "`mumble` started speaking (level 0.214)".into(),
        };
        assert_eq!(
            render_log_line(&line),
            "22:09:19 INFO  `mumble` started speaking (level 0.214)"
        );
    }

    #[test]
    fn pause_says_how_to_undo_it_and_resume_is_short() {
        assert!(paused_message(true).contains("pamctl resume"));
        assert!(paused_message(true).contains("microphone"));
        assert_eq!(paused_message(false), "resumed");
    }

    #[test]
    fn a_paused_daemon_says_so() {
        let mut s = status();
        s.paused = true;
        let text = render(&s);
        assert!(text.contains("mixer        paused"), "{text}");
    }

    #[test]
    fn while_paused_everyone_with_an_open_microphone_is_said_to_hear_you() {
        let mut s = status();
        s.paused = true;
        s.hearing = vec!["discord".into(), "mumble".into()];
        assert!(microphone(&s).starts_with("discord and mumble (paused)"));
        s.hearing.clear();
        assert_eq!(microphone(&s), "nobody has an open microphone");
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
