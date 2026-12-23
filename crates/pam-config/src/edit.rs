//! Change one setting in the text of a config file and keep everything else as the user wrote
//! it: comments, order, spacing. The daemon uses this so a setting changed from `pamctl` or the
//! GUI is saved without rewriting the user's file.

use toml_edit::{DocumentMut, Item, Value, value};

use crate::Config;

/// The settings that can be changed this way, per profile.
pub const PROFILE_KEYS: &[&str] = &[
    "speech_start",
    "speech_keep",
    "speech_min_ms",
    "attack_ms",
    "hold_ms",
    "release_ms",
    "duck.chat",
    "duck.game",
    "duck.media",
];

/// Why a change was refused. The file is untouched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The text is not TOML.
    #[error("the config is not valid TOML: {0}")]
    NotToml(String),
    /// No profile has this id.
    #[error("no profile `{0}`")]
    NoProfile(String),
    /// Not one of [`PROFILE_KEYS`].
    #[error("`{0}` is not a setting you can change")]
    UnknownKey(String),
    /// The value is not a number of the right kind.
    #[error("`{value}` is not a valid value for `{key}`")]
    BadValue {
        /// The setting.
        key: String,
        /// What was given.
        value: String,
    },
    /// A profile needs a name.
    #[error("a profile needs a name")]
    NoName,
    /// The only profile cannot be deleted.
    #[error("the only profile cannot be deleted")]
    LastProfile,
    /// Something still uses it.
    #[error("it is still in use: {0}. Change or remove those first")]
    InUse(String),
    /// No app has this id.
    #[error("no app `{0}`")]
    NoApp(String),
    /// No hotkey has this id.
    #[error("no hotkey `{0}`")]
    NoHotkey(String),
    /// The role is not `chat`, `game` or `media`.
    #[error("`{0}` is not a role: use chat, game or media")]
    BadRole(String),
    /// An app needs a binary or a name to be recognised by.
    #[error("an app needs a program name or a stream name to be recognised by")]
    NoMatch,
    /// The change would make the config invalid, for example a keep level above the start
    /// level.
    #[error("that would make the config invalid: {0}")]
    Invalid(String),
}

fn is_count(key: &str) -> bool {
    key.ends_with("_ms")
}

fn number(key: &str, text: &str) -> Result<Item, EditError> {
    let bad = || EditError::BadValue {
        key: key.to_owned(),
        value: text.to_owned(),
    };
    if is_count(key) {
        let n: u32 = text.trim().parse().map_err(|_| bad())?;
        Ok(value(i64::from(n)))
    } else {
        let x: f64 = text.trim().parse().map_err(|_| bad())?;
        if !x.is_finite() {
            return Err(bad());
        }
        Ok(value(x))
    }
}

/// Set `key` of profile `profile` to `new` in `text`, returning the new text.
///
/// The result is parsed and validated before it is returned, so a change that would break the
/// config is refused here and the caller never writes a file the daemon would then reject.
///
/// # Errors
/// See [`EditError`].
pub fn set_profile_field(
    text: &str,
    profile: &str,
    key: &str,
    new: &str,
) -> Result<String, EditError> {
    if !PROFILE_KEYS.contains(&key) {
        return Err(EditError::UnknownKey(key.to_owned()));
    }
    let item = number(key, new)?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| EditError::NotToml(e.to_string()))?;
    let table = doc
        .get_mut("profiles")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|profiles| {
            profiles
                .iter_mut()
                .find(|t| t.get("id").and_then(Item::as_str) == Some(profile))
        })
        .ok_or_else(|| EditError::NoProfile(profile.to_owned()))?;
    if let Some(level) = key.strip_prefix("duck.") {
        let Some(duck) = table.get_mut("duck") else {
            return Err(EditError::Invalid(
                "the profile has no `duck` settings".into(),
            ));
        };
        let new_value = item
            .into_value()
            .map_err(|_| EditError::Invalid("not a value".into()))?;
        match duck {
            Item::Value(Value::InlineTable(t)) => {
                t.insert(level, new_value);
            }
            Item::Table(t) => {
                t.insert(level, Item::Value(new_value));
            }
            _ => return Err(EditError::Invalid("`duck` is not a table".into())),
        }
    } else {
        table.insert(key, item);
    }
    check(doc.to_string())
}

fn profile_table<'a>(
    doc: &'a mut DocumentMut,
    profile: &str,
) -> Result<&'a mut toml_edit::Table, EditError> {
    profiles(doc)?
        .iter_mut()
        .find(|t| t.get("id").and_then(Item::as_str) == Some(profile))
        .ok_or_else(|| EditError::NoProfile(profile.to_owned()))
}

/// Replace `key` in `table` with `new`, keeping the spacing and trailing comment of the value
/// it replaces.
fn replace_value(table: &mut toml_edit::Table, key: &str, new: Item) {
    let decor = table
        .get(key)
        .and_then(Item::as_value)
        .map(|v| v.decor().clone());
    // Assign into the existing slot, so the key keeps the comment written above it.
    if let Some(slot) = table.get_mut(key) {
        *slot = new;
    } else {
        table.insert(key, new);
    }
    if let (Some(decor), Some(value)) = (decor, table.get_mut(key).and_then(Item::as_value_mut)) {
        *value.decor_mut() = decor;
    }
}

/// Add a program to the ignored list, or take it off. Doing either twice changes nothing.
///
/// # Errors
/// The key is empty, or the text is not a valid config.
pub fn set_ignored(text: &str, key: &str, ignore: bool) -> Result<String, EditError> {
    let key = key.trim().to_lowercase();
    if key.is_empty() {
        return Err(EditError::BadValue {
            key: "ignored".into(),
            value: String::new(),
        });
    }
    let mut doc = parse(text)?;
    let mut list: Vec<String> = doc
        .get("ignored")
        .and_then(Item::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    list.retain(|k| k != &key);
    if ignore {
        list.push(key);
    }
    let array: toml_edit::Array = list.iter().map(String::as_str).collect();
    replace_value(doc.as_table_mut(), "ignored", value(array));
    check(doc.to_string())
}

/// What a hotkey is and does, for adding or changing one.
#[derive(Debug, Clone, Copy)]
pub struct HotkeyChange<'a> {
    /// Display name.
    pub label: &'a str,
    /// `hold` or `toggle`.
    pub mode: &'a str,
    /// The preferred key, such as `F9` or `Ctrl+Shift+F10`. Empty leaves it unbound.
    pub trigger: &'a str,
    /// `talk-to`, `mute-all` or `profile`.
    pub kind: &'a str,
    /// A chat id for `talk-to`, a profile id for `profile`, ignored for `mute-all`.
    pub target: &'a str,
    /// For `talk-to`: also run the chat's own remote control (Mumble's `rpc`).
    pub rpc: bool,
}

fn hotkey_action(change: &HotkeyChange<'_>) -> Result<Item, EditError> {
    let mut action = toml_edit::InlineTable::new();
    action.insert("kind", change.kind.into());
    match change.kind {
        "talk-to" => {
            action.insert("chat", change.target.into());
            action.insert("rpc", change.rpc.into());
        }
        "profile" => {
            action.insert("profile", change.target.into());
        }
        "mute-all" => {}
        other => {
            return Err(EditError::BadValue {
                key: "kind".into(),
                value: other.to_owned(),
            });
        }
    }
    Ok(value(action))
}

fn fill_hotkey(table: &mut toml_edit::Table, change: &HotkeyChange<'_>) -> Result<(), EditError> {
    if !["hold", "toggle"].contains(&change.mode) {
        return Err(EditError::BadValue {
            key: "mode".into(),
            value: change.mode.to_owned(),
        });
    }
    let action = hotkey_action(change)?;
    replace_value(table, "label", value(blank_label(change.label)?));
    replace_value(table, "mode", value(change.mode));
    replace_value(table, "trigger", value(change.trigger.trim()));
    replace_value(table, "action", action);
    Ok(())
}

