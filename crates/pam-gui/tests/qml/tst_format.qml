import QtQuick
import QtTest
import "../qml"

TestCase {
    name: "Format"

    function app(over) {
        return Object.assign({ id: "a", label: "A", role: "chat", streams: 1, running: true, speaking: false, gain: 1.0 }, over)
    }

    function test_percent_rounds_to_a_whole_number() {
        compare(Format.percent(0.35), "35%")
        compare(Format.percent(1), "100%")
        compare(Format.percent(0.004), "0%")
    }

    function test_roles_have_plain_names() {
        compare(Format.roleName("chat"), "Voice")
        compare(Format.roleName("game"), "Game")
        compare(Format.roleName("media"), "Media")
        compare(Format.roleName("other"), "other")
    }

    function test_state_text_says_what_an_app_is_doing() {
        compare(Format.stateText(app({ speaking: true }), false), "speaking")
        compare(Format.stateText(app({ streams: 0, running: false }), false), "not running")
        compare(Format.stateText(app({ streams: 0, running: true }), false), "running, no audio yet")
        compare(Format.stateText(app({}), true), "paused")
        compare(Format.stateText(app({ gain: 0.3, role: "media" }), false), "ducked 30%")
        compare(Format.stateText(app({}), false), "connected")
        compare(Format.stateText(app({ role: "media" }), false), "streaming audio")
    }

    function test_speaking_wins_over_being_paused() {
        compare(Format.stateText(app({ speaking: true }), true), "speaking")
    }

    function test_rows_are_chats_in_priority_order_then_games_then_media() {
        const status = {
            priority: ["b", "a"],
            apps: [
                app({ id: "m", role: "media" }), app({ id: "a" }), app({ id: "g", role: "game" }),
                app({ id: "b" }), app({ id: "c" })
            ]
        }
        compare(Format.orderedApps(status).map(x => x.id), ["b", "a", "c", "g", "m"],
                "a chat missing from the priority list goes last among chats")
        compare(Format.orderedApps(null), [])
    }

    function test_profile_name_falls_back_when_there_is_no_daemon() {
        compare(Format.profileName(null), "the profile in use")
        compare(Format.profileName({ profile: "x", profiles: [] }), "the profile in use")
        compare(Format.profileName({ profile: "ops", profiles: [{ id: "ops", label: "Ops" }] }), "the Ops profile")
    }

    function test_findings_are_summarised_by_how_many_need_attention() {
        compare(Format.summary([]), "all good")
        compare(Format.summary([{ severity: "info" }, { severity: "ok" }]), "all good")
        compare(Format.summary([{ severity: "warn" }]), "1 thing needs attention")
        compare(Format.summary([{ severity: "warn" }, { severity: "error" }]), "2 things need attention")
        compare(Format.worstSeverity([{ severity: "info" }, { severity: "error" }, { severity: "warn" }]), "error")
        compare(Format.worstSeverity([]), "ok")
    }

    function test_a_key_press_becomes_the_chord_text_the_daemon_knows() {
        compare(Format.chordFromKey(Qt.Key_F9, Qt.NoModifier), "F9")
        compare(Format.chordFromKey(Qt.Key_F10, Qt.ControlModifier | Qt.ShiftModifier), "Ctrl+Shift+F10")
        compare(Format.chordFromKey(Qt.Key_A, Qt.AltModifier), "Alt+A")
        compare(Format.chordFromKey(Qt.Key_Space, Qt.MetaModifier), "Meta+Space")
        compare(Format.chordFromKey(Qt.Key_Shift, Qt.NoModifier), "", "a modifier on its own is not a chord")
    }
}
