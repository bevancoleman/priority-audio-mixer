import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "NowPage"
    pageFile: "NowPage.qml"

    function test_the_page_asks_the_daemon_for_levels_while_it_is_open() {
        open(Fixtures.status())
        tryVerify(() => backend.called("watchLevels").length > 0)
        compare(backend.called("watchLevels")[0][1], true)
    }

    function test_the_paused_banner_shows_only_while_paused_and_resume_calls_the_daemon() {
        let page = open(Fixtures.status({ paused: false }))
        compare(Tree.findText(page, "is paused. Nothing is being ducked"), null, "no banner while running")

        page = open(Fixtures.status({ paused: true }))
        verify(Tree.findText(page, "is paused. Nothing is being ducked"), "the banner shows while paused")
        const resume = Tree.findButton(page, "Resume")
        verify(resume, "the banner has a Resume button")
        mouseClick(resume)
        compare(backend.called("setPaused"), [["setPaused", false]])
    }

    function test_no_reading_is_shown_when_the_microphone_is_not_being_read() {
        let page = open(Fixtures.status(), { micLive: false })
        verify(Tree.findText(page, "no reading"))
        page = open(Fixtures.status(), { micLive: true, micPermille: 150 })
        compare(Tree.findText(page, "no reading"), null)
        verify(Tree.findText(page, "Your voice"), "the label says whose voice the bar is")
    }

    function test_each_app_says_what_it_is_doing() {
        const page = open(Fixtures.status({
            apps: [
                Fixtures.app("mumble", "chat", { label: "Mumble", speaking: true }),
                Fixtures.app("music", "media", { label: "Music", gain: 0.2 })
            ]
        }))
        verify(Tree.findText(page, "speaking"), "the chat is speaking")
        verify(Tree.findText(page, "ducked 20%"), "the music is ducked")
    }

    function test_the_daemon_being_away_is_said_so() {
        const page = open(null, { connected: false })
        verify(page, "the page still opens with no daemon")
    }

    function test_with_no_daemon_the_banner_offers_to_start_it() {
        open(null, { connected: false })
        verify(Tree.findText(page, "The Priority Audio Mixer daemon (pamd) is not running."))
        mouseClick(Tree.findButton(page, "Start it"))
        compare(backend.called("startDaemon").length, 1)
    }

    function test_a_start_that_fails_says_why_in_the_banner() {
        open(null, { connected: false, serviceError: "Could not start the daemon: systemctl failed." })
        mouseClick(Tree.findButton(page, "Start it"))
        verify(Tree.findText(page, "Could not start the daemon: systemctl failed."))
        compare(Tree.findText(page, "The Priority Audio Mixer daemon (pamd) is not running."), null)
    }

    function test_a_daemon_that_starts_and_then_stops_is_explained_in_the_banner() {
        open(null, { connected: false, problemAfterStart: "The daemon started and then stopped (it exited with status 1)." })
        page.startCheckMs = 20
        mouseClick(Tree.findButton(page, "Start it"))
        tryVerify(() => Tree.findText(page, "The daemon started and then stopped (it exited with status 1)."))
    }

    // A card is as tall as what is in it. Where the desktop's "small" font is as big as the
    // normal one (no theme, or a large-text setting), the labels and bars used to run out of the
    // bottom of a fixed-height card.
    function test_everything_in_a_chat_card_is_inside_the_card() {
        const page = open(Fixtures.status())
        const labels = Tree.findAll(page, item => item.text === "Volume")
        verify(labels.length >= 2, "a Volume row per chat")
        for (const label of labels) {
            const column = label.parent.parent
            let card = column
            while (card && card.hasMic === undefined) card = card.parent
            verify(card, "the label is inside a chat card")
            const bottom = column.mapToItem(card, 0, column.height).y
            verify(bottom <= card.height, "the volume bar ends at " + bottom + ", the card at " + card.height)
        }
    }

    // The default is a setting and who hears you is what is happening: holding Mumble's key moves
    // the second and leaves the first.
    function test_the_default_mic_is_shown_apart_from_who_hears_you_now() {
        const page = open(Fixtures.status({ talk_target: "mumble", default_target: "discord", hearing: ["mumble"] }))
        verify(Tree.findButton(page, "Default mic"), "one chat is the default")
        verify(Tree.findButton(page, "Make default"), "the other can be made it")
        verify(Tree.findText(page, "hears you"), "and one is hearing you now")
        compare(Tree.findText(page, "Your microphone is going to"), null, "the separate destination row is gone")
    }

    function test_make_default_sets_that_chat_and_the_default_one_does_nothing() {
        const page = open(Fixtures.status({ default_target: "discord", talk_target: "discord", hearing: ["discord"] }))
        mouseClick(Tree.findButton(page, "Default mic"))
        compare(backend.called("setDefaultTarget").length, 0, "it is already the default")
        mouseClick(Tree.findButton(page, "Make default"))
        compare(backend.called("setDefaultTarget"), [["setDefaultTarget", "ops", "mumble"]])
    }

    function leaveAloneButtons(page) {
        return Tree.findAll(page, (it) => String(it.objectName).indexOf("leaveAlone-") === 0)
    }

    function test_a_game_or_music_card_has_a_visible_leave_alone_button() {
        const page = open(Fixtures.status({
            apps: [
                Fixtures.app("mumble", "chat", { label: "Mumble" }),
                Fixtures.app("game", "game", { label: "Game" }),
                Fixtures.app("music", "media", { label: "Music" })
            ]
        }))
        const ids = leaveAloneButtons(page).map((b) => b.objectName).sort()
        compare(ids, ["leaveAlone-game", "leaveAlone-music"], "one on each, none on the chat")
    }

    function test_the_leave_alone_button_sets_and_clears_it_for_the_profile() {
        let page = open(Fixtures.status({
            apps: [Fixtures.app("game", "game", { label: "Game" })]
        }))
        const button = leaveAloneButtons(page)[0]
        verify(!button.checked, "ducked by default")
        mouseClick(button)
        compare(backend.called("leaveAlone"), [["leaveAlone", "ops", "game", true]])

        backend.calls = []
        page = open(Fixtures.status({
            leave_alone: ["game"],
            apps: [Fixtures.app("game", "game", { label: "Game" })]
        }))
        const left = leaveAloneButtons(page)[0]
        verify(left.checked, "ticked while the profile leaves it alone")
        mouseClick(left)
        compare(backend.called("leaveAlone"), [["leaveAlone", "ops", "game", false]])
        verify(left.checked, "and it follows the daemon, not the click")
    }

    function test_a_game_that_is_not_running_has_the_button_too() {
        const page = open(Fixtures.status({
            apps: [Fixtures.app("game", "game", { label: "Game", streams: 0, running: false })]
        }))
        compare(leaveAloneButtons(page).length, 1)
    }

    function test_the_microphone_row_speaks_only_when_something_is_wrong() {
        let page = open(Fixtures.status())
        compare(Tree.findText(page, "so nobody hears you"), null, "quiet when it is going where it should")
        page = open(Fixtures.status({ talk_target: "discord", hearing: [],
            apps: [Fixtures.app("mumble", "chat", { label: "Mumble" }),
                   Fixtures.app("discord", "chat", { label: "Discord", running: true, streams: 0 })] }))
        verify(Tree.findText(page, "Discord is open, but not in a voice channel, so nobody hears you"))
        page = open(Fixtures.status({ paused: true, hearing: ["mumble", "discord"] }))
        verify(Tree.findText(page, "The mixer is paused: Mumble and Discord hear you"))
    }

    // One row for your own voice, with no heading of its own, and the keys in the footer.
    function test_your_voice_is_one_row_and_the_keys_are_in_the_footer() {
        const page = open(Fixtures.status({ hotkeys: [Fixtures.hotkey("talk-mumble")] }))
        verify(Tree.findText(page, "Your voice"), "the row says whose voice the bar is")
        compare(Tree.findText(page, "Your microphone"), null, "no heading of its own")
        const keys = Tree.findText(page, "talk to Mumble")
        verify(keys, "the key is listed")
        const status = Tree.findText(page, "Status: ")
        verify(status, "and so is the status")
        const keysY = keys.mapToItem(page, 0, 0).y
        const statusY = status.mapToItem(page, 0, 0).y
        const voice = Tree.findText(page, "Your voice").mapToItem(page, 0, 0).y
        verify(keysY > voice, "the keys are below your voice, not in its card")
        verify(keysY < statusY, "and above the status line")
    }
}
