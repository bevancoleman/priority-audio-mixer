import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// The keys that talk to a chat, mute everything or switch profile. The key a hotkey asks for is
// only a request: on Wayland the desktop decides which key it really gets, and that is shown
// here too. Changes apply at once, with no restart.
Kirigami.ScrollablePage {
    id: page

    required property var backend
    objectName: "hotkeysPage"
    title: "Hotkeys"

    readonly property var status: applicationWindow().status
    readonly property var hotkeys: status && status.hotkeys ? status.hotkeys : []
    readonly property var chats: status ? status.apps.filter(a => a.role === "chat") : []
    readonly property var profiles: status && status.profiles ? status.profiles : []

    // "" while adding a new one, else the id being edited.
    property string editId: ""

    function openDialog(hotkey) {
        editId = hotkey ? hotkey.id : ""
        nameField.text = hotkey ? hotkey.label : ""
        modeBox.currentIndex = hotkey && hotkey.mode === "toggle" ? 1 : 0
        const kinds = ["talk-to", "mute-all", "profile"]
        kindBox.currentIndex = hotkey ? Math.max(0, kinds.indexOf(hotkey.kind)) : 0
        rpcBox.checked = hotkey ? hotkey.rpc : true
        keyField.text = hotkey ? hotkey.trigger : ""
        page.pendingTarget = hotkey ? hotkey.target : ""
        page.capturing = false
        selectTarget()
        hotkeyDialog.open()
        nameField.forceActiveFocus()
    }

    // The target to select once the box's model has been filled.
    property string pendingTarget: ""

    // Select the target being edited, or the first one. Called when the dialog opens and again
    // when the list of targets changes (a different kind of hotkey has different ones).
    function selectTarget() {
        const at = targetBox.indexOfValue(page.pendingTarget)
        targetBox.currentIndex = at >= 0 ? at : 0
    }
    property bool capturing: false

    function form() {
        const kind = kindBox.currentValue
        return JSON.stringify({
            label: nameField.text.trim(),
            mode: modeBox.currentValue,
            trigger: keyField.text.trim(),
            kind: kind,
            target: kind === "mute-all" ? "" : targetBox.currentValue ?? "",
            rpc: kind === "talk-to" && rpcBox.checked
        })
    }

    function save() {
        if (nameField.text.trim() === "") {
            applicationWindow().showPassiveNotification("A hotkey needs a name")
            return
        }
        if (editId === "") page.backend.addHotkey(form())
        else page.backend.editHotkey(editId, form())
    }

    // `--selftest-hotkeys` drives the same calls the dialog does, for the tests that then read
    // the config file: it checks the chord text, edits one hotkey, adds one and removes one.
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-hotkeys") >= 0
        interval: 1500
        onTriggered: {
            const keys = [
                [Qt.Key_F9, Qt.NoModifier], [Qt.Key_K, Qt.ControlModifier | Qt.ShiftModifier],
                [Qt.Key_5, Qt.AltModifier], [Qt.Key_PageUp, Qt.NoModifier],
                [Qt.Key_Shift, Qt.ShiftModifier], [Qt.Key_Eacute, Qt.NoModifier]
            ]
            console.log("chords: " + keys.map(k => "[" + Format.chordFromKey(k[0], k[1]) + "]").join(" "))
            const first = page.hotkeys[0]
            page.openDialog(first)
            console.log("target kept: " + targetBox.currentValue)
            nameField.text = "Talk to Mumble (edited)"
            keyField.text = "Ctrl+F9"
            modeBox.currentIndex = 1
            page.save()
            hotkeyDialog.close()
            page.openDialog(null)
            nameField.text = "Mute everything"
            kindBox.currentIndex = 1
            keyField.text = "F6"
            page.save()
            hotkeyDialog.close()
        }
    }
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-hotkeys") >= 0
        interval: 3500
        onTriggered: {
            const added = page.hotkeys.find(h => h.label === "Mute everything")
            console.log("added: " + (added ? added.id + " " + added.backend : "missing"))
            if (added) page.backend.removeHotkey(added.id)
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            text: "The keys that talk to a voice chat, mute every chat, or switch profile. The key is a request: Plasma decides which key it really gives, and it is shown under each hotkey. Changes apply at once."
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.backend.connected
            type: Kirigami.MessageType.Warning
            text: "The Priority Audio Mixer daemon (pamd) is not running, so hotkeys cannot be changed."
        }

        RowLayout {
            spacing: Kirigami.Units.smallSpacing
            QQC2.Button {
                text: "Add a hotkey"
                icon.name: "list-add"
                enabled: page.backend.connected
                onClicked: page.openDialog(null)
            }
            QQC2.Button {
                text: "Plasma's shortcut settings"
                icon.name: "preferences-desktop-keyboard-shortcut"
                onClicked: {
                    const why = page.backend.openShortcutSettings()
                    if (why !== "") applicationWindow().showPassiveNotification(why)
                }
            }
        }

        QQC2.Label {
            visible: page.hotkeys.length === 0
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            color: Kirigami.Theme.disabledTextColor
            text: "No hotkeys yet. Add one to talk to a chat with a key."
        }

        Repeater {
            model: page.hotkeys
            delegate: Rectangle {
                id: card
                required property var modelData
                Layout.fillWidth: true
                Layout.preferredHeight: row.implicitHeight + Kirigami.Units.largeSpacing * 2
                radius: Kirigami.Units.cornerRadius
                Kirigami.Theme.colorSet: Kirigami.Theme.View
                Kirigami.Theme.inherit: false
                color: Kirigami.Theme.backgroundColor
                border.width: modelData.active ? 2 : 1
                border.color: modelData.active ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.2)

                RowLayout {
                    id: row
                    anchors.fill: parent
                    anchors.margins: Kirigami.Units.largeSpacing
                    spacing: Kirigami.Units.largeSpacing

                    // The key, as a cap.
                    Rectangle {
                        Layout.preferredWidth: Math.max(Kirigami.Units.gridUnit * 5, keyLabel.implicitWidth + Kirigami.Units.largeSpacing * 2)
                        Layout.preferredHeight: Kirigami.Units.gridUnit * 2.4
                        radius: Kirigami.Units.cornerRadius
                        color: Qt.alpha(Kirigami.Theme.textColor, 0.08)
                        border.width: 1
                        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.25)
                        QQC2.Label {
                            id: keyLabel
                            anchors.centerIn: parent
                            font.bold: true
                            text: card.modelData.trigger === "" ? "no key" : card.modelData.trigger
                            opacity: card.modelData.trigger === "" ? 0.6 : 1
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        QQC2.Label {
                            text: card.modelData.label
                            font.bold: true
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        QQC2.Label {
                            text: Format.hotkeyDoes(card.modelData, page.status)
                            color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        QQC2.Label {
                            text: Format.hotkeyState(card.modelData)
                                + (card.modelData.trigger !== "" && !card.modelData.fired && card.modelData.backend !== "pending"
                                   ? ". Not pressed yet." : "")
                            color: card.modelData.backend === "invalid" || card.modelData.backend === "none"
                                ? Kirigami.Theme.negativeTextColor
                                : (card.modelData.bound !== "" && card.modelData.bound.toLowerCase() !== card.modelData.trigger.toLowerCase()
                                   ? Kirigami.Theme.neutralTextColor : Qt.alpha(Kirigami.Theme.textColor, 0.7))
                            wrapMode: Text.WordWrap
                            Layout.fillWidth: true
                        }
                    }

                    QQC2.Button {
                        text: "Edit"
                        icon.name: "document-edit"
                        enabled: page.backend.connected
                        onClicked: page.openDialog(card.modelData)
                    }
                    QQC2.ToolButton {
                        icon.name: "edit-delete"
                        display: QQC2.AbstractButton.IconOnly
                        text: "Remove"
                        enabled: page.backend.connected
                        QQC2.ToolTip.visible: hovered
                        QQC2.ToolTip.text: "Remove this hotkey"
                        onClicked: page.backend.removeHotkey(card.modelData.id)
                    }
                }
            }
        }
    }

    Kirigami.Dialog {
        id: hotkeyDialog
        title: page.editId === "" ? "Add a hotkey" : "Edit hotkey"
        standardButtons: Kirigami.Dialog.Save | Kirigami.Dialog.Cancel
        onAccepted: page.save()

        Kirigami.FormLayout {
            QQC2.TextField {
                id: nameField
                Kirigami.FormData.label: "Name:"
                placeholderText: "Talk to Mumble"
                Layout.minimumWidth: Kirigami.Units.gridUnit * 18
            }
            QQC2.ComboBox {
                id: kindBox
                Kirigami.FormData.label: "It will:"
                textRole: "text"
                valueRole: "value"
                model: [
                    { text: "Talk to a voice chat", value: "talk-to" },
                    { text: "Mute every chat", value: "mute-all" },
                    { text: "Switch profile", value: "profile" }
                ]
                implicitContentWidthPolicy: QQC2.ComboBox.WidestText
                // Another kind has other targets, so the old choice no longer applies.
                onActivated: page.pendingTarget = ""
            }
            QQC2.ComboBox {
                id: targetBox
                Kirigami.FormData.label: kindBox.currentValue === "profile" ? "Profile:" : "Chat:"
                visible: kindBox.currentValue !== "mute-all"
                textRole: "text"
                valueRole: "value"
                model: kindBox.currentValue === "profile"
                    ? page.profiles.map(p => ({ text: p.label, value: p.id }))
                    : page.chats.map(c => ({ text: c.label, value: c.id }))
                implicitContentWidthPolicy: QQC2.ComboBox.WidestText
                onModelChanged: Qt.callLater(page.selectTarget)
                // A target the user picked is not undone when the list refreshes.
                onActivated: page.pendingTarget = currentValue ?? ""
            }
            QQC2.ComboBox {
                id: modeBox
                Kirigami.FormData.label: "The key is:"
                textRole: "text"
                valueRole: "value"
                model: [
                    { text: "Held down while you talk", value: "hold" },
                    { text: "Pressed once to switch on and off", value: "toggle" }
                ]
                implicitContentWidthPolicy: QQC2.ComboBox.WidestText
            }
            QQC2.CheckBox {
                id: rpcBox
                Kirigami.FormData.label: "Mumble:"
                visible: kindBox.currentValue === "talk-to"
                text: "Also tell the chat to transmit (needs Mumble 1.3 or newer)"
            }
            RowLayout {
                Kirigami.FormData.label: "Key:"
                QQC2.TextField {
                    id: keyField
                    placeholderText: "F9, or Ctrl+Shift+F10"
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 10
                }
                QQC2.Button {
                    id: captureButton
                    text: page.capturing ? "Press the key…" : "Press a key"
                    icon.name: "input-keyboard"
                    checkable: true
                    checked: page.capturing
                    onClicked: {
                        page.capturing = !page.capturing
                        if (page.capturing) catcher.forceActiveFocus()
                    }
                    // Takes the next key press, whatever it is.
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
                QQC2.ToolButton {
                    icon.name: "edit-clear"
                    display: QQC2.AbstractButton.IconOnly
                    text: "No key"
                    onClicked: keyField.text = ""
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.text: "Leave it without a key for now"
                }
            }
            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 22
                wrapMode: Text.WordWrap
                color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                text: "This is the key asked for. Plasma decides which key it really gives, and shows it on the card. Keys that carry on to the chat's own function work through the keyboard directly, which needs the input group."
            }
        }
    }
}
