import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// How far other sound is lowered while a chat speaks, and how fast. These belong to the profile
// in effect. Each slider saves when it is let go.
Kirigami.ScrollablePage {
    id: page

    required property var backend
    objectName: "duckingPage"
    title: "Ducking"

    readonly property var status: applicationWindow().status
    readonly property string profileId: status ? status.profile : ""
    readonly property var ducking: status ? status.ducking : null
    readonly property var cues: status ? status.cues : null

    function saveLevel(key, value) {
        backend.setField(profileId, key, value.toFixed(2))
    }

    // `--selftest-duck` saves what letting go of a slider saves, for the tests that then read the
    // config file.
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-duck") >= 0
        interval: 1500
        onTriggered: {
            page.saveLevel("duck.game", 0.25)
            page.saveLevel("duck.media", 0.05)
            page.saveLevel("duck.chat", 0.8)
        }
    }

    // One row: a slider from nearly silent to untouched, with what it means beside it.
    component LevelRow: RowLayout {
        id: row
        required property string title
        required property string detail
        required property string key
        required property real current

        Layout.fillWidth: true
        spacing: Kirigami.Units.largeSpacing

        ColumnLayout {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 14
            spacing: 0
            QQC2.Label {
                text: row.title
                font.bold: true
            }
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                text: row.detail
            }
        }
        QQC2.Slider {
            id: slider
            Layout.fillWidth: true
            // Never fully silent: the daemon refuses 0, so a ducked app can always be heard faintly.
            from: 0.05
            to: 1
            stepSize: 0.05
            enabled: page.ducking !== null
            // What the daemon has, except while it is being dragged.
            Binding on value { value: row.current; when: !slider.pressed }
            onPressedChanged: {
                if (!pressed) page.saveLevel(row.key, value)
            }
        }
        QQC2.Label {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 3
            horizontalAlignment: Text.AlignRight
            text: Math.round(slider.value * 100) + "%"
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing * 2

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            text: "While a voice chat is speaking, other sound is lowered to the share of its normal volume set here. 100% leaves it alone, and the lowest, 5%, is barely audible. Ducking never mutes. These settings belong to " + Format.profileName(page.status) + "."
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.backend.connected
            type: Kirigami.MessageType.Warning
            text: "The Priority Audio Mixer daemon (pamd) is not running, so these cannot be changed."
        }

        LevelRow {
            title: "Lower voice chats to"
            detail: "A chat that ranks below the one speaking."
            key: "duck.chat"
            current: page.ducking ? page.ducking.chat : 0.5
        }
        LevelRow {
            title: "Lower games to"
            detail: "Every game, while a voice chat is speaking."
            key: "duck.game"
            current: page.ducking ? page.ducking.game : 0.5
        }
        LevelRow {
            title: "Lower media to"
            detail: "Music, video and anything else you have filed as media."
            key: "duck.media"
            current: page.ducking ? page.ducking.media : 0.5
        }

        Kirigami.FormLayout {
            Layout.fillWidth: true
            QQC2.CheckBox {
                id: cueBox
                Kirigami.FormData.label: "Microphone beep:"
                text: "Beep when the microphone moves to another chat"
                enabled: page.cues !== null
                onToggled: page.backend.setCues("enabled", checked ? "true" : "false")
                Binding on checked { value: page.cues ? page.cues.enabled : true; when: !cueBox.pressed }
            }
            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                text: "A short beep when you press or let go of a talk key. It is higher for the chat first in the priority list and lower for the next, so you can tell which has you without looking. It applies to every profile."
            }
            RowLayout {
                Kirigami.FormData.label: "Beep volume:"
                enabled: page.cues !== null && page.cues.enabled
                QQC2.Slider {
                    id: cueVolume
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 12
                    from: 0.05
                    to: 1
                    stepSize: 0.05
                    Binding on value { value: page.cues ? page.cues.volume : 0.3; when: !cueVolume.pressed }
                    onPressedChanged: {
                        if (!pressed) page.backend.setCues("volume", value.toFixed(2))
                    }
                }
                QQC2.Label { text: Math.round(cueVolume.value * 100) + "%" }
            }
            QQC2.CheckBox {
                id: osdBox
                Kirigami.FormData.label: "On-screen message:"
                text: "Also show the chat's name on screen (Plasma)"
                enabled: page.cues !== null && page.cues.enabled
                onToggled: page.backend.setCues("osd", checked ? "true" : "false")
                Binding on checked { value: page.cues ? page.cues.osd : true; when: !osdBox.pressed }
            }
            QQC2.SpinBox {
                id: attackBox
                Kirigami.FormData.label: "Lower over:"
                from: 10
                to: 5000
                stepSize: 10
                editable: true
                textFromValue: (v) => v + " ms"
                valueFromText: (t) => parseInt(t)
                onValueModified: page.backend.setField(page.profileId, "attack_ms", String(value))
                Binding on value { value: page.ducking ? page.ducking.attack_ms : 100; when: !attackBox.activeFocus }
            }
            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                text: "How quickly the sound drops when someone starts speaking. Short is abrupt; long lets the first words through at full volume."
            }
            QQC2.SpinBox {
                id: releaseBox
                Kirigami.FormData.label: "Bring back over:"
                from: 10
                to: 5000
                stepSize: 10
                editable: true
                textFromValue: (v) => v + " ms"
                valueFromText: (t) => parseInt(t)
                onValueModified: page.backend.setField(page.profileId, "release_ms", String(value))
                Binding on value { value: page.ducking ? page.ducking.release_ms : 500; when: !releaseBox.activeFocus }
            }
            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                text: "How gradually the sound comes back once speech has ended and the hold time has passed. Set the hold time on the Speech detection page."
            }
        }
    }
}