/// Change a hotkey: its name, hold or toggle, key and what it does.
///
/// # Errors
/// [`EditError::NoHotkey`] if there is none with this id, [`EditError::BadValue`] for a mode or
/// kind that does not exist, or [`EditError::Invalid`] if the result is not a valid config (for
/// example it talks to an app that is not there).
pub fn edit_hotkey(text: &str, id: &str, change: &HotkeyChange<'_>) -> Result<String, EditError> {
    let mut doc = parse(text)?;
    let table = doc
        .get_mut("hotkeys")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|all| {
            all.iter_mut()
                .find(|t| t.get("id").and_then(Item::as_str) == Some(id))
        })
        .ok_or_else(|| EditError::NoHotkey(id.to_owned()))?;
    fill_hotkey(table, change)?;
    check(doc.to_string())
}

/// Add a hotkey. Returns the new text and the new hotkey's id.
///
/// # Errors
/// As for [`edit_hotkey`], and [`EditError::NoName`] for an empty name.
pub fn add_hotkey(text: &str, change: &HotkeyChange<'_>) -> Result<(String, String), EditError> {
    let mut doc = parse(text)?;
    let taken = |doc: &DocumentMut, id: &str| {
        doc.get("hotkeys")
            .and_then(Item::as_array_of_tables)
            .is_some_and(|all| {
                all.iter()
                    .any(|t| t.get("id").and_then(Item::as_str) == Some(id))
            })
    };
    let base = slug(blank_label(change.label)?);
    let mut id = base.clone();
    let mut n = 2;
    while taken(&doc, &id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    let mut table = toml_edit::Table::new();
    table.insert("id", value(id.as_str()));
    fill_hotkey(&mut table, change)?;
    if doc.get("hotkeys").is_none() {
        doc["hotkeys"] = Item::ArrayOfTables(toml_edit::ArrayOfTables::new());
    }
    doc["hotkeys"]
        .as_array_of_tables_mut()
        .ok_or_else(|| EditError::Invalid("`hotkeys` is not a list of tables".into()))?
        .push(table);
    Ok((check(doc.to_string())?, id))
}

/// Remove a hotkey.
///
/// # Errors
/// [`EditError::NoHotkey`] if there is none with this id.
pub fn delete_hotkey(text: &str, id: &str) -> Result<String, EditError> {
    let mut doc = parse(text)?;
    let all = doc
        .get_mut("hotkeys")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| EditError::NoHotkey(id.to_owned()))?;
    let at = all
        .iter()
        .position(|t| t.get("id").and_then(Item::as_str) == Some(id))
        .ok_or_else(|| EditError::NoHotkey(id.to_owned()))?;
    all.remove(at);
    check(doc.to_string())
}

/// Change a setting of the microphone cue: `enabled` (`true` or `false`) or `volume` (above 0,
/// at most 1). The `[cues]` table is added if the file has none.
///
/// # Errors
/// The key is not one of those, the value is not of the right kind, or the result would not be
/// a valid config.
pub fn set_cues(text: &str, key: &str, new: &str) -> Result<String, EditError> {
    let item = match key {
        "enabled" | "osd" => new.parse::<bool>().ok().map(value),
        "volume" => new.parse::<f64>().ok().filter(|v| v.is_finite()).map(value),
        _ => return Err(EditError::UnknownKey(key.to_owned())),
    };
    let Some(item) = item else {
        return Err(EditError::BadValue {
            key: key.to_owned(),
            value: new.to_owned(),
        });
    };
    let mut doc = parse(text)?;
    if !doc.contains_table("cues") {
        doc["cues"] = toml_edit::table();
    }
    let Some(table) = doc["cues"].as_table_mut() else {
        return Err(EditError::NotToml("`cues` is not a table".into()));
    };
    replace_value(table, key, item);
    check(doc.to_string())
}

/// Put the chats of `profile` in this order, highest priority first. Every chat must appear
/// exactly once, which validation checks.
///
/// # Errors
/// [`EditError::NoProfile`], or [`EditError::Invalid`] if the list is not exactly the chats.
pub fn set_priority(text: &str, profile: &str, order: &[String]) -> Result<String, EditError> {
    let mut doc = parse(text)?;
    replace_value(
        profile_table(&mut doc, profile)?,
        "priority",
        value(
            order
                .iter()
                .map(String::as_str)
                .collect::<toml_edit::Array>(),
        ),
    );
    check(doc.to_string())
}

/// Have `profile` leave `app` alone (never turn it down), or stop doing so.
///
/// # Errors
/// [`EditError::NoProfile`], or [`EditError::Invalid`] if `app` is not an app.
pub fn set_leave_alone(
    text: &str,
    profile: &str,
    app: &str,
    leave: bool,
) -> Result<String, EditError> {
    let mut doc = parse(text)?;
    let table = profile_table(&mut doc, profile)?;
    let mut list: Vec<String> = table
        .get("leave_alone")
        .and_then(Item::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    list.retain(|a| a != app);
    if leave {
        list.push(app.to_owned());
    }
    let array: toml_edit::Array = list.iter().map(String::as_str).collect();
    if table.contains_key("leave_alone") {
        replace_value(table, "leave_alone", value(array));
    } else if !list.is_empty() {
        table.insert("leave_alone", value(array));
    }
    check(doc.to_string())
}

/// Make `chat` the default talk target of `profile`.
///
/// # Errors
/// [`EditError::NoProfile`], or [`EditError::Invalid`] if `chat` is not a chat app.
pub fn set_default_target(text: &str, profile: &str, chat: &str) -> Result<String, EditError> {
    let mut doc = parse(text)?;
    replace_value(
        profile_table(&mut doc, profile)?,
        "default_target",
        value(chat),
    );
    check(doc.to_string())
}

/// Make `profile` the active one in `text`.
///
/// # Errors
/// [`EditError::NoProfile`] if there is no such profile, or as for [`set_profile_field`].
pub fn set_active_profile(text: &str, profile: &str) -> Result<String, EditError> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| EditError::NotToml(e.to_string()))?;
    doc["active_profile"] = value(profile);
    check(doc.to_string()).map_err(|e| match e {
        EditError::Invalid(_) => EditError::NoProfile(profile.to_owned()),
        other => other,
    })
}

/// Switch the mixer off or on in `text`. Saved, so it is still off after a restart.
///
/// # Errors
/// As for [`set_profile_field`].
pub fn set_paused(text: &str, paused: bool) -> Result<String, EditError> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| EditError::NotToml(e.to_string()))?;
    if paused {
        doc["paused"] = value(true);
    } else {
        // Off is the default, so the file does not carry it.
        doc.remove("paused");
    }
    check(doc.to_string())
}

fn parse(text: &str) -> Result<DocumentMut, EditError> {
    text.parse()
        .map_err(|e: toml_edit::TomlError| EditError::NotToml(e.to_string()))
}

fn profiles(doc: &mut DocumentMut) -> Result<&mut toml_edit::ArrayOfTables, EditError> {
    doc.get_mut("profiles")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| EditError::Invalid("the config has no profiles".into()))
}

/// `Night raid #2` becomes `night-raid-2`.
fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "profile".into()
    } else {
        out.into()
    }
}

