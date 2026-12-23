import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "DuckingPage"
    pageFile: "DuckingPage.qml"

    function sliders() {
        return Tree.findAll(page, i => i.stepSize !== undefined && i.from === 0.05 && i.to === 1 && i.pressed !== undefined)
    }

    function test_the_sliders_show_what_the_daemon_has() {
        open(Fixtures.status())
        const s = sliders()
        compare(s.length, 4, "chat, game and media, then the beep volume")
        compare([s[0].value, s[1].value, s[2].value, s[3].value], [0.5, 0.3, 0.2, 0.3])
        verify(Tree.findText(page, "50%"))
        verify(Tree.findText(page, "30%"))
        verify(Tree.findText(page, "20%"))
    }

    function test_the_page_names_the_profile_the_settings_belong_to() {
        open(Fixtures.status())
        verify(Tree.findText(page, "belong to the Ops profile"))
        open(null)
        verify(Tree.findText(page, "belong to the profile in use"), "no daemon, so no profile name")
    }

    function test_letting_go_of_a_slider_saves_that_level_to_the_profile() {
        open(Fixtures.status())
        const game = sliders()[1]
        mouseClick(game, game.width - 1, game.height / 2)
        compare(backend.called("setField").length, 1)
        const call = backend.called("setField")[0]
        compare(call[1], "ops")
        compare(call[2], "duck.game")
        compare(call[3], "1.00", "dragged to the far end")
    }

    function test_the_beep_checkbox_saves_and_the_volume_follows_it() {
        open(Fixtures.status())
        const box = Tree.findButton(page, "Beep when the microphone moves to another chat")
        verify(box.checked)
        mouseClick(box)
        compare(backend.called("setCues"), [["setCues", "enabled", "false"]])

        open(Fixtures.status({ cues: { enabled: false, volume: 0.3 } }))
        verify(!Tree.findButton(page, "Beep when the microphone moves to another chat").checked)
        verify(!sliders()[3].enabled, "no volume to set while the beep is off")
    }

    function test_the_on_screen_message_checkbox_saves_and_needs_the_beep() {
        open(Fixtures.status())
        const box = Tree.findButton(page, "Also show the chat's name on screen (Plasma)")
        verify(box.checked, "on by default")
        mouseClick(box)
        compare(backend.called("setCues"), [["setCues", "osd", "false"]])

        open(Fixtures.status({ cues: { enabled: false, volume: 0.3, osd: true } }))
        verify(!Tree.findButton(page, "Also show the chat's name on screen (Plasma)").enabled,
               "it follows the beep, which is what the daemon does")
    }

    function test_with_no_daemon_the_sliders_are_off() {
        open(null, { connected: false })
        verify(Tree.findText(page, "is not running, so these cannot be changed"))
        for (const slider of sliders()) verify(!slider.enabled)
    }

}
