import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "HotkeysPage"
    pageFile: "HotkeysPage.qml"

    function test_with_no_hotkeys_it_says_so_and_offers_to_add_one() {
        open(Fixtures.status())
        verify(Tree.findText(page, "No hotkeys yet"))
        verify(Tree.findButton(page, "Add a hotkey").enabled)
    }

    function test_each_hotkey_shows_its_key_what_it_does_and_how_it_is_registered() {
        open(Fixtures.status({ hotkeys: [
            Fixtures.hotkey("talk", {}),
            Fixtures.hotkey("quiet", { label: "Quiet", trigger: "", kind: "mute-all", target: "", backend: "unbound", bound: "", fired: false })
        ] }))
        compare(Tree.findText(page, "No hotkeys yet"), null)
        verify(Tree.findText(page, "Talk to Mumble"))
        verify(Tree.findText(page, "Hold to talk to Mumble"))
        verify(Tree.findText(page, "Registered with Plasma"))
        verify(Tree.findText(page, "no key"), "a hotkey without a key says so")
        verify(Tree.findText(page, "Hold to mute every chat's microphone"))
        verify(Tree.findText(page, "No key yet. Add one with Edit."))
    }

    function test_a_hotkey_not_yet_pressed_says_so_and_a_refused_key_is_called_out() {
        open(Fixtures.status({ hotkeys: [
            Fixtures.hotkey("a", { fired: false }),
            Fixtures.hotkey("b", { label: "Odd", trigger: "Hyper+Q", backend: "invalid", bound: "", fired: false })
        ] }))
        verify(Tree.findText(page, "Registered with Plasma. Not pressed yet."))
        verify(Tree.findText(page, "does not know the key"))
    }

    function test_removing_a_hotkey_asks_the_daemon_to() {
        open(Fixtures.status({ hotkeys: [Fixtures.hotkey("talk", {})] }))
        mouseClick(Tree.findButton(page, "Remove"))
        compare(backend.called("removeHotkey"), [["removeHotkey", "talk"]])
    }

    function test_with_no_daemon_nothing_can_be_changed() {
        open(Fixtures.status({ hotkeys: [Fixtures.hotkey("talk", {})] }), { connected: false })
        verify(Tree.findText(page, "is not running, so hotkeys cannot be changed"))
        verify(!Tree.findButton(page, "Add a hotkey").enabled)
        verify(!Tree.findButton(page, "Edit").enabled)
        verify(!Tree.findButton(page, "Remove").enabled)
    }

    function test_saving_with_no_name_is_refused_with_a_message() {
        open(Fixtures.status())
        page.openDialog(null)
        page.save()
        compare(host.notifications, ["A hotkey needs a name"])
        compare(backend.called("addHotkey"), [])
        compare(backend.called("editHotkey"), [])
    }

    function test_editing_keeps_the_chat_the_hotkey_already_talks_to() {
        const hotkey = Fixtures.hotkey("talk", { target: "discord", mode: "toggle", trigger: "Ctrl+F9", rpc: false })
        open(Fixtures.status({ hotkeys: [hotkey] }))
        page.openDialog(hotkey)
        // The target is chosen once the box has its model, a moment after the dialog opens.
        tryVerify(() => JSON.parse(page.form()).target === "discord")
        const form = JSON.parse(page.form())
        compare(form, { label: "Talk to Mumble", mode: "toggle", trigger: "Ctrl+F9", kind: "talk-to", target: "discord", rpc: false })
        page.save()
        compare(backend.called("editHotkey").length, 1)
        compare(backend.called("editHotkey")[0][1], "talk")
        compare(JSON.parse(backend.called("editHotkey")[0][2]).target, "discord")
        compare(backend.called("addHotkey"), [])
    }

    function test_a_new_hotkey_starts_as_hold_to_talk_to_the_first_chat() {
        open(Fixtures.status())
        page.openDialog(null)
        tryVerify(() => JSON.parse(page.form()).target === "mumble")
        const form = JSON.parse(page.form())
        compare(form.mode, "hold")
        compare(form.kind, "talk-to")
        compare(form.rpc, true)
        compare(form.trigger, "")
        compare(form.label, "")
    }

    function test_plasmas_shortcut_settings_button_reports_why_it_could_not_open() {
        open(Fixtures.status(), { shortcutSettingsError: "" })
        mouseClick(Tree.findButton(page, "Plasma's shortcut settings"))
        compare(backend.called("openShortcutSettings").length, 1)
        compare(host.notifications, [], "no message when it opened")
        backend.shortcutSettingsError = "systemsettings is not installed"
        mouseClick(Tree.findButton(page, "Plasma's shortcut settings"))
        compare(host.notifications, ["systemsettings is not installed"])
    }

}