/// An id based on `label` that no profile has yet.
fn free_id(profiles: &toml_edit::ArrayOfTables, label: &str) -> String {
    let taken = |id: &str| {
        profiles
            .iter()
            .any(|t| t.get("id").and_then(Item::as_str) == Some(id))
    };
    let base = slug(label);
    let mut id = base.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// An app id based on `label` that no app has yet.
fn free_app_id(doc: &DocumentMut, label: &str) -> String {
    let taken = |id: &str| {
        doc.get("apps")
            .and_then(Item::as_array_of_tables)
            .is_some_and(|apps| {
                apps.iter()
                    .any(|t| t.get("id").and_then(Item::as_str) == Some(id))
            })
    };
    let base = slug(label);
    let mut id = base.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// What still depends on the chat `id`: profiles that send the microphone to it by default and
/// hotkeys that talk to it, each as a phrase.
fn who_uses(doc: &mut DocumentMut, id: &str) -> Result<Vec<String>, EditError> {
    let mut users: Vec<String> = Vec::new();
    for profile in profiles(doc)?.iter() {
        if profile.get("default_target").and_then(Item::as_str) == Some(id) {
            let name = profile
                .get("label")
                .and_then(Item::as_str)
                .unwrap_or("a profile");
            users.push(format!("{name} sends the microphone to it by default"));
        }
    }
    if let Some(keys) = doc.get("hotkeys").and_then(Item::as_array_of_tables) {
        for key in keys {
            let chat = key
                .get("action")
                .and_then(|a| a.get("chat"))
                .and_then(Item::as_str);
            if chat == Some(id) {
                let name = key
                    .get("label")
                    .and_then(Item::as_str)
                    .unwrap_or("a hotkey");
                users.push(format!("the hotkey \"{name}\" talks to it"));
            }
        }
    }
    Ok(users)
}

/// Remove the app `id`. A chat also leaves every profile's priority list.
///
/// # Errors
/// [`EditError::NoApp`] if there is no such app, [`EditError::InUse`] if a profile sends the
/// microphone to it by default or a hotkey talks to it, or as for [`set_profile_field`].
pub fn delete_app(text: &str, id: &str) -> Result<String, EditError> {
    let mut doc = parse(text)?;
    let users = who_uses(&mut doc, id)?;
    let apps = doc
        .get_mut("apps")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| EditError::NoApp(id.to_owned()))?;
    let at = apps
        .iter()
        .position(|a| a.get("id").and_then(Item::as_str) == Some(id))
        .ok_or_else(|| EditError::NoApp(id.to_owned()))?;
    if !users.is_empty() {
        return Err(EditError::InUse(users.join("; ")));
    }
    apps.remove(at);
    for profile in profiles(&mut doc)?.iter_mut() {
        for list in ["priority", "leave_alone"] {
            if let Some(order) = profile.get_mut(list).and_then(Item::as_array_mut) {
                order.retain(|v| v.as_str() != Some(id));
            }
        }
    }
    check(doc.to_string())
}

/// Keep `icon` with the app `id`, unless it already has one. Returns `None` when there is
/// nothing to change.
///
/// # Errors
/// As for [`set_profile_field`].
pub fn set_app_icon(text: &str, id: &str, icon: &str) -> Result<Option<String>, EditError> {
    let mut doc = parse(text)?;
    let Some(app) = doc
        .get_mut("apps")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|apps| {
            apps.iter_mut()
                .find(|a| a.get("id").and_then(Item::as_str) == Some(id))
        })
    else {
        return Ok(None);
    };
    if app.get("icon").is_some() || icon.is_empty() {
        return Ok(None);
    }
    app.insert("icon", value(icon));
    check(doc.to_string()).map(Some)
}

/// The text if there is any.
fn present(v: Option<&str>) -> Option<&str> {
    v.filter(|s| !s.is_empty())
}

/// How a new app is recognised: by the Flatpak app id of a sandboxed program, else by the
/// exact program binary, else by the stream name. Empty text counts as absent.
#[derive(Debug, Clone, Copy, Default)]
pub struct Recognise<'a> {
    /// `pipewire.access.portal.app_id`, such as `com.mojang.Minecraft`.
    pub flatpak: Option<&'a str>,
    /// `application.process.binary`.
    pub binary: Option<&'a str>,
    /// `application.name`.
    pub name: Option<&'a str>,
    /// An icon to keep with the app, such as a Steam game's, which is only known while it runs.
    pub icon: Option<&'a str>,
}

/// Add an app named `label` with `role`, recognised exactly as `by` says. A chat also gets the
/// last place in every profile's priority list. Returns the new text and the new app's id.
///
/// # Errors
/// [`EditError::NoName`], [`EditError::BadRole`], [`EditError::NoMatch`], or as for
/// [`set_profile_field`].
pub fn add_app(
    text: &str,
    label: &str,
    role: &str,
    by: &Recognise<'_>,
) -> Result<(String, String), EditError> {
    let label = blank_label(label)?;
    if !["chat", "game", "media"].contains(&role) {
        return Err(EditError::BadRole(role.to_owned()));
    }
    let (kind, wanted) = if let Some(f) = present(by.flatpak) {
        ("flatpak", f)
    } else if let Some(b) = present(by.binary) {
        ("binary", b)
    } else if let Some(n) = present(by.name) {
        ("name", n)
    } else {
        return Err(EditError::NoMatch);
    };
    let mut doc = parse(text)?;
    let id = free_app_id(&doc, label);
    let mut table = toml_edit::Table::new();
    table.insert("id", value(id.as_str()));
    table.insert("label", value(label));
    table.insert("role", value(role));
    if let Some(icon) = present(by.icon) {
        table.insert("icon", value(icon));
    }
    let mut entry = toml_edit::InlineTable::new();
    entry.insert(kind, format!("^{}$", regex::escape(wanted)).into());
    let mut entries = toml_edit::Array::new();
    entries.push(entry);
    table.insert("match", value(entries));
    if doc.get("apps").is_none() {
        doc["apps"] = Item::ArrayOfTables(toml_edit::ArrayOfTables::new());
    }
    doc["apps"]
        .as_array_of_tables_mut()
        .ok_or_else(|| EditError::Invalid("`apps` is not a list of tables".into()))?
        .push(table);
    if role == "chat" {
        for profile in profiles(&mut doc)?.iter_mut() {
            if let Some(order) = profile.get_mut("priority").and_then(Item::as_array_mut) {
                order.push(id.as_str());
            }
        }
    }
    Ok((check(doc.to_string())?, id))
}

/// What to change about an existing app. A field left `None` stays as it is.
#[derive(Debug, Clone, Copy, Default)]
pub struct AppChange<'a> {
    /// A new display name.
    pub label: Option<&'a str>,
    /// A new role: `chat`, `game` or `media`.
    pub role: Option<&'a str>,
    /// Recognise the app this way instead, replacing every match rule it has. At least one of
    /// the three must be non-empty. The icon is not touched.
    pub by: Option<Recognise<'a>>,
}

