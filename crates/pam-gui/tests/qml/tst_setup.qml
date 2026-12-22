import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "SetupPage"
    pageFile: "SetupPage.qml"
    withPrefs: true

    SignalSpy { id: finished; signalName: "finished" }

    function openAndSpy(status, backendProps) {
        open(status, backendProps)
        finished.target = page
        finished.clear()
    }

    function field(placeholderStart) {
        return Tree.findAll(page, i => i.placeholderText !== undefined && String(i.placeholderText).indexOf(placeholderStart) === 0)[0]
    }

    function test_it_starts_at_step_one_of_three_with_the_chats_in_priority_order() {
        openAndSpy(Fixtures.status())
        verify(Tree.findText(page, "Step 1 of 3"))
        compare(page.chatApps.map(a => a.id), ["mumble", "discord"])
        verify(Tree.findText(page, "Mumble"))
        verify(Tree.findText(page, "Discord"))
    }

    function test_moving_a_chat_down_saves_the_new_order_and_the_ends_do_not_move() {
        openAndSpy(Fixtures.status())
        page.move(0, 1)
        compare(backend.called("setPriority"), [["setPriority", "ops", '["discord","mumble"]']])
        page.move(0, -1)
        page.move(1, 1)
        compare(backend.called("setPriority").length, 1, "nothing above the first or below the last")
    }

    function test_the_first_chat_cannot_be_moved_up_and_the_last_cannot_be_moved_down() {
        openAndSpy(Fixtures.status())
        const up = Tree.findAll(page, i => i.text === "Move up" && i.clicked !== undefined)
        const down = Tree.findAll(page, i => i.text === "Move down" && i.clicked !== undefined)
        compare(up.map(b => b.enabled), [false, true])
        compare(down.map(b => b.enabled), [true, false])
        mouseClick(down[0])
        compare(backend.called("setPriority").length, 1)
    }

    function test_dropping_a_chat_asks_the_daemon_to_remove_it() {
        openAndSpy(Fixtures.status())
        mouseClick(Tree.findAll(page, i => i.text === "I do not use this" && i.clicked !== undefined)[1])
        compare(backend.called("removeApp"), [["removeApp", "discord"]])
    }

    function test_adding_a_chat_needs_a_name_and_a_program() {
        openAndSpy(Fixtures.status())
        mouseClick(Tree.findButton(page, "Add"))
        compare(host.notifications, ["Give the chat a name and the program it runs as"])
        field("Name,").text = "TeamSpeak"
        mouseClick(Tree.findButton(page, "Add"))
        compare(host.notifications.length, 2, "a program is still missing")
        compare(backend.called("addApp"), [])
        field("Program,").text = "ts3client_linux_amd64"
        mouseClick(Tree.findButton(page, "Add"))
        compare(backend.called("addApp"), [["addApp", "TeamSpeak", "chat", "ts3client_linux_amd64", "", ""]])
        compare(field("Name,").text, "", "the form is cleared for the next one")
    }

    function test_the_steps_run_in_order_and_finishing_offers_the_speech_page() {
        openAndSpy(Fixtures.status())
        mouseClick(Tree.findButton(page, "Next"))
        verify(Tree.findText(page, "Step 2 of 3"))
        mouseClick(Tree.findButton(page, "Next"))
        verify(Tree.findText(page, "Step 3 of 3"))
        compare(host.prefs.firstRunDone, false)
        mouseClick(Tree.findButton(page, "Finish"))
        compare(host.prefs.firstRunDone, true)
        compare(finished.count, 1)
        compare(finished.signalArguments[0][0], "speech", "tuning is on unless it is switched off")
    }

    function test_back_goes_back_and_is_off_on_the_first_step() {
        openAndSpy(Fixtures.status())
        verify(!Tree.findButton(page, "Back").enabled)
        mouseClick(Tree.findButton(page, "Next"))
        mouseClick(Tree.findButton(page, "Back"))
        verify(Tree.findText(page, "Step 1 of 3"))
    }

    function test_skipping_ends_the_setup_and_goes_to_the_now_page() {
        openAndSpy(Fixtures.status())
        mouseClick(Tree.findButton(page, "Skip setup"))
        compare(host.prefs.firstRunDone, true)
        compare(finished.signalArguments[0][0], "now")
    }

    function test_the_talk_key_adds_a_hotkey_for_the_chosen_chat() {
        openAndSpy(Fixtures.status())
        mouseClick(Tree.findButton(page, "Next"))
        tryVerify(() => field("F9,") !== undefined && field("F9,").visible)
        field("F9,").text = "Ctrl+F7"
        mouseClick(Tree.findButton(page, "Next"))
        compare(backend.called("addHotkey").length, 1)
        const form = JSON.parse(backend.called("addHotkey")[0][1])
        compare(form, { label: "Talk to Mumble", mode: "hold", trigger: "Ctrl+F7", kind: "talk-to", target: "mumble", rpc: true })
        compare(backend.called("editHotkey"), [])
    }

    function test_a_chat_that_already_has_a_talk_key_has_it_edited_not_added_again() {
        const existing = Fixtures.hotkey("talk-mumble", { label: "Hold to talk", trigger: "F9", rpc: false })
        openAndSpy(Fixtures.status({ hotkeys: [existing] }))
        mouseClick(Tree.findButton(page, "Next"))
        tryVerify(() => field("F9,").text === "F9", 2000, "the step shows the key it already has")
        field("F9,").text = "F10"
        mouseClick(Tree.findButton(page, "Next"))
        compare(backend.called("addHotkey"), [])
        compare(backend.called("editHotkey").length, 1)
        compare(backend.called("editHotkey")[0][1], "talk-mumble")
        const form = JSON.parse(backend.called("editHotkey")[0][2])
        compare(form.label, "Hold to talk")
        compare(form.trigger, "F10")
        compare(form.rpc, false)
    }

    function test_leaving_the_key_empty_saves_nothing() {
        openAndSpy(Fixtures.status())
        mouseClick(Tree.findButton(page, "Next"))
        mouseClick(Tree.findButton(page, "Next"))
        compare(backend.called("addHotkey"), [])
        compare(backend.called("editHotkey"), [])
    }

    function test_with_no_daemon_it_says_nothing_can_be_saved() {
        openAndSpy(Fixtures.status(), { connected: false })
        verify(Tree.findText(page, "so nothing here can be saved yet"))
        verify(!Tree.findButton(page, "Add").enabled)
    }

}
