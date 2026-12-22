import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "SpeechPage"
    pageFile: "SpeechPage.qml"

    function test_it_asks_for_levels_and_says_whose_voices_it_hears() {
        open(Fixtures.status())
        tryVerify(() => backend.called("watchLevels").length > 0)
        compare(backend.called("watchLevels")[0][1], true)
        verify(Tree.findText(page, "does not listen to your microphone"))
    }

    function test_with_no_daemon_it_says_there_is_nothing_to_measure() {
        open(null, { connected: false })
        verify(Tree.findText(page, "so there is nothing to measure"))
    }

    function test_the_lines_come_from_the_daemon_until_one_is_being_dragged() {
        open(Fixtures.status())
        compare([page.startLevel, page.keepLevel], [0.2, 0.1])
        page.beginEdit()
        page.dragStart(0.3)
        compare([page.startLevel, page.keepLevel], [0.3, 0.1])
    }

    function test_the_keep_line_never_goes_above_the_start_line() {
        open(Fixtures.status())
        page.beginEdit()
        page.dragStart(0.05)
        compare(page.draftKeep, 0.05, "pushed down with start")
        page.dragKeep(0.4)
        compare(page.draftKeep, 0.05, "cannot be dragged above start")
        page.dragStart(0)
        compare(page.draftStart, 0.01, "start has a floor")
        page.dragKeep(0)
        compare(page.draftKeep, 0.005, "so has keep")
    }

    function test_saving_lowers_keep_first_when_start_goes_below_the_old_keep() {
        open(Fixtures.status())
        page.saveLevels(0.05, 0.03)
        compare(backend.called("setField").map(c => c[2]), ["speech_keep", "speech_start"],
                "the daemon refuses keep above start, so keep goes first")
        compare(backend.called("setField")[0], ["setField", "ops", "speech_keep", "0.030"])
        backend.calls = []
        page.saveLevels(0.3, 0.1)
        compare(backend.called("setField").map(c => c[2]), ["speech_start", "speech_keep"])
    }

    function test_the_loudest_chat_is_the_one_charted() {
        open(Fixtures.status())
        host.levels = { mumble: 0.1, discord: 0.35 }
        page.takeLevels()
        compare(page.loudestChat, "discord")
        compare(page.loudestLevel, 0.35)
        compare(page.history.length, 1)
        compare(page.chatLabel("discord"), "Discord")
        compare(page.chatLabel("unknown"), "unknown")
    }

    function recordWith(levels) {
        page.startRecording()
        host.levels = levels
        page.takeLevels()
    }

    function test_tuning_listens_twice_then_offers_what_it_heard() {
        open(Fixtures.status())
        backend.suggestion = JSON.stringify({ ok: true, chat: "mumble", noise: 0.02, voice: 0.3, tight: false, start: 0.18, keep: 0.09, min_ms: 250 })
        page.startTune()
        compare(page.phase, "ask1")
        recordWith({ mumble: 0.01 })
        compare(page.phase, "rec1")
        page.finishRecording()
        compare(page.phase, "ask2")
        recordWith({ mumble: 0.3 })
        compare(page.phase, "rec2")
        page.finishRecording()
        compare(page.phase, "result")
        const call = backend.called("suggestThresholds")[0]
        compare(JSON.parse(call[1]).mumble, [0.01], "the quiet recording")
        compare(JSON.parse(call[2]).mumble, [0.3], "the speaking recording")
        compare(page.suggestion.start, 0.18)
        verify(Tree.findText(page, "Heard on Mumble: noise up to 0.020, your voice around 0.300"))
        verify(Tree.findText(page, "start 0.180, keep 0.090, a sound must last 250 ms"))

        page.applySuggestion()
        compare(backend.called("setField").map(c => c[2]).sort(), ["speech_keep", "speech_min_ms", "speech_start"])
        verify(backend.called("setField").some(c => c[2] === "speech_min_ms" && c[3] === "250"))
        compare(host.notifications, ["Saved to the Ops profile"])
        compare(page.phase, "idle")
    }

    function test_a_result_where_voice_and_noise_are_close_warns_of_mistakes() {
        open(Fixtures.status())
        backend.suggestion = JSON.stringify({ ok: true, chat: "mumble", noise: 0.1, voice: 0.12, tight: true, start: 0.11, keep: 0.1, min_ms: 400 })
        page.startTune()
        recordWith({})
        page.finishRecording()
        recordWith({})
        page.finishRecording()
        verify(Tree.findText(page, "only a little louder than the noise"))
        backend.suggestion = JSON.stringify({ ok: true, chat: "mumble", noise: 0.02, voice: 0.3, tight: false, start: 0.18, keep: 0.09, min_ms: 250 })
    }

    function test_a_tune_that_could_not_work_says_why() {
        open(Fixtures.status())
        backend.suggestion = JSON.stringify({ ok: false, error: "nobody spoke" })
        page.startTune()
        recordWith({})
        page.finishRecording()
        recordWith({})
        page.finishRecording()
        compare(page.phase, "error")
        compare(page.tuneError, "nobody spoke")
        compare(backend.called("setField"), [], "nothing is saved")
    }

    function test_cancelling_goes_back_to_idle_and_saves_nothing() {
        open(Fixtures.status())
        page.startTune()
        page.startRecording()
        page.cancelTune()
        compare(page.phase, "idle")
        compare(page.recording, null)
        compare(backend.called("setField"), [])
    }

}