/// Change the app `id`: rename it, move it to another role, or recognise it differently. Making
/// it a chat gives it the last place in every profile's priority list; making a chat into
/// something else takes it out of them, unless a profile or hotkey still talks to it.
///
/// # Errors
/// [`EditError::NoApp`], [`EditError::NoName`], [`EditError::BadRole`], [`EditError::NoMatch`],
/// [`EditError::InUse`], or as for [`set_profile_field`].
pub fn edit_app(text: &str, id: &str, change: &AppChange<'_>) -> Result<String, EditError> {
    let label = change.label.map(blank_label).transpose()?;
    if let Some(role) = change.role
        && !["chat", "game", "media"].contains(&role)
    {
        return Err(EditError::BadRole(role.to_owned()));
    }
    let rule = change
        .by
        .as_ref()
        .map(|by| {
            if let Some(f) = present(by.flatpak) {
                Ok(("flatpak", f))
            } else if let Some(b) = present(by.binary) {
                Ok(("binary", b))
            } else if let Some(n) = present(by.name) {
                Ok(("name", n))
            } else {
                Err(EditError::NoMatch)
            }
        })
        .transpose()?;
    let mut doc = parse(text)?;
    let old_role = doc
        .get("apps")
        .and_then(Item::as_array_of_tables)
        .and_then(|apps| {
            apps.iter()
                .find(|a| a.get("id").and_then(Item::as_str) == Some(id))
        })
        .ok_or_else(|| EditError::NoApp(id.to_owned()))?
        .get("role")
        .and_then(Item::as_str)
        .unwrap_or_default()
        .to_owned();
    let new_role = change.role.unwrap_or(&old_role).to_owned();
    if old_role == "chat" && new_role != "chat" {
        let users = who_uses(&mut doc, id)?;
        if !users.is_empty() {
            return Err(EditError::InUse(users.join("; ")));
        }
    }
    let app = doc
        .get_mut("apps")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|apps| {
            apps.iter_mut()
                .find(|a| a.get("id").and_then(Item::as_str) == Some(id))
        })
        .ok_or_else(|| EditError::NoApp(id.to_owned()))?;
    if let Some(label) = label {
        replace_value(app, "label", value(label));
    }
    if new_role != old_role {
        replace_value(app, "role", value(new_role.as_str()));
    }
    if let Some((kind, wanted)) = rule {
        let mut entry = toml_edit::InlineTable::new();
        entry.insert(kind, format!("^{}$", regex::escape(wanted)).into());
        let mut entries = toml_edit::Array::new();
        entries.push(entry);
        replace_value(app, "match", value(entries));
    }
    if new_role != old_role {
        for profile in profiles(&mut doc)?.iter_mut() {
            if let Some(order) = profile.get_mut("priority").and_then(Item::as_array_mut) {
                order.retain(|v| v.as_str() != Some(id));
                if new_role == "chat" {
                    order.push(id);
                }
            }
        }
    }
    check(doc.to_string())
}

fn blank_label(label: &str) -> Result<&str, EditError> {
    let label = label.trim();
    if label.is_empty() {
        Err(EditError::NoName)
    } else {
        Ok(label)
    }
}

