use super::*;

fn hotkey(id: &str, backend: Backend, hold: bool) -> HotkeyInput {
    HotkeyInput {
        id: id.into(),
        label: format!("Hotkey {id}"),
        wanted: "F9".into(),
        hold,
        backend,
        press_seen: true,
        release_seen: true,
        held: false,
    }
}

fn app(id: &str, streams: usize) -> AppInput {
    AppInput {
        id: id.into(),
        label: id.into(),
        streams,
        also_matched_by: vec![],
    }
}

/// Everything works.
fn healthy() -> Inputs {
    Inputs {
        audio_server: true,
        wireplumber: Some(true),
        portal: Some(Portal::Ready),
        keyboards_readable: 2,
        hotkeys: vec![hotkey("talk", Backend::Portal { bound: "F9".into() }, true)],
        apps: vec![app("mumble", 1), app("music", 2)],
        mumble: MumbleState::Works,
        config_error: None,
        default_microphone: Some(true),
        other_tools: vec![],
        muted_microphones: vec![],
        unreachable_microphone: None,
        key_conflicts: vec![],
    }
}

fn find<'a>(findings: &'a [Finding], id: &str) -> Vec<&'a Finding> {
    findings.iter().filter(|f| f.id == id).collect()
}

fn only<'a>(findings: &'a [Finding], id: &str) -> &'a Finding {
    let found = find(findings, id);
    assert_eq!(found.len(), 1, "expected one {id}, got {found:?}");
    found[0]
}

#[test]
fn a_healthy_system_has_nothing_to_report() {
    let findings = evaluate(&healthy());
    assert!(!findings.is_empty(), "ticks are findings too");
    assert_eq!(worst(&findings), Severity::Ok, "{findings:#?}");
}

#[test]
fn s1_no_audio_server_is_an_error_with_the_units_to_start() {
    let mut i = healthy();
    i.audio_server = false;
    let f = evaluate(&i);
    let s1 = only(&f, "S1");
    assert_eq!(s1.severity, Severity::Error);
    assert_eq!(
        s1.fix,
        Some(Fix::StartUnits(vec![
            "pipewire".into(),
            "pipewire-pulse".into(),
            "wireplumber".into()
        ]))
    );
    assert_eq!(worst(&f), Severity::Error);
}

#[test]
fn s2_wireplumber_down_is_an_error_and_unknown_says_nothing() {
    let mut i = healthy();
    i.wireplumber = Some(false);
    assert_eq!(only(&evaluate(&i), "S2").severity, Severity::Error);
    i.wireplumber = None;
    assert!(find(&evaluate(&i), "S2").is_empty());
}

#[test]
fn s4_a_missing_portal_is_a_warning_if_the_keyboards_can_be_read_and_an_error_if_not() {
    let mut i = healthy();
    i.portal = Some(Portal::Unavailable("no GlobalShortcuts".into()));
    i.keyboards_readable = 2;
    let f = evaluate(&i);
    assert_eq!(only(&f, "S4").severity, Severity::Warn);
    assert!(only(&f, "S4").cause.contains("no GlobalShortcuts"));

    i.keyboards_readable = 0;
    assert_eq!(only(&evaluate(&i), "S4").severity, Severity::Error);

    i.portal = None;
    assert!(
        find(&evaluate(&i), "S4").is_empty(),
        "no hotkey uses the portal"
    );
}

#[test]
fn s5_a_key_the_desktop_moved_or_never_delivered_is_called_out() {
    let mut i = healthy();
    i.hotkeys[0].backend = Backend::Portal {
        bound: "F10".into(),
    };
    let f = evaluate(&i);
    let s5 = only(&f, "S5");
    assert_eq!(s5.severity, Severity::Warn);
    assert!(
        s5.title.contains("F10") && s5.title.contains("F9"),
        "{}",
        s5.title
    );
    assert_eq!(s5.subject.as_deref(), Some("talk"));

    let mut i = healthy();
    i.hotkeys[0].backend = Backend::None;
    assert_eq!(only(&evaluate(&i), "S5").severity, Severity::Warn);
}

#[test]
fn s5_a_bound_key_is_only_proven_by_a_press() {
    let mut i = healthy();
    i.hotkeys[0].press_seen = false;
    i.hotkeys[0].release_seen = false;
    let f = evaluate(&i);
    let s5 = only(&f, "S5");
    assert_eq!(s5.severity, Severity::Info);
    assert!(s5.title.starts_with("Press F9"));
    assert!(
        find(&f, "S6").is_empty(),
        "nothing to judge a release by before a press"
    );
}

#[test]
fn s6_a_hold_key_that_never_reports_a_release_is_a_warning() {
    let mut i = healthy();
    i.hotkeys[0].release_seen = false;
    let f = evaluate(&i);
    let s6 = only(&f, "S6");
    assert_eq!(s6.severity, Severity::Warn);
    assert!(matches!(s6.fix, Some(Fix::Instructions(_))));

    // Still held on the first press: the release is not late, so nothing is said yet.
    i.hotkeys[0].held = true;
    assert!(
        find(&evaluate(&i), "S6").is_empty(),
        "a key that is down has not had its release yet"
    );
    i.hotkeys[0].held = false;

    i.hotkeys[0].hold = false;
    assert!(
        find(&evaluate(&i), "S6").is_empty(),
        "a toggle key needs no release"
    );
}

#[test]
fn s7_keys_that_read_the_keyboards_need_the_input_group() {
    let mut i = healthy();
    i.hotkeys.push(hotkey("shout", Backend::Evdev, true));
    assert_eq!(only(&evaluate(&i), "S7").severity, Severity::Ok);

    i.keyboards_readable = 0;
    let f = evaluate(&i);
    let s7 = only(&f, "S7");
    assert_eq!(s7.severity, Severity::Error);
    match &s7.fix {
        Some(Fix::Instructions(text)) => assert!(text.contains("usermod -aG input")),
        other => panic!("{other:?}"),
    }

    let healthy_portal_only = healthy();
    assert!(find(&evaluate(&healthy_portal_only), "S7").is_empty());
}

