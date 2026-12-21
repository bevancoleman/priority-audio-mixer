import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// The short guided setup, shown once on first run and again from Settings. Three steps: which
// voice chats you use and in what order, the key you hold to talk, and tuning speech detection.
// It changes nothing the other pages cannot: every step uses the same calls, so skipping any
// of it is safe and everything can be changed later.
Kirigami.Page {
    id: page

    required property var backend
    required property var prefs
    objectName: "setupPage"
    title: "Set up Priority Audio Mixer"

    // Called with the page to open next ("now" or "speech") when the setup ends.
    signal finished(string next)

    readonly property var status: applicationWindow().status
    readonly property var order: status && status.priority ? status.priority : []
    readonly property var chatApps: order.map(id => status.apps.find(a => a.id === id)).filter(a => a)

    // `--setup-step 1` opens at that step, for pictures.
    property int step: {
        const args = Qt.application.arguments
        const i = args.indexOf("--setup-step")
        return i >= 0 && i + 1 < args.length ? Math.max(0, Math.min(2, parseInt(args[i + 1]))) : 0
    }
    readonly property int lastStep: 2
    property bool capturing: false
    property bool tuneAfter: true

    function end(next) {
        prefs.firstRunDone = true
        finished(next)
    }

    function move(index, by) {
        const to = index + by
        if (to < 0 || to >= order.length) return
        const next = order.slice()
        next.splice(to, 0, next.splice(index, 1)[0])
        backend.setPriority(status.profile, JSON.stringify(next))
    }

    function addChat() {
        const label = newName.text.trim()
        const program = newProgram.text.trim()
        if (label === "" || program === "") {
            applicationWindow().showPassiveNotification("Give the chat a name and the program it runs as")
            return
        }
        backend.addApp(label, "chat", program, "", "")
        newName.text = ""
        newProgram.text = ""
    }

    // The talk key. If a hotkey already talks to that chat it is changed, otherwise one is added.
    function saveKey() {
        const chat = talkChat.currentValue
        const key = keyField.text.trim()
        if (!chat || key === "") return
        const app = status.apps.find(a => a.id === chat)
        const existing = (status.hotkeys || []).find(h => h.kind === "talk-to" && h.target === chat)
        const form = {
            label: existing ? existing.label : "Talk to " + (app ? app.label : chat),
            mode: talkMode.currentValue,
            trigger: key,
            kind: "talk-to",
            target: chat,
            rpc: existing ? existing.rpc : true
        }
        if (existing) backend.editHotkey(existing.id, JSON.stringify(form))
        else backend.addHotkey(JSON.stringify(form))
    }

    // Show the key a chat already has, so the step edits it instead of looking empty.
    function loadKey() {
        const chat = talkChat.currentValue
        const existing = (status && status.hotkeys || []).find(h => h.kind === "talk-to" && h.target === chat)
        keyField.text = existing ? existing.trigger : ""
        talkMode.currentIndex = existing && existing.mode === "toggle" ? 1 : 0
    }

    onStepChanged: if (step === 1) loadKey()

    function next() {
        if (step === 1) saveKey()
        if (step < lastStep) step++
        else end(tuneAfter ? "speech" : "now")
    }

    // `--selftest-setup` makes the calls a person makes: adds a chat, moves one, sets the key,
    // finishes without tuning. The tests then read the config file.
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-setup") >= 0
        interval: 1500
        onTriggered: {
            newName.text = "TeamSpeak"
            newProgram.text = "ts3client_linux_amd64"
            page.addChat()
            page.step = 1
        }
    }
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-setup") >= 0
        interval: 3000
        onTriggered: {
            page.move(page.order.length - 1, -1)
            talkChat.currentIndex = Math.max(0, talkChat.indexOfValue("teamspeak"))
            talkMode.currentIndex = 1
            keyField.text = "Ctrl+F7"
            page.tuneAfter = false
            page.next()
            console.log("setup: chats " + page.order.join(",") + "; saved key for " + talkChat.currentValue)
            page.next()
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Kirigami.Units.largeSpacing

        QQC2.Label {
            text: "Step " + (page.step + 1) + " of " + (page.lastStep + 1)
            color: Kirigami.Theme.disabledTextColor
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.backend.connected
            type: Kirigami.MessageType.Warning
            text: "The Priority Audio Mixer daemon (pamd) is not running, so nothing here can be saved yet. Start it, or skip the setup and come back from Settings."
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: page.step

            // ---- 1. Voice chats ------------------------------------------------------------
            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing
                Kirigami.Heading { level: 2; text: "Which voice chats do you use?" }
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    text: "Put the chat you most want to hear first. While someone in a chat is speaking, the chats below it are turned down, and so are games and media."
                }
                Repeater {
                    model: page.chatApps
                    delegate: RowLayout {
                        id: chatRow
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing
                        QQC2.Label { text: (chatRow.index + 1) + "."; Layout.preferredWidth: Kirigami.Units.gridUnit * 1.5 }
                        Kirigami.Icon {
                            source: chatRow.modelData.icon || "audio-headset"
                            Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                            Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            QQC2.Label { text: chatRow.modelData.label; font.bold: true }
                            QQC2.Label {
                                text: chatRow.modelData.running ? "Running now" : "Not running"
                                color: chatRow.modelData.running ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.disabledTextColor
                            }
                        }
                        QQC2.ToolButton {
                            icon.name: "go-up"
                            text: "Move up"
                            display: QQC2.AbstractButton.IconOnly
                            enabled: chatRow.index > 0 && page.backend.connected
                            onClicked: page.move(chatRow.index, -1)
                        }
                        QQC2.ToolButton {
                            icon.name: "go-down"
                            text: "Move down"
                            display: QQC2.AbstractButton.IconOnly
                            enabled: chatRow.index < page.order.length - 1 && page.backend.connected
                            onClicked: page.move(chatRow.index, 1)
                        }
                        QQC2.ToolButton {
                            icon.name: "edit-delete"
                            text: "I do not use this"
                            display: QQC2.AbstractButton.IconOnly
                            enabled: page.backend.connected
                            QQC2.ToolTip.visible: hovered
                            QQC2.ToolTip.text: "I do not use " + chatRow.modelData.label
                            onClicked: page.backend.removeApp(chatRow.modelData.id)
                        }
                    }
                }
                Kirigami.Separator { Layout.fillWidth: true }
                QQC2.Label { text: "Another chat app:" }
                RowLayout {
                    Layout.fillWidth: true
                    QQC2.TextField { id: newName; placeholderText: "Name, for example TeamSpeak"; Layout.fillWidth: true }
                    QQC2.TextField { id: newProgram; placeholderText: "Program, for example ts3client_linux_amd64"; Layout.fillWidth: true; onAccepted: page.addChat() }
                    QQC2.Button { text: "Add"; icon.name: "list-add"; enabled: page.backend.connected; onClicked: page.addChat() }
                }
                Item { Layout.fillHeight: true }
            }

            // ---- 2. Talk key ---------------------------------------------------------------
            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing
                Kirigami.Heading { level: 2; text: "Which key do you hold to talk?" }
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    text: "While you hold it, your microphone goes to this chat and no other. You can leave it empty and add keys later on the Hotkeys page."
                }
                Kirigami.FormLayout {
                    Layout.fillWidth: true
                    QQC2.ComboBox {
                        id: talkChat
                        Kirigami.FormData.label: "Talk to:"
                        textRole: "text"
                        valueRole: "value"
                        model: page.chatApps.map(a => ({ text: a.label, value: a.id }))
                        implicitContentWidthPolicy: QQC2.ComboBox.WidestText
                        onActivated: page.loadKey()
                    }
                    QQC2.ComboBox {
                        id: talkMode
                        Kirigami.FormData.label: "The key is:"
                        textRole: "text"
                        valueRole: "value"
                        model: [
                            { text: "Held down while you talk", value: "hold" },
                            { text: "Pressed once to switch on and off", value: "toggle" }
                        ]
                        implicitContentWidthPolicy: QQC2.ComboBox.WidestText
                    }
                    RowLayout {
                        Kirigami.FormData.label: "Key:"
                        QQC2.TextField {
                            id: keyField
                            placeholderText: "F9, or Ctrl+Shift+F10"
                            Layout.minimumWidth: Kirigami.Units.gridUnit * 10
                        }
                        QQC2.Button {
                            text: page.capturing ? "Press the key…" : "Press a key"
                            icon.name: "input-keyboard"
                            checkable: true
                            checked: page.capturing
                            onClicked: {
                                page.capturing = !page.capturing
                                if (page.capturing) catcher.forceActiveFocus()
                            }
                            Item {
                                id: catcher
                                focus: page.capturing
                                Keys.onPressed: (event) => {
                                    const chord = Format.chordFromKey(event.key, event.modifiers)
                                    event.accepted = true
                                    if (chord !== "") {
                                        keyField.text = chord
                                        page.capturing = false
                                    }
                                }
                            }
                        }
                    }
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    color: Kirigami.Theme.disabledTextColor
                    text: "This is the key asked for. On Plasma the desktop decides which key it really gives, and the Hotkeys page shows it."
                }
                Item { Layout.fillHeight: true }
            }

            // ---- 3. Speech detection -------------------------------------------------------
            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing
                Kirigami.Heading { level: 2; text: "Teach it what speech sounds like" }
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    text: "Priority Audio Mixer decides someone is speaking when a chat gets louder than a threshold. The defaults suit most setups, but a quiet recording of the room and a few seconds of your own voice let it pick the numbers for you."
                }
                QQC2.CheckBox {
                    text: "Tune it for me when I finish (needs a chat connected to a voice channel)"
                    checked: page.tuneAfter
                    onToggled: page.tuneAfter = checked
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    color: Kirigami.Theme.disabledTextColor
                    text: "This opens the Speech detection page, where you can also drag the lines yourself. Nothing is changed until you accept what it suggests."
                }
                Item { Layout.fillHeight: true }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            QQC2.Button {
                text: "Skip setup"
                flat: true
                onClicked: page.end("now")
            }
            Item { Layout.fillWidth: true }
            QQC2.Button {
                text: "Back"
                icon.name: "go-previous"
                enabled: page.step > 0
                onClicked: page.step--
            }
            QQC2.Button {
                text: page.step === page.lastStep ? "Finish" : "Next"
                icon.name: page.step === page.lastStep ? "dialog-ok" : "go-next"
                highlighted: true
                onClicked: page.next()
            }
        }
    }
}