/// Add a profile named `label` with ordinary settings: the chats in the order the config lists
/// them, the first as the default target, and the default duck levels. Returns the new text and
/// the new profile's id.
///
/// # Errors
/// [`EditError::NoName`] for an empty name, or as for [`set_profile_field`].
pub fn add_profile(text: &str, label: &str) -> Result<(String, String), EditError> {
    let label = blank_label(label)?;
    let mut doc = parse(text)?;
    let chats: Vec<String> = doc
        .get("apps")
        .and_then(Item::as_array_of_tables)
        .map(|apps| {
            apps.iter()
                .filter(|a| a.get("role").and_then(Item::as_str) == Some("chat"))
                .filter_map(|a| a.get("id").and_then(Item::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let list = profiles(&mut doc)?;
    let id = free_id(list, label);
    let mut table = toml_edit::Table::new();
    table.insert("id", value(id.as_str()));
    table.insert("label", value(label));
    if let Some(first) = chats.first() {
        table.insert("default_target", value(first.as_str()));
    }
    table.insert(
        "priority",
        value(
            chats
                .iter()
                .map(String::as_str)
                .collect::<toml_edit::Array>(),
        ),
    );
    let mut duck = toml_edit::InlineTable::new();
    duck.insert("chat", 0.5.into());
    duck.insert("game", 0.5.into());
    duck.insert("media", 0.35.into());
    table.insert("duck", value(duck));
    list.push(table);
    Ok((check(doc.to_string())?, id))
}

/// Copy profile `source` as a new profile named `label`, with the same priority, duck levels
/// and detection settings. Returns the new text and the new profile's id.
///
/// # Errors
/// [`EditError::NoProfile`] if `source` does not exist, [`EditError::NoName`] for an empty
/// name, or as for [`set_profile_field`].
pub fn clone_profile(text: &str, source: &str, label: &str) -> Result<(String, String), EditError> {
    let label = blank_label(label)?;
    let mut doc = parse(text)?;
    let list = profiles(&mut doc)?;
    let original = list
        .iter()
        .find(|t| t.get("id").and_then(Item::as_str) == Some(source))
        .ok_or_else(|| EditError::NoProfile(source.to_owned()))?;
    // A fresh table, so the copy goes after the last profile and not beside the original.
    let mut copy = toml_edit::Table::new();
    for (key, item) in original {
        copy.insert(key, item.clone());
    }
    let id = free_id(list, label);
    copy.insert("id", value(id.as_str()));
    copy.insert("label", value(label));
    list.push(copy);
    Ok((check(doc.to_string())?, id))
}

/// Change the display name of `profile`. Its id, which hotkeys and the saved choice refer to,
/// stays the same.
///
/// # Errors
/// [`EditError::NoProfile`], [`EditError::NoName`], or as for [`set_profile_field`].
pub fn rename_profile(text: &str, profile: &str, label: &str) -> Result<String, EditError> {
    let label = blank_label(label)?;
    let mut doc = parse(text)?;
    let table = profiles(&mut doc)?
        .iter_mut()
        .find(|t| t.get("id").and_then(Item::as_str) == Some(profile))
        .ok_or_else(|| EditError::NoProfile(profile.to_owned()))?;
    table.insert("label", value(label));
    check(doc.to_string())
}

/// Delete `profile`. If it was the active one, the first remaining profile becomes active.
/// Refused for the last profile, and while a hotkey still switches to it.
///
/// # Errors
/// [`EditError::NoProfile`], [`EditError::LastProfile`], [`EditError::InUse`], or as for
/// [`set_profile_field`].
pub fn delete_profile(text: &str, profile: &str) -> Result<String, EditError> {
    let mut doc = parse(text)?;
    let users: Vec<String> = doc
        .get("hotkeys")
        .and_then(Item::as_array_of_tables)
        .map(|keys| {
            keys.iter()
                .filter(|k| {
                    k.get("action")
                        .and_then(|a| a.get("profile"))
                        .and_then(Item::as_str)
                        == Some(profile)
                })
                .filter_map(|k| k.get("label").and_then(Item::as_str))
                .map(|name| format!("the hotkey \"{name}\" switches to it"))
                .collect()
        })
        .unwrap_or_default();
    let list = profiles(&mut doc)?;
    let ids: Vec<String> = list
        .iter()
        .filter_map(|t| t.get("id").and_then(Item::as_str).map(str::to_owned))
        .collect();
    let at = ids
        .iter()
        .position(|id| id == profile)
        .ok_or_else(|| EditError::NoProfile(profile.to_owned()))?;
    if ids.len() == 1 {
        return Err(EditError::LastProfile);
    }
    if !users.is_empty() {
        return Err(EditError::InUse(users.join(", ")));
    }
    list.remove(at);
    if doc.get("active_profile").and_then(Item::as_str) == Some(profile) {
        let next = ids
            .iter()
            .find(|id| *id != profile)
            .cloned()
            .unwrap_or_default();
        doc["active_profile"] = value(next);
    }
    check(doc.to_string())
}

fn check(text: String) -> Result<String, EditError> {
    let config = Config::from_toml(&text).map_err(|e| EditError::Invalid(e.to_string()))?;
    let problems = config.validate();
    if problems.is_empty() {
        Ok(text)
    } else {
        Err(EditError::Invalid(
            problems
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DEFAULT_TOML;

    #[test]
    fn a_duck_level_is_changed_in_place_and_a_profile_without_ducks_is_refused() {
        let out = set_profile_field(DEFAULT_TOML, "ops", "duck.media", "0.1");
        // Whatever the value type is, the profile still parses and the level moved.
        let out = out.unwrap();
        assert!((profile(&Config::from_toml(&out).unwrap(), "ops").duck.media - 0.1).abs() < 1e-6);
        let none = DEFAULT_TOML.replacen("duck = {", "ducks_gone = {", 1);
        assert!(matches!(
            set_profile_field(&none, "ops", "duck.media", "0.1"),
            Err(EditError::Invalid(_))
        ));
    }

    #[test]
    fn adding_an_app_needs_some_way_to_recognise_it() {
        let none = Recognise {
            flatpak: None,
            binary: None,
            name: None,
            icon: None,
        };
        assert!(matches!(
            add_app(DEFAULT_TOML, "Thing", "chat", &none),
            Err(EditError::NoMatch)
        ));
        assert!(matches!(
            add_app(
                DEFAULT_TOML,
                "Thing",
                "boss",
                &Recognise {
                    binary: Some("x"),
                    ..none
                }
            ),
            Err(EditError::BadRole(_))
        ));
        let by_name = Recognise {
            name: Some("thing-stream"),
            ..none
        };
        let (text, id) = add_app(DEFAULT_TOML, "Thing", "media", &by_name).unwrap();
        assert!(text.contains(r"name = '^thing\-stream$'"));
        let (_, second) = add_app(&text, "Thing", "media", &by_name).unwrap();
        assert_ne!(id, second, "the same label gets a different id");
    }

    #[test]
    fn the_last_profile_cannot_be_deleted_and_an_unknown_one_is_named() {
        let mut text = DEFAULT_TOML.to_owned();
        let ids: Vec<String> = Config::from_toml(&text)
            .unwrap()
            .profiles
            .iter()
            .map(|p| p.id.clone())
            .collect();
        assert!(matches!(
            delete_profile(&text, "no-such"),
            Err(EditError::NoProfile(_))
        ));
        let mut last = None;
        for id in &ids {
            match delete_profile(&text, id) {
                Ok(next) => text = next,
                Err(e) => last = Some(e),
            }
        }
        assert!(
            last.is_some(),
            "something stops the profiles being deleted one by one: {last:?}"
        );
    }

    #[test]
    fn cues_that_are_not_a_table_are_refused_rather_than_overwritten() {
        let broken = DEFAULT_TOML
            .lines()
            .filter(|l| {
                !l.starts_with("[cues]") && !l.starts_with("enabled") && !l.starts_with("volume")
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\ncues = 3\n";
        assert!(set_cues(&broken, "volume", "0.5").is_err());
    }

    fn profile<'a>(c: &'a Config, id: &str) -> &'a crate::ProfileConfig {
        c.profiles.iter().find(|p| p.id == id).unwrap()
    }

    fn talk(label: &str, trigger: &str) -> HotkeyChange<'static> {
        // Leaked only in tests, to get `'static` strings cheaply.
        let leak = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
        HotkeyChange {
            label: leak(label),
            mode: "hold",
            trigger: leak(trigger),
            kind: "talk-to",
            target: "discord",
            rpc: false,
        }
    }

    #[test]
    fn leaving_an_app_alone_is_saved_per_profile_and_undone_cleanly() {
        let on = set_leave_alone(DEFAULT_TOML, "casual", "music", true).unwrap();
        let c = Config::from_toml(&on).unwrap();
        assert_eq!(profile(&c, "casual").leave_alone, ["music"]);
        assert_eq!(profile(&c, "ops").leave_alone, Vec::<String>::new());
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(on.contains(line.trim()), "comment lost: {line}");
        }
        // Twice is the same as once, and off puts it back as it was.
        let twice = set_leave_alone(&on, "casual", "music", true).unwrap();
        assert_eq!(twice, on);
        let off = set_leave_alone(&on, "casual", "music", false).unwrap();
        let c = Config::from_toml(&off).unwrap();
        assert_eq!(profile(&c, "casual").leave_alone, Vec::<String>::new());
    }

    #[test]
    fn leaving_alone_an_app_that_is_not_there_or_in_a_profile_that_is_not_there_is_refused() {
        assert!(matches!(
            set_leave_alone(DEFAULT_TOML, "casual", "nope", true),
            Err(EditError::Invalid(_))
        ));
        assert!(matches!(
            set_leave_alone(DEFAULT_TOML, "nope", "music", true),
            Err(EditError::NoProfile(_))
        ));
    }

    #[test]
    fn removing_an_app_takes_it_out_of_every_leave_alone_list() {
        let on = set_leave_alone(DEFAULT_TOML, "casual", "music", true).unwrap();
        let on = set_leave_alone(&on, "ops", "music", true).unwrap();
        let gone = delete_app(&on, "music").unwrap();
        let c = Config::from_toml(&gone).unwrap();
        assert!(c.profiles.iter().all(|p| p.leave_alone.is_empty()));
        assert_eq!(c.validate(), vec![]);
    }

    #[test]
    fn a_hotkey_is_edited_in_place_keeping_every_comment() {
        let change = HotkeyChange {
            mode: "toggle",
            ..talk("Talk to Discord", "Ctrl+F9")
        };
        let out = edit_hotkey(DEFAULT_TOML, "talk-mumble", &change).unwrap();
        let c = Config::from_toml(&out).unwrap();
        let h = c.hotkeys.iter().find(|h| h.id == "talk-mumble").unwrap();
        assert_eq!(h.label, "Talk to Discord");
        assert_eq!(h.trigger, "Ctrl+F9");
        assert_eq!(h.mode, crate::HotkeyMode::Toggle);
        assert!(
            matches!(&h.action, crate::Action::TalkTo { chat, rpc: false } if chat == "discord")
        );
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
        // The others are as they were.
        assert_eq!(
            c.hotkeys.iter().find(|h| h.id == "whisper-mumble"),
            Config::from_toml(DEFAULT_TOML)
                .unwrap()
                .hotkeys
                .iter()
                .find(|h| h.id == "whisper-mumble")
        );
    }

    #[test]
    fn a_hotkey_can_be_changed_to_a_profile_or_mute_all_and_nonsense_is_refused() {
        let to_profile = HotkeyChange {
            kind: "profile",
            target: "casual",
            ..talk("Casual", "F8")
        };
        let out = edit_hotkey(DEFAULT_TOML, "talk-mumble", &to_profile).unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert!(
            matches!(&c.hotkeys[0].action, crate::Action::Profile { profile } if profile == "casual")
        );
        let mute = HotkeyChange {
            kind: "mute-all",
            ..talk("Mute", "F7")
        };
        assert!(edit_hotkey(DEFAULT_TOML, "talk-mumble", &mute).is_ok());

        assert!(matches!(
            edit_hotkey(DEFAULT_TOML, "nope", &talk("x", "F9")),
            Err(EditError::NoHotkey(_))
        ));
        assert!(matches!(
            edit_hotkey(
                DEFAULT_TOML,
                "talk-mumble",
                &HotkeyChange {
                    mode: "sometimes",
                    ..talk("x", "F9")
                }
            ),
            Err(EditError::BadValue { .. })
        ));
        assert!(matches!(
            edit_hotkey(
                DEFAULT_TOML,
                "talk-mumble",
                &HotkeyChange {
                    kind: "dance",
                    ..talk("x", "F9")
                }
            ),
            Err(EditError::BadValue { .. })
        ));
        assert!(matches!(
            edit_hotkey(
                DEFAULT_TOML,
                "talk-mumble",
                &HotkeyChange {
                    target: "ghost",
                    ..talk("x", "F9")
                }
            ),
            Err(EditError::Invalid(_))
        ));
        assert!(matches!(
            edit_hotkey(DEFAULT_TOML, "talk-mumble", &talk("  ", "F9")),
            Err(EditError::NoName)
        ));
    }

    #[test]
    fn hotkeys_are_added_with_a_free_id_and_deleted() {
        let (out, id) = add_hotkey(DEFAULT_TOML, &talk("Talk to Discord", "F6")).unwrap();
        assert_eq!(id, "talk-to-discord");
        let (out, again) = add_hotkey(&out, &talk("Talk to Discord", "F5")).unwrap();
        assert_eq!(again, "talk-to-discord-2");
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(c.hotkeys.len(), 5);

        let out = delete_hotkey(&out, "talk-to-discord").unwrap();
        assert_eq!(Config::from_toml(&out).unwrap().hotkeys.len(), 4);
        assert!(matches!(
            delete_hotkey(&out, "talk-to-discord"),
            Err(EditError::NoHotkey(_))
        ));
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
    }

    #[test]
    fn ignoring_a_program_is_remembered_once_and_can_be_undone() {
        let out = set_ignored(DEFAULT_TOML, "Speech-Dispatcher", true).unwrap();
        let out = set_ignored(&out, "speech-dispatcher", true).unwrap();
        let out = set_ignored(&out, "steam", true).unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(c.ignored, ["speech-dispatcher", "steam"]);
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
        let back = set_ignored(&out, "speech-dispatcher", false).unwrap();
        assert_eq!(Config::from_toml(&back).unwrap().ignored, ["steam"]);
        assert!(set_ignored(DEFAULT_TOML, "  ", true).is_err());
        // A file with no `ignored` line gets one.
        let bare = DEFAULT_TOML.replace("ignored = []\n", "");
        assert!(!bare.contains("ignored ="));
        let c = Config::from_toml(&set_ignored(&bare, "steam", true).unwrap()).unwrap();
        assert_eq!(c.ignored, ["steam"]);
    }

    #[test]
    fn cue_settings_change_keep_comments_and_are_validated() {
        let out = set_cues(DEFAULT_TOML, "volume", "0.5").unwrap();
        let out = set_cues(&out, "enabled", "false").unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert!(!c.cues.enabled);
        assert!((c.cues.volume - 0.5).abs() < f32::EPSILON);
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
        // A file with no [cues] gets one.
        let bare = DEFAULT_TOML.replace("[cues]\nenabled = true\nvolume = 0.3\nosd = true\n", "");
        assert!(!bare.contains("[cues]"));
        let c = Config::from_toml(&set_cues(&bare, "enabled", "false").unwrap()).unwrap();
        assert!(!c.cues.enabled);
        let c = Config::from_toml(&set_cues(DEFAULT_TOML, "osd", "false").unwrap()).unwrap();
        assert!(!c.cues.osd && c.cues.enabled, "the message alone");
        assert!(matches!(
            set_cues(DEFAULT_TOML, "osd", "maybe"),
            Err(EditError::BadValue { .. })
        ));
        assert!(matches!(
            set_cues(DEFAULT_TOML, "volume", "0"),
            Err(EditError::Invalid(_))
        ));
        assert!(matches!(
            set_cues(DEFAULT_TOML, "volume", "loud"),
            Err(EditError::BadValue { .. })
        ));
        assert!(matches!(
            set_cues(DEFAULT_TOML, "pitch", "1"),
            Err(EditError::UnknownKey(_))
        ));
    }

    #[test]
    fn a_number_changes_and_every_comment_survives() {
        let out = set_profile_field(DEFAULT_TOML, "ops", "speech_start", "0.2").unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert!((profile(&c, "ops").speech_start - 0.2).abs() < f32::EPSILON);
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
        assert!(
            (profile(&c, "casual").speech_start - 0.12).abs() < f32::EPSILON,
            "other profiles are untouched"
        );
    }

    #[test]
    fn counts_and_duck_levels_are_set_too() {
        let out = set_profile_field(DEFAULT_TOML, "ops", "speech_min_ms", "400").unwrap();
        let out = set_profile_field(&out, "ops", "duck.media", "0.15").unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(profile(&c, "ops").speech_min_ms, 400);
        assert!((profile(&c, "ops").duck.media - 0.15).abs() < f32::EPSILON);
        assert!((profile(&c, "ops").duck.chat - 0.75).abs() < f32::EPSILON);
    }

    #[test]
    fn refused_changes_say_why() {
        let set = |p: &str, k: &str, v: &str| set_profile_field(DEFAULT_TOML, p, k, v).unwrap_err();
        assert_eq!(
            set("nope", "speech_start", "0.1"),
            EditError::NoProfile("nope".into())
        );
        assert!(matches!(
            set("ops", "colour", "1"),
            EditError::UnknownKey(_)
        ));
        assert!(matches!(
            set("ops", "speech_start", "loud"),
            EditError::BadValue { .. }
        ));
        assert!(matches!(
            set("ops", "speech_min_ms", "-5"),
            EditError::BadValue { .. }
        ));
        assert!(matches!(
            set("ops", "speech_min_ms", "0"),
            EditError::Invalid(_)
        ));
        assert!(
            matches!(set("ops", "duck.media", "0"), EditError::Invalid(_)),
            "never mutes"
        );
        assert!(
            matches!(set("ops", "speech_keep", "0.9"), EditError::Invalid(_)),
            "keep above start"
        );
        assert!(matches!(
            set("ops", "speech_start", "nan"),
            EditError::BadValue { .. }
        ));
    }

    #[test]
    fn paused_is_saved_and_cleared_again() {
        let on = set_paused(DEFAULT_TOML, true).unwrap();
        assert!(Config::from_toml(&on).unwrap().paused);
        let off = set_paused(&on, false).unwrap();
        assert!(!Config::from_toml(&off).unwrap().paused);
        assert!(
            !off.contains("paused"),
            "off is the default, so it is not written"
        );
    }

    #[test]
    fn the_active_profile_changes_and_a_missing_one_is_refused() {
        let out = set_active_profile(DEFAULT_TOML, "casual").unwrap();
        assert_eq!(Config::from_toml(&out).unwrap().active_profile, "casual");
        assert_eq!(
            set_active_profile(DEFAULT_TOML, "nope").unwrap_err(),
            EditError::NoProfile("nope".into())
        );
    }

    fn ids(c: &Config) -> Vec<&str> {
        c.profiles.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn a_new_profile_has_the_chats_in_config_order_and_keeps_every_comment() {
        let (out, id) = add_profile(DEFAULT_TOML, "Night raid #2").unwrap();
        assert_eq!(id, "night-raid-2");
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(ids(&c), ["ops", "casual", "night-raid-2"]);
        let p = profile(&c, "night-raid-2");
        assert_eq!(p.label, "Night raid #2");
        assert_eq!(p.priority.len(), 2);
        assert_eq!(p.default_target, p.priority[0]);
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
    }

    #[test]
    fn a_clone_copies_the_settings_and_gets_its_own_id() {
        let tuned = set_profile_field(DEFAULT_TOML, "ops", "speech_start", "0.2").unwrap();
        let (out, id) = clone_profile(&tuned, "ops", "Command and control").unwrap();
        assert_eq!(
            id, "command-and-control",
            "an id comes from the name, not the source"
        );
        let (out, again) = clone_profile(&out, "ops", "Command and control").unwrap();
        assert_eq!(again, "command-and-control-2");
        let c = Config::from_toml(&out).unwrap();
        let (a, b) = (profile(&c, "ops"), profile(&c, &id));
        assert_eq!(b.priority, a.priority);
        assert!((b.speech_start - 0.2).abs() < 1e-9);
        assert_eq!(b.duck, a.duck);
        assert_eq!(profile(&c, &id).label, "Command and control");
    }

    #[test]
    fn cloning_or_adding_needs_a_real_name_and_an_existing_source() {
        assert_eq!(
            add_profile(DEFAULT_TOML, "  ").unwrap_err(),
            EditError::NoName
        );
        assert_eq!(
            clone_profile(DEFAULT_TOML, "ops", "").unwrap_err(),
            EditError::NoName
        );
        assert_eq!(
            clone_profile(DEFAULT_TOML, "nope", "x").unwrap_err(),
            EditError::NoProfile("nope".into())
        );
    }

    #[test]
    fn renaming_changes_the_label_and_not_the_id() {
        let out = rename_profile(DEFAULT_TOML, "casual", "Chill").unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(profile(&c, "casual").label, "Chill");
        assert_eq!(ids(&c), ["ops", "casual"]);
        assert_eq!(
            rename_profile(DEFAULT_TOML, "nope", "x").unwrap_err(),
            EditError::NoProfile("nope".into())
        );
    }

    #[test]
    fn deleting_the_active_profile_activates_another() {
        // `casual` has a hotkey, so remove that first by deleting a profile nothing uses.
        let (with_extra, id) = add_profile(DEFAULT_TOML, "Extra").unwrap();
        let active = set_active_profile(&with_extra, &id).unwrap();
        let out = delete_profile(&active, &id).unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(ids(&c), ["ops", "casual"]);
        assert_eq!(c.active_profile, "ops");
    }

    #[test]
    fn a_profile_a_hotkey_switches_to_is_not_deleted() {
        let err = delete_profile(DEFAULT_TOML, "casual").unwrap_err();
        assert!(
            matches!(&err, EditError::InUse(keys) if keys.contains("Casual mode")),
            "{err}"
        );
    }

    #[test]
    fn the_last_profile_and_unknown_profiles_are_not_deleted() {
        let one = delete_profile(&delete_profile_ignoring_hotkeys(), "casual");
        assert_eq!(one.unwrap_err(), EditError::LastProfile);
        assert_eq!(
            delete_profile(DEFAULT_TOML, "nope").unwrap_err(),
            EditError::NoProfile("nope".into())
        );
    }

    /// The default config with the hotkey that switches profile removed, and `ops` deleted.
    fn delete_profile_ignoring_hotkeys() -> String {
        let mut doc: DocumentMut = DEFAULT_TOML.parse().unwrap();
        let keys = doc["hotkeys"].as_array_of_tables_mut().unwrap();
        let at = keys
            .iter()
            .position(|k| k.get("id").and_then(Item::as_str) == Some("casual-mode"))
            .unwrap();
        keys.remove(at);
        delete_profile(&doc.to_string(), "ops").unwrap()
    }

    #[test]
    fn priority_is_reordered_and_only_a_full_list_of_chats_is_accepted() {
        let order = |ids: &[&str]| ids.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let out = set_priority(DEFAULT_TOML, "ops", &order(&["discord", "mumble"])).unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(profile(&c, "ops").priority, ["discord", "mumble"]);
        assert_eq!(profile(&c, "casual").priority, ["discord", "mumble"]);
        // The line's own value changed, but its comment must still be there.
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            let comment = &line[line.find('#').unwrap()..];
            assert!(out.contains(comment), "lost: {comment}");
        }
        assert!(
            out.contains(r#"priority = ["discord", "mumble"]   # highest first"#),
            "{out}"
        );
        for bad in [
            &["mumble"][..],
            &["mumble", "mumble"],
            &["mumble", "spotify"],
        ] {
            assert!(
                matches!(
                    set_priority(DEFAULT_TOML, "ops", &order(bad)),
                    Err(EditError::Invalid(_))
                ),
                "{bad:?}"
            );
        }
        assert_eq!(
            set_priority(DEFAULT_TOML, "nope", &order(&["mumble", "discord"])).unwrap_err(),
            EditError::NoProfile("nope".into())
        );
    }

    #[test]
    fn the_default_target_must_be_a_chat() {
        let out = set_default_target(DEFAULT_TOML, "ops", "mumble").unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(profile(&c, "ops").default_target, "mumble");
        assert!(matches!(
            set_default_target(DEFAULT_TOML, "ops", "spotify"),
            Err(EditError::Invalid(_))
        ));
    }

    fn binary(b: &str) -> Recognise<'_> {
        Recognise {
            binary: Some(b),
            ..Recognise::default()
        }
    }

    #[test]
    fn a_sandboxed_app_is_recognised_by_its_flatpak_id_before_its_binary() {
        let by = Recognise {
            flatpak: Some("com.mojang.Minecraft"),
            binary: Some("java"),
            name: Some("java"),
            icon: Some("com.mojang.Minecraft"),
        };
        let (out, id) = add_app(DEFAULT_TOML, "Minecraft", "game", &by).unwrap();
        let c = Config::from_toml(&out).unwrap();
        let added = c.apps.iter().find(|a| a.id == id).unwrap();
        assert_eq!(
            added.icon.as_deref(),
            Some("com.mojang.Minecraft"),
            "kept for when it is closed"
        );
        let matcher = crate::Matcher::new(&c);
        let stream = |flatpak: Option<&str>, binary: &str| pam_engine::StreamProps {
            flatpak: flatpak.map(Into::into),
            binary: Some(binary.into()),
            ..pam_engine::StreamProps::default()
        };
        assert_eq!(
            matcher
                .classify(&stream(Some("com.mojang.Minecraft"), "java"))
                .app
                .as_deref(),
            Some(id.as_str())
        );
        // Any other Java program is left alone, which `binary = java` would not do.
        assert_eq!(
            matcher.classify(&stream(Some("org.other.App"), "java")).app,
            None
        );
        assert_eq!(matcher.classify(&stream(None, "java")).app, None);
    }

    #[test]
    fn a_new_app_is_recognised_by_its_exact_program_and_keeps_every_comment() {
        let (out, id) = add_app(
            DEFAULT_TOML,
            "Star Citizen",
            "game",
            &binary("StarCitizen.exe"),
        )
        .unwrap();
        assert_eq!(id, "star-citizen");
        let c = Config::from_toml(&out).unwrap();
        let app = c.apps.iter().find(|a| a.id == id).unwrap();
        assert_eq!(app.role, crate::Role::Game);
        assert_eq!(app.label, "Star Citizen");
        // A dot in a program name must not match any character.
        let matcher = crate::Matcher::new(&c);
        let stream = |binary: &str| pam_engine::StreamProps {
            binary: Some(binary.into()),
            ..pam_engine::StreamProps::default()
        };
        assert_eq!(
            matcher.classify(&stream("StarCitizen.exe")).app.as_deref(),
            Some("star-citizen")
        );
        assert_eq!(matcher.classify(&stream("StarCitizenXexe")).app, None);
        assert_eq!(matcher.classify(&stream("MyStarCitizen.exe")).app, None);
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
        let (again, second) = add_app(
            &out,
            "Star Citizen",
            "media",
            &Recognise {
                name: Some("sc"),
                ..Recognise::default()
            },
        )
        .unwrap();
        assert_eq!(second, "star-citizen-2");
        assert!(again.contains(r#"name = "^sc$""#));
    }

    #[test]
    fn a_new_chat_goes_last_in_every_profiles_priority() {
        let (out, id) = add_app(DEFAULT_TOML, "TeamSpeak", "chat", &binary("ts3client")).unwrap();
        let c = Config::from_toml(&out).unwrap();
        for p in &c.profiles {
            assert_eq!(
                p.priority.last().map(String::as_str),
                Some(id.as_str()),
                "{}",
                p.id
            );
            assert_eq!(p.priority.len(), 3);
        }
    }

    #[test]
    fn an_app_needs_a_name_a_real_role_and_something_to_be_recognised_by() {
        let add = |label, role, by: Recognise<'_>| add_app(DEFAULT_TOML, label, role, &by);
        let none = Recognise::default();
        assert_eq!(
            add(" ", "game", binary("x")).unwrap_err(),
            EditError::NoName
        );
        assert_eq!(
            add("X", "boss", binary("x")).unwrap_err(),
            EditError::BadRole("boss".into())
        );
        assert_eq!(add("X", "game", none).unwrap_err(), EditError::NoMatch);
        assert_eq!(
            add(
                "X",
                "game",
                Recognise {
                    binary: Some(""),
                    name: Some(""),
                    flatpak: Some(""),
                    icon: None,
                }
            )
            .unwrap_err(),
            EditError::NoMatch
        );
    }

    #[test]
    fn removing_an_app_takes_it_out_of_every_priority_list_and_keeps_the_comments() {
        let (with, id) = add_app(DEFAULT_TOML, "TeamSpeak", "chat", &binary("ts3client")).unwrap();
        assert!(
            Config::from_toml(&with)
                .unwrap()
                .profiles
                .iter()
                .all(|p| p.priority.contains(&id))
        );
        let out = delete_app(&with, &id).unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert!(c.apps.iter().all(|a| a.id != id));
        assert!(c.profiles.iter().all(|p| !p.priority.contains(&id)));
        assert!(out.contains("# "), "comments survive");
        assert_eq!(delete_app(&out, &id).unwrap_err(), EditError::NoApp(id));
    }

    #[test]
    fn an_app_the_microphone_or_a_hotkey_depends_on_is_not_removed() {
        let err = delete_app(DEFAULT_TOML, "mumble").unwrap_err();
        assert!(matches!(err, EditError::InUse(_)), "{err:?}");
        // A game and a media app are free to go.
        let (with, id) = add_app(DEFAULT_TOML, "Doom", "game", &binary("doom")).unwrap();
        assert!(delete_app(&with, &id).is_ok());
        assert!(delete_app(DEFAULT_TOML, "music").is_ok());
    }

    #[test]
    fn an_icon_is_kept_once_and_never_overwritten() {
        let (with, id) = add_app(DEFAULT_TOML, "Doom", "game", &binary("doom")).unwrap();
        let out = set_app_icon(&with, &id, "steam_icon_1").unwrap().unwrap();
        let icon = |t: &str| {
            Config::from_toml(t)
                .unwrap()
                .apps
                .into_iter()
                .find(|a| a.id == id)
                .unwrap()
                .icon
        };
        assert_eq!(icon(&out).as_deref(), Some("steam_icon_1"));
        assert_eq!(
            set_app_icon(&out, &id, "other").unwrap(),
            None,
            "already has one"
        );
        assert_eq!(set_app_icon(&with, "nope", "x").unwrap(), None);
        assert_eq!(set_app_icon(&with, &id, "").unwrap(), None);
    }

    fn app(text: &str, id: &str) -> crate::AppConfig {
        Config::from_toml(text)
            .unwrap()
            .apps
            .into_iter()
            .find(|a| a.id == id)
            .unwrap()
    }

    #[test]
    fn an_app_can_be_renamed_without_touching_the_rest() {
        let (with, id) = add_app(DEFAULT_TOML, "Doom", "game", &binary("doom")).unwrap();
        let change = AppChange {
            label: Some("  Doom Eternal "),
            ..AppChange::default()
        };
        let out = edit_app(&with, &id, &change).unwrap();
        let a = app(&out, &id);
        assert_eq!(a.label, "Doom Eternal");
        assert_eq!(a.id, id, "the id never changes");
        assert_eq!(a.simple_rule(), Some(("binary", "doom".to_owned())));
        assert!(out.contains("# "), "comments survive");
        let blank = AppChange {
            label: Some("  "),
            ..AppChange::default()
        };
        assert_eq!(edit_app(&with, &id, &blank).unwrap_err(), EditError::NoName);
    }

    #[test]
    fn an_app_can_be_recognised_a_different_way_and_keeps_its_icon() {
        let (with, id) = add_app(DEFAULT_TOML, "Doom", "game", &binary("doom")).unwrap();
        let with = set_app_icon(&with, &id, "steam_icon_1").unwrap().unwrap();
        let change = AppChange {
            by: Some(Recognise {
                flatpak: Some("org.doom.Doom"),
                ..Recognise::default()
            }),
            ..AppChange::default()
        };
        let a = app(&edit_app(&with, &id, &change).unwrap(), &id);
        assert_eq!(
            a.simple_rule(),
            Some(("flatpak", "org.doom.Doom".to_owned()))
        );
        assert_eq!(a.matches.len(), 1, "the old rule is replaced, not added to");
        assert_eq!(a.icon.as_deref(), Some("steam_icon_1"));
        let nothing = AppChange {
            by: Some(Recognise::default()),
            ..AppChange::default()
        };
        assert_eq!(
            edit_app(&with, &id, &nothing).unwrap_err(),
            EditError::NoMatch
        );
    }

    #[test]
    fn a_rule_reads_back_as_the_name_it_was_written_from() {
        for wanted in [
            "doom",
            "com.mojang.Minecraft",
            "wine64-preloader",
            "Star Citizen (1+1)",
        ] {
            let (t, id) = add_app(DEFAULT_TOML, "X", "game", &binary(wanted)).unwrap();
            assert_eq!(
                app(&t, &id).simple_rule(),
                Some(("binary", wanted.to_owned()))
            );
        }
        // What the window cannot show as one field is None, and so is left alone.
        // Mumble ships with two rules (by name and by binary), which is not one field.
        let mut mumble = app(DEFAULT_TOML, "mumble");
        assert_eq!(mumble.matches.len(), 2);
        assert_eq!(mumble.simple_rule(), None);
        mumble.matches.truncate(1);
        assert_eq!(mumble.simple_rule(), Some(("name", "mumble".to_owned())));
    }

    #[test]
    fn moving_an_app_to_chat_adds_it_to_every_priority_list_and_back_removes_it() {
        let (with, id) = add_app(DEFAULT_TOML, "Doom", "game", &binary("doom")).unwrap();
        let to_chat = AppChange {
            role: Some("chat"),
            ..AppChange::default()
        };
        let chat = edit_app(&with, &id, &to_chat).unwrap();
        let c = Config::from_toml(&chat).unwrap();
        assert_eq!(app(&chat, &id).role, crate::Role::Chat);
        assert!(c.profiles.iter().all(|p| p.priority.last() == Some(&id)));
        let to_game = AppChange {
            role: Some("game"),
            ..AppChange::default()
        };
        let back = edit_app(&chat, &id, &to_game).unwrap();
        let c = Config::from_toml(&back).unwrap();
        assert!(c.profiles.iter().all(|p| !p.priority.contains(&id)));
        // Saying the role it already has changes nothing.
        assert_eq!(edit_app(&back, &id, &to_game).unwrap(), back);
        let bad = AppChange {
            role: Some("gme"),
            ..AppChange::default()
        };
        assert!(matches!(
            edit_app(&back, &id, &bad).unwrap_err(),
            EditError::BadRole(_)
        ));
    }

    #[test]
    fn a_chat_the_microphone_or_a_hotkey_uses_cannot_stop_being_a_chat() {
        let to_game = AppChange {
            role: Some("game"),
            ..AppChange::default()
        };
        let err = edit_app(DEFAULT_TOML, "mumble", &to_game).unwrap_err();
        assert!(matches!(err, EditError::InUse(_)), "{err:?}");
        // But renaming it is fine, and so is moving a game and media app around.
        let rename = AppChange {
            label: Some("Murmur"),
            ..AppChange::default()
        };
        assert!(edit_app(DEFAULT_TOML, "mumble", &rename).is_ok());
        let to_media = AppChange {
            role: Some("media"),
            ..AppChange::default()
        };
        assert!(edit_app(DEFAULT_TOML, "music", &to_media).is_ok());
        assert_eq!(
            edit_app(DEFAULT_TOML, "nope", &to_media).unwrap_err(),
            EditError::NoApp("nope".into())
        );
    }
}