#[test]
fn s8_an_app_is_found_idle_or_in_conflict() {
    let mut i = healthy();
    i.apps = vec![
        app("found", 2),
        app("idle", 0),
        AppInput {
            also_matched_by: vec!["other".into()],
            ..app("clash", 1)
        },
    ];
    let f = evaluate(&i);
    let sev = |subject: &str| {
        f.iter()
            .find(|x| x.id == "S8" && x.subject.as_deref() == Some(subject))
            .unwrap()
            .severity
    };
    assert_eq!(sev("found"), Severity::Ok);
    assert_eq!(sev("idle"), Severity::Info);
    assert_eq!(sev("clash"), Severity::Error);
}

#[test]
fn s9_mumble_states() {
    let sev = |m: MumbleState| {
        let mut i = healthy();
        i.mumble = m;
        find(&evaluate(&i), "S9").first().map(|f| f.severity)
    };
    assert_eq!(sev(MumbleState::NotNeeded), None);
    assert_eq!(sev(MumbleState::NotRunning), Some(Severity::Info));
    assert_eq!(sev(MumbleState::Untested), Some(Severity::Info));
    assert_eq!(sev(MumbleState::Works), Some(Severity::Ok));
    assert_eq!(
        sev(MumbleState::Fails("exit 1".into())),
        Some(Severity::Warn)
    );
}

#[test]
fn s12_a_broken_config_is_an_error_that_says_the_old_one_is_in_use() {
    let mut i = healthy();
    i.config_error = Some("line 4: expected `=`".into());
    let f = evaluate(&i);
    let s12 = only(&f, "S12");
    assert_eq!(s12.severity, Severity::Error);
    assert!(s12.cause.contains("previous settings are still in use"));
    assert!(s12.cause.contains("line 4"));
}

#[test]
fn s13_and_s14() {
    let mut i = healthy();
    i.default_microphone = Some(false);
    i.other_tools = vec!["PipeDuck".into(), "EasyEffects".into()];
    let f = evaluate(&i);
    assert_eq!(only(&f, "S13").severity, Severity::Warn);
    let s14 = only(&f, "S14");
    assert_eq!(s14.severity, Severity::Info);
    assert!(s14.title.contains("PipeDuck, EasyEffects"));

    i.default_microphone = None;
    assert!(
        find(&evaluate(&i), "S13").is_empty(),
        "unknown says nothing"
    );
}

#[test]
fn worst_is_the_most_severe_and_findings_survive_json() {
    let mut i = healthy();
    i.other_tools = vec!["x".into()];
    i.default_microphone = Some(false);
    let f = evaluate(&i);
    assert_eq!(worst(&f), Severity::Warn);
    assert_eq!(worst(&[]), Severity::Ok);

    let text = serde_json::to_string(&f).unwrap();
    assert_eq!(serde_json::from_str::<Vec<Finding>>(&text).unwrap(), f);
    assert!(
        text.contains(r#""severity":"warn""#),
        "lowercase on the wire"
    );
}

#[test]
fn s15_a_chat_whose_microphone_someone_else_muted_gets_a_warning_with_an_unmute_fix() {
    let mut i = healthy();
    assert!(find(&evaluate(&i), "S15").is_empty());
    i.muted_microphones = vec![MutedMicrophone {
        id: "mumble".into(),
        label: "Mumble".into(),
    }];
    let findings = evaluate(&i);
    let f = only(&findings, "S15");
    assert_eq!(f.severity, Severity::Warn);
    assert_eq!(f.title, "Mumble's microphone is muted");
    assert_eq!(f.fix, Some(Fix::Unmute("mumble".into())));
    assert_eq!(f.subject.as_deref(), Some("mumble"));
}

fn conflict() -> KeyConflict {
    KeyConflict {
        hotkey: "talk".into(),
        label: "Talk".into(),
        key: "F9".into(),
        app: "Discord".into(),
        action: "Toggle Mute".into(),
    }
}

#[test]
fn s17_a_key_another_app_has_in_plasma_is_named_with_the_app() {
    let mut i = healthy();
    assert!(find(&evaluate(&i), "S17").is_empty());
    i.key_conflicts = vec![conflict()];
    let findings = evaluate(&i);
    let f = only(&findings, "S17");
    assert_eq!(f.severity, Severity::Warn);
    assert_eq!(f.title, "Discord also has F9 in Plasma");
    assert!(f.cause.contains("may never arrive"), "{}", f.cause);
    assert_eq!(f.fix, Some(Fix::Open("portal-shortcuts".into())));
    assert_eq!(f.subject.as_deref(), Some("talk"));
}

#[test]
fn s17_a_key_read_from_the_keyboard_says_both_apps_act_on_it() {
    let mut i = healthy();
    i.hotkeys = vec![hotkey("talk", Backend::Evdev, true)];
    i.key_conflicts = vec![conflict()];
    let findings = evaluate(&i);
    let f = only(&findings, "S17");
    assert!(
        f.cause.contains("also does \"Toggle Mute\" in Discord"),
        "{}",
        f.cause
    );
}

#[test]
fn s17_shows_before_the_keys_have_registered() {
    let mut i = healthy();
    i.hotkeys = vec![];
    i.key_conflicts = vec![conflict()];
    let findings = evaluate(&i);
    let f = only(&findings, "S17");
    assert!(f.cause.contains("Talk may never arrive"), "{}", f.cause);
}
