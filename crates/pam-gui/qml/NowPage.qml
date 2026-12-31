import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    id: page
    property int startCheckMs: 4000

    required property var backend
    // What the daemon says, parsed once by the window.
    readonly property var status: applicationWindow().status
    readonly property var findings: applicationWindow().findings
    // Peak level of each chat, 0 to 1, while this page asks the daemon for it.
    readonly property var levels: applicationWindow().levels

    title: "Mixer"

    readonly property real cardHeight: Kirigami.Units.gridUnit * 4.5
    readonly property real cardSpacing: Kirigami.Units.smallSpacing * 2

    // The rows are keyed by app id and only rebuilt when the set or order changes, so a poll
    // that changes a level just updates the existing cards instead of recreating them.
    property var chatIds: []
    // Games and media that are running get a full card. The rest are listed small below them.
    property var gameLive: []
    property var gameIdle: []
    property var mediaLive: []
    property var mediaIdle: []
    // Streams nothing claims. A daemon from before this existed does not send them.
    readonly property var others: status && status.others ? status.others : []
    // An unclaimed app is being dragged towards a role.
    property bool draggingOther: false
    onStatusChanged: {
        const apps = Format.orderedApps(status)
        const chats = apps.filter(a => a.role === "chat").map(a => a.id)
        if (chats.join("|") !== chatIds.join("|")) chatIds = chats
        const same = (a, b) => a.join("|") === b.join("|")
        const split = role => apps.filter(a => a.role === role)
        const live = role => split(role).filter(a => a.running).map(a => a.id)
        const idle = role => split(role).filter(a => !a.running).map(a => a.id)
        if (!same(live("game"), gameLive)) gameLive = live("game")
        if (!same(idle("game"), gameIdle)) gameIdle = idle("game")
        if (!same(live("media"), mediaLive)) mediaLive = live("media")
        if (!same(idle("media"), mediaIdle)) mediaIdle = idle("media")
    }

    // The frame that shows a section is a place to drop on, while an unclaimed app is dragged.
    component DropFrame: Rectangle {
        anchors.fill: parent
        anchors.margins: -Kirigami.Units.smallSpacing
        z: -1
        radius: Kirigami.Units.cornerRadius
        color: page.draggingOther ? Qt.alpha(Kirigami.Theme.highlightColor, 0.12) : "transparent"
        border.width: page.draggingOther ? 2 : 0
        border.color: Kirigami.Theme.highlightColor
        Behavior on color { ColorAnimation { duration: 120 } }
    }

    // The three areas an unclaimed app can be dropped on, as items.
    function areaFor(role) {
        return role === "chat" ? chatArea : (role === "game" ? roleAreas.itemAt(0) : roleAreas.itemAt(1))
    }

    function appById(id) {
        return status ? status.apps.find(a => a.id === id) : undefined
    }

    function roleIcon(app) {
        return { chat: "audio-headset", game: "applications-games", media: "multimedia-player" }[app.role]
            || "audio-card"
    }

    // `--selftest-persist` makes the calls a person makes with the mouse: move the first chat
    // down one place (what a drag or "Move down" does) and pick the other profile in the box.
    // The tests then restart the daemon and look at what came back.
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-persist") >= 0
        interval: 2000
        onTriggered: {
            page.moveChat(page.chatIds[0], 1)
            const other = page.status.profiles.find(p => p.id !== page.status.profile)
            if (other) page.backend.setProfile(other.id)
            console.log("selftest-persist: moved, and chose " + (other ? other.id : "nothing"))
        }
    }

    // `--selftest-alone` makes the call the menu item makes, then reports what the window sees.
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-alone") >= 0
        interval: 1500
        onTriggered: {
            page.backend.leaveAlone(page.status.profile, "music", true)
            reportAlone.start()
        }
    }
    Timer {
        id: reportAlone
        interval: 1000
        onTriggered: console.log("alone: " + JSON.stringify(page.status.leave_alone) + " music=" + page.isAlone("music"))
    }

    // Whether the profile in effect leaves this app alone (never turns it down).
    function isAlone(id) {
        return !!status && (status.leave_alone || []).indexOf(id) >= 0
    }

    // Move a chat to a new place in the voice order.
    function moveChat(id, to) {
        const order = chatIds.slice()
        const from = order.indexOf(id)
        if (from < 0 || to < 0 || to >= order.length || to === from) return
        order.splice(to, 0, order.splice(from, 1)[0])
        backend.setPriority(status.profile, JSON.stringify(order))
    }

    // Only warnings and errors interrupt the page; the rest live on the setup page.
    readonly property var problems: findings
        .filter(f => f.severity === "warn" || f.severity === "error")
        .sort((a, b) => (b.severity === "error" ? 1 : 0) - (a.severity === "error" ? 1 : 0))

    // The meters need the daemon's level signal, which it only sends to someone who asked.
    Timer {
        interval: 20000
        repeat: true
        running: page.backend.connected
        triggeredOnStart: true
        onTriggered: page.backend.watchLevels(true)
    }
    Component.onDestruction: backend.watchLevels(false)

    actions: [
        Kirigami.Action {
            text: page.status && page.status.paused ? "Resume the mixer" : "Pause the mixer"
            icon.name: page.status && page.status.paused ? "media-playback-start" : "media-playback-pause"
            enabled: page.status !== null
            onTriggered: page.backend.setPaused(!page.status.paused)
        }
    ]

    header: QQC2.ToolBar {
        visible: page.status !== null
        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing
            Item { implicitWidth: Kirigami.Units.smallSpacing }
            QQC2.Label { text: "Profile" }
            QQC2.ComboBox {
                // As wide as the longest profile name, so the list shows every name in full.
                implicitContentWidthPolicy: QQC2.ComboBox.WidestText
                model: page.status ? page.status.profiles : []
                textRole: "label"
                currentIndex: page.status ? page.status.profiles.findIndex(p => p.id === page.status.profile) : -1
                onActivated: index => page.backend.setProfile(page.status.profiles[index].id)
            }
            QQC2.ToolButton {
                text: "Profiles"
                icon.name: "configure"
                onClicked: profileMenu.popup()
                QQC2.Menu {
                    id: profileMenu
                    QQC2.MenuItem { text: "New profile…"; onTriggered: page.askName("new") }
                    QQC2.MenuItem { text: "Copy this profile…"; onTriggered: page.askName("copy") }
                    QQC2.MenuItem { text: "Rename this profile…"; onTriggered: page.askName("rename") }
                    QQC2.MenuSeparator {}
                    QQC2.MenuItem { text: "Delete this profile…"; onTriggered: deleteDialog.open() }
                }
            }
            Item { Layout.fillWidth: true }
        }
    }

    // What the name dialog is for: "new", "copy" or "rename".
    property string nameFor: "new"
    readonly property var currentProfile: status ? status.profiles.find(p => p.id === status.profile) : undefined

    function askName(what) {
        nameFor = what
        nameField.text = what === "new" ? "" : (what === "copy" ? currentProfile.label + " copy" : currentProfile.label)
        nameDialog.open()
        nameField.forceActiveFocus()
        nameField.selectAll()
    }

    Kirigami.PromptDialog {
        id: nameDialog
        title: page.nameFor === "new" ? "New profile" : page.nameFor === "copy" ? "Copy this profile" : "Rename this profile"
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onAccepted: {
            const name = nameField.text.trim()
            if (name === "") return
            if (page.nameFor === "new") page.backend.addProfile(name)
            else if (page.nameFor === "copy") page.backend.cloneProfile(page.status.profile, name)
            else page.backend.renameProfile(page.status.profile, name)
        }
        QQC2.TextField {
            id: nameField
            placeholderText: "Name"
            onAccepted: nameDialog.accept()
        }
    }

    // Edit an app: its name, its role, and what it is recognised by.
    property string editId: ""
    // The app has a rule the window cannot show as one field (several entries, or real regex), so
    // that rule is left exactly as it is.
    property bool editCustom: false
    readonly property var editing: editId !== "" ? appById(editId) : undefined

    function askEditApp(id) {
        const app = appById(id)
        if (!app) return
        editId = id
        editCustom = app.match_by === ""
        editLabel.text = app.label
        editRole.currentIndex = Math.max(0, editRole.indexOfValue(app.role))
        editBy.currentIndex = Math.max(0, editBy.indexOfValue(app.match_by === "" ? "binary" : app.match_by))
        editValue.text = app.match_value
        editDialog.open()
        editLabel.forceActiveFocus()
        editLabel.selectAll()
    }

    Kirigami.PromptDialog {
        id: editDialog
        title: "Edit " + (page.editing ? page.editing.label : "app")
        standardButtons: Kirigami.Dialog.Save | Kirigami.Dialog.Cancel
        onAccepted: {
            const app = page.editing
            if (!app) return
            const label = editLabel.text.trim()
            if (label === "") {
                Kirigami.ApplicationWindow.window.showPassiveNotification("An app needs a name")
                return
            }
            let by = "", value = ""
            if (!page.editCustom) {
                by = editBy.currentValue
                value = editValue.text.trim()
                if (value === "") {
                    Kirigami.ApplicationWindow.window.showPassiveNotification("Say what to recognise it by")
                    return
                }
                // Unchanged: send nothing, so the rule is not rewritten for nothing.
                if (by === app.match_by && value === app.match_value) { by = ""; value = "" }
            }
            page.backend.editApp(app.id, label, editRole.currentValue,
                                 by === "binary" ? value : "", by === "name" ? value : "", by === "flatpak" ? value : "")
        }
        Kirigami.FormLayout {
            QQC2.TextField {
                id: editLabel
                Kirigami.FormData.label: "Name:"
                placeholderText: "Name"
                Layout.minimumWidth: Kirigami.Units.gridUnit * 16
            }
            QQC2.ComboBox {
                id: editRole
                Kirigami.FormData.label: "Treat it as:"
                textRole: "text"
                valueRole: "value"
                model: [
                    { text: "A voice chat", value: "chat" },
                    { text: "A game", value: "game" },
                    { text: "Media", value: "media" }
                ]
                implicitContentWidthPolicy: QQC2.ComboBox.WidestText
            }
            QQC2.ComboBox {
                id: editBy
                Kirigami.FormData.label: "Recognise it by:"
                visible: !page.editCustom
                textRole: "text"
                valueRole: "value"
                model: [
                    { text: "Its program", value: "binary" },
                    { text: "Its Flatpak app id", value: "flatpak" },
                    { text: "Its stream name", value: "name" }
                ]
                implicitContentWidthPolicy: QQC2.ComboBox.WidestText
            }
            QQC2.TextField {
                id: editValue
                visible: !page.editCustom
                Kirigami.FormData.label: "Exactly:"
                placeholderText: "For example firefox"
                onAccepted: editDialog.accept()
            }
            QQC2.Label {
                visible: page.editCustom
                Kirigami.FormData.label: "Recognised by:"
                Layout.maximumWidth: Kirigami.Units.gridUnit * 18
                wrapMode: Text.WordWrap
                text: "A rule written in the config file. Editing the name or role leaves it as it is."
            }
        }
    }

    // `--selftest-edit g1` drives the edit dialog as a person would: open it on that app, rename it,
    // move it to Media and save. For the tests, which then read the config file.
    Timer {
        readonly property int at: Qt.application.arguments.indexOf("--selftest-edit")
        running: at >= 0
        interval: 1500
        onTriggered: {
            page.askEditApp(Qt.application.arguments[at + 1])
            editLabel.text = "Renamed by the test"
            editRole.currentIndex = editRole.indexOfValue("media")
            // With --screenshot it stays open, and its picture is saved next to the page's.
            const shot = Qt.application.arguments.indexOf("--screenshot")
            if (shot < 0) editDialog.accept()
            else dialogShot.start()
        }
    }

    Timer {
        id: dialogShot
        interval: 800
        onTriggered: {
            const path = Qt.application.arguments[Qt.application.arguments.indexOf("--screenshot") + 1]
            editDialog.contentItem.grabToImage(function (r) {
                console.log("dialog " + (r.saveToFile(path.replace(/\.png$/, "") + "-dialog.png") ? "saved" : "FAILED"))
            })
        }
    }

    Kirigami.PromptDialog {
        id: deleteDialog
        title: "Delete this profile?"
        subtitle: page.currentProfile ? "“" + page.currentProfile.label + "” will be removed. Its priority order and duck levels are lost." : ""
        standardButtons: Kirigami.Dialog.Yes | Kirigami.Dialog.No
        onAccepted: page.backend.deleteProfile(page.status.profile)
    }

    // Ticked means the profile in effect never turns this app down. The same setting as "Leave alone
    // in this profile" in the card's menu, but where it can be seen.
    component LeaveAloneButton: QQC2.ToolButton {
        id: alone
        required property string appId
        property bool compact: false
        readonly property bool isAlone: page.isAlone(appId)
        objectName: "leaveAlone-" + appId
        text: compact ? "" : "Leave alone"
        icon.name: isAlone ? "object-locked" : "object-unlocked"
        display: compact ? QQC2.AbstractButton.IconOnly : QQC2.AbstractButton.TextBesideIcon
        checkable: true
        checked: isAlone
        onClicked: {
            page.backend.leaveAlone(page.status.profile, appId, checked)
            // Follow the daemon's answer, not the click, so the button cannot disagree with the card.
            checked = Qt.binding(() => alone.isAlone)
        }
        QQC2.ToolTip.visible: hovered
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        QQC2.ToolTip.text: isAlone
            ? "This app is never turned down in this profile. Click to let it be turned down."
            : "Never turn this app down in this profile."
    }

    // An app's volume. The coloured fill is the volume it is at now. The handle is its own
    // volume, the one it goes back to when nothing ducks it, and is what dragging sets.
    component VolumeSlider: QQC2.Slider {
        id: slider
        required property string appId
        required property var app
        readonly property bool playing: !!app && app.streams > 0
        // A daemon from before this cannot be asked to set it.
        readonly property bool settable: playing && (app.own_volume ?? null) !== null
        // Where it would be turned down to when a higher chat speaks, or -1 if it never is:
        // the top chat, an app left alone, or while the mixer is paused.
        readonly property real duckedAt: {
            const levels = page.status ? page.status.ducking : undefined
            if (!settable || !levels || page.status.paused) return -1
            if (page.isAlone(appId) || (app.role === "chat" && page.chatIds.indexOf(appId) === 0)) return -1
            return value * levels[app.role]
        }
        objectName: "volume-" + appId
        implicitWidth: Kirigami.Units.gridUnit * 8
        enabled: settable
        from: 0
        to: 1
        // For the arrow keys.
        stepSize: 0.01
        onMoved: {
            page.backend.setVolume(appId, value)
            settle.restart()
        }
        // Holds the handle where it was put until the daemon has had time to say so.
        Timer { id: settle; interval: 800 }
        Binding on value {
            when: !slider.pressed && !settle.running
            value: slider.settable ? slider.app.own_volume : 0
            restoreMode: Binding.RestoreNone
        }
        background: LevelBar {
            x: slider.leftPadding
            y: slider.topPadding + (slider.availableHeight - height) / 2
            width: slider.availableWidth
            height: implicitHeight
            value: slider.playing ? Format.volume(slider.app) : 0
            mark: slider.duckedAt
            markColor: Kirigami.Theme.neutralTextColor
            markOpacity: 1
            fill: slider.app && slider.app.gain < 0.995 ? Kirigami.Theme.neutralTextColor : Kirigami.Theme.highlightColor
        }
        // Drawn here: the desktop style paints its handle as part of the background.
        handle: Rectangle {
            x: slider.leftPadding + slider.visualPosition * (slider.availableWidth - width)
            y: slider.topPadding + (slider.availableHeight - height) / 2
            implicitWidth: Kirigami.Units.gridUnit
            implicitHeight: Kirigami.Units.gridUnit
            radius: height / 2
            visible: slider.settable
            color: Kirigami.Theme.backgroundColor
            border.width: slider.pressed || slider.visualFocus ? 2 : 1
            border.color: slider.pressed || slider.visualFocus || slider.hovered
                ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.4)
        }
        QQC2.ToolTip.visible: hovered || pressed
        QQC2.ToolTip.delay: pressed ? 0 : Kirigami.Units.toolTipDelay
        QQC2.ToolTip.text: app && app.gain < 0.995
            ? "Its own volume: " + Format.percent(value) + ". Turned down for now."
            : "Volume: " + Format.percent(value)
                + (duckedAt >= 0 ? ". Turned down to " + Format.percent(duckedAt) + " when a higher chat speaks." : "")
    }

    // A thin bar for a level, with an optional mark (the speech threshold).
    component LevelBar: Item {
        id: bar
        property real value: 0
        property real mark: -1
        property color markColor: Kirigami.Theme.textColor
        property real markOpacity: 0.6
        property color fill: Kirigami.Theme.highlightColor
        implicitHeight: Kirigami.Units.smallSpacing * 2
        implicitWidth: Kirigami.Units.gridUnit * 8

        Rectangle {
            anchors.fill: parent
            radius: height / 2
            color: Kirigami.Theme.alternateBackgroundColor
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.15)
        }
        Rectangle {
            width: Math.max(0, Math.min(1, bar.value)) * parent.width
            height: parent.height
            radius: height / 2
            color: bar.fill
            Behavior on width { NumberAnimation { duration: 90 } }
        }
        Rectangle {
            visible: bar.mark >= 0
            x: Math.min(1, bar.mark) * parent.width - 1
            y: -2
            width: 2
            height: parent.height + 4
            color: bar.markColor
            opacity: bar.markOpacity
        }
    }

    ColumnLayout {
        // More space between sections than inside one, so a heading reads as belonging to the
        // cards under it.
        spacing: Kirigami.Units.largeSpacing * 2

        // What this page is for, for someone seeing it first.
        QQC2.Label {
            Layout.fillWidth: true
            text: "Who is talking, who can hear you, and what is turned down, as it happens. Drag chats to change their priority."
            wrapMode: Text.WordWrap
            color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
        }

        // Off means off: nothing is ducked and no microphone is switched. It is also saved, so
        // it is easy to forget, which is why this is hard to miss.
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.status !== null && page.status.paused
            type: Kirigami.MessageType.Warning
            text: "Priority Audio Mixer is paused. Nothing is being ducked and no microphone is being switched, so every chat can hear you. It stays paused until you resume it, even after a restart."
            actions: [
                Kirigami.Action {
                    text: "Resume"
                    icon.name: "media-playback-start"
                    onTriggered: page.backend.setPaused(false)
                }
            ]
        }

        Kirigami.InlineMessage {
            id: daemonDown
            Layout.fillWidth: true
            visible: !page.backend.connected
            type: Kirigami.MessageType.Warning
            property string startError: ""
            text: startError !== "" ? startError : "The Priority Audio Mixer daemon (pamd) is not running."
            actions: [
                Kirigami.Action {
                    text: "Start it"
                    icon.name: "media-playback-start"
                    onTriggered: {
                        daemonDown.startError = page.backend.startDaemon()
                        if (daemonDown.startError === "") startCheck.restart()
                    }
                }
            ]
            // Starting only queues the start. A daemon that then exits (a config with a mistake)
            // is told here, not left looking as if nothing happened.
            Timer {
                id: startCheck
                interval: page.startCheckMs
                onTriggered: if (!page.backend.connected) daemonDown.startError = page.backend.serviceProblem()
            }
        }

        Repeater {
            model: page.problems
            delegate: Kirigami.InlineMessage {
                required property var modelData
                Layout.fillWidth: true
                visible: true
                type: modelData.severity === "error" ? Kirigami.MessageType.Error : Kirigami.MessageType.Warning
                text: modelData.title + ". " + modelData.cause
                actions: modelData.fix && modelData.fix.kind === "unmute" ? [unmuteAction] : []
                Kirigami.Action {
                    id: unmuteAction
                    text: "Unmute"
                    icon.name: "audio-input-microphone"
                    onTriggered: page.backend.unmuteMicrophone(modelData.fix.value)
                }
            }
        }

        // Your own voice, in one row. Which chat hears it is shown on the chat cards below, where
        // it is also chosen, and the keys that move it are in the footer.
        Rectangle {
            id: micCard
            visible: page.status !== null
            Layout.fillWidth: true
            Layout.preferredHeight: micColumn.implicitHeight + Kirigami.Units.largeSpacing * 2
            radius: Kirigami.Units.cornerRadius
            Kirigami.Theme.colorSet: Kirigami.Theme.View
            Kirigami.Theme.inherit: false
            color: Kirigami.Theme.backgroundColor
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.2)

            ColumnLayout {
                id: micColumn
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
                spacing: Kirigami.Units.smallSpacing
                // The bars on the chat cards are what each chat plays to you, which is other
                // people, so this one says whose it is.
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing
                    Kirigami.Icon {
                        source: "audio-input-microphone"
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                        implicitHeight: Kirigami.Units.iconSizes.smallMedium
                    }
                    QQC2.Label {
                        text: "Your voice"
                        font.bold: true
                        HoverHandler { id: ownHover }
                        QQC2.ToolTip.visible: ownHover.hovered
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        QQC2.ToolTip.text: "The level of your own microphone. The bars on the chats below are what they play to you, which is other people talking."
                    }
                    LevelBar {
                        Layout.fillWidth: true
                        value: page.backend.micLive ? page.backend.micPermille / 500 : 0
                        mark: page.status ? page.status.detection.start * 2 : -1
                        fill: page.backend.micLive && page.backend.micPermille / 1000 > (page.status ? page.status.detection.start : 1)
                            ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.highlightColor
                    }
                    QQC2.Label {
                        visible: !page.backend.micLive
                        text: "no reading"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize
                        color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                    }
                }
                // Only said when the chat that should hear you cannot, or the mixer is paused.
                QQC2.Label {
                    id: micNote
                    Layout.fillWidth: true
                    text: Format.micNote(page.status)
                    visible: text !== ""
                    wrapMode: Text.WordWrap
                    color: Kirigami.Theme.neutralTextColor
                }
            }
        }

        // Each section is also where an unclaimed app is dropped to add it with that role.
        Item {
            id: chatArea
            Layout.fillWidth: true
            implicitHeight: chatSection.implicitHeight
            visible: page.chatIds.length > 0 || page.others.length > 0
            DropFrame { }
            ColumnLayout {
                id: chatSection
                width: parent.width
                spacing: Kirigami.Units.smallSpacing
        Kirigami.Heading {
            visible: page.chatIds.length > 0 || page.others.length > 0
            level: 4
            text: "Voice chats"
        }

        // One card per voice chat. Drag a card up or down to change the order.
        ColumnLayout {
            id: chatColumn
            spacing: page.cardSpacing
            Layout.fillWidth: true

            Repeater {
                model: page.chatIds
                delegate: Item {
                    id: slot
                    required property int index
                    required property string modelData
                    readonly property var app: page.appById(modelData)
                    Layout.fillWidth: true
                    // The usual height, or taller if what is in the card needs it: a theme whose
                    // "small" font is as big as the normal one would push the bars out of the
                    // bottom of a card of fixed height.
                    Layout.preferredHeight: Math.max(page.cardHeight,
                        cardRow.implicitHeight + 2 * (Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing))
                    visible: app !== undefined

                    Rectangle {
                        id: card
                        width: slot.width
                        height: slot.height
                        radius: Kirigami.Units.cornerRadius
                        readonly property bool hasMic: page.status !== null && (page.status.hearing || []).indexOf(slot.modelData) >= 0
                        Kirigami.Theme.colorSet: Kirigami.Theme.View
                        Kirigami.Theme.inherit: false
                        color: hasMic ? Qt.alpha(Kirigami.Theme.highlightColor, 0.14) : Kirigami.Theme.backgroundColor
                        Behavior on color { ColorAnimation { duration: 150 } }
                        border.width: handler.active || hasMic ? 2 : 1
                        border.color: handler.active || hasMic ? Kirigami.Theme.highlightColor
                            : slot.app && slot.app.speaking ? Kirigami.Theme.positiveTextColor
                            : Qt.alpha(Kirigami.Theme.textColor, 0.2)
                        opacity: slot.app && slot.app.streams === 0 ? 0.6 : 1
                        z: handler.active ? 10 : 0
                        scale: handler.active ? 1.02 : 1
                        Behavior on x { enabled: !handler.active; NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
                        Behavior on y { enabled: !handler.active; NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
                        Behavior on scale { NumberAnimation { duration: 100 } }

                        DragHandler {
                            id: handler
                            target: card
                            // Not from a control in the card, so the volume slider keeps its drag.
                            grabPermissions: PointerHandler.CanTakeOverFromHandlersOfDifferentType
                                | PointerHandler.ApprovesTakeOverByAnything
                            cursorShape: active ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                            onActiveChanged: {
                                if (active) return
                                // Where did the card end up in the list?
                                const step = slot.height + page.cardSpacing
                                const to = Math.max(0, Math.min(page.chatIds.length - 1,
                                                                Math.round(slot.index + card.y / step)))
                                page.moveChat(slot.modelData, to)
                                card.x = 0
                                card.y = 0
                            }
                        }

                        RowLayout {
                            id: cardRow
                            anchors.fill: parent
                            anchors.margins: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
                            spacing: Kirigami.Units.largeSpacing

                            // A grip drawn as dots: it needs no icon from the theme.
                            Grid {
                                columns: 2
                                spacing: 3
                                opacity: 0.5
                                Repeater {
                                    model: 6
                                    Rectangle {
                                        width: 4
                                        height: 4
                                        radius: 2
                                        color: Kirigami.Theme.textColor
                                    }
                                }
                            }
                            Kirigami.Icon {
                                source: slot.app && slot.app.icon ? slot.app.icon : (slot.app ? page.roleIcon(slot.app) : "")
                                fallback: slot.app ? page.roleIcon(slot.app) : "audio-card"
                                implicitWidth: Kirigami.Units.iconSizes.large
                                implicitHeight: Kirigami.Units.iconSizes.large
                            }
                            ColumnLayout {
                                spacing: 0
                                Layout.preferredWidth: Kirigami.Units.gridUnit * 9
                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: Kirigami.Units.smallSpacing
                                    QQC2.Label {
                                        text: slot.app ? slot.app.label : ""
                                        font.bold: true
                                        elide: Text.ElideRight
                                        // As wide as the name, so the icon sits beside it.
                                        Layout.maximumWidth: Kirigami.Units.gridUnit * 7
                                    }
                                    // Whether this chat's microphone is open, muted by us, or muted by
                                    // something else (which is a problem and is coloured as one).
                                    Kirigami.Icon {
                                        // The button says whether it hears you. This is for the problem.
                                        visible: slot.app && slot.app.mic === "muted-other"
                                        source: slot.app && slot.app.mic === "open" ? "audio-input-microphone" : "audio-input-microphone-muted"
                                        isMask: true
                                        color: slot.app && slot.app.mic === "muted-other" ? Kirigami.Theme.negativeTextColor
                                             : slot.app && slot.app.mic === "open" ? Kirigami.Theme.positiveTextColor
                                             : Qt.alpha(Kirigami.Theme.textColor, 0.55)
                                        implicitWidth: Kirigami.Units.iconSizes.small
                                        implicitHeight: Kirigami.Units.iconSizes.small
                                        HoverHandler { id: micHover }
                                        QQC2.ToolTip.visible: micHover.hovered
                                        QQC2.ToolTip.delay: 400
                                        QQC2.ToolTip.text: slot.app ? Format.micText(slot.app) : ""
                                    }
                                    Item { Layout.fillWidth: true }
                                }
                                QQC2.Label {
                                    text: slot.app ? "Priority " + (slot.index + 1) + "  ·  " + Format.stateText(slot.app, page.status.paused) + (card.hasMic ? "  ·  hears you" : "") + (page.isAlone(slot.modelData) ? "  ·  left alone" : "") : ""
                                    color: slot.app && slot.app.speaking ? Kirigami.Theme.positiveTextColor
                                         : slot.app && slot.app.gain < 0.995 && slot.app.streams > 0 ? Kirigami.Theme.neutralTextColor
                                         : Qt.alpha(Kirigami.Theme.textColor, 0.7)
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: Kirigami.Units.smallSpacing
                                QQC2.Label {
                                    text: "Incoming voice"
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize
                                    color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                                    HoverHandler { id: incomingHover }
                                    QQC2.ToolTip.visible: incomingHover.hovered
                                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                                    QQC2.ToolTip.text: "The sound this chat is playing to you, which is how other people talking are heard. It is not your microphone."
                                }
                                LevelBar {
                                    Layout.fillWidth: true
                                    value: (page.levels[slot.modelData] ?? 0) * 2
                                    mark: page.status ? page.status.detection.start * 2 : -1
                                    fill: slot.app && slot.app.speaking ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.highlightColor
                                }
                                RowLayout {
                                    Layout.fillWidth: true
                                    QQC2.Label { text: "Volume"; font.pointSize: Kirigami.Theme.smallFont.pointSize; color: Qt.alpha(Kirigami.Theme.textColor, 0.7) }
                                    Item { Layout.fillWidth: true }
                                    QQC2.Label {
                                        visible: slot.app && slot.app.streams > 0
                                        text: slot.app ? Format.percent(Format.volume(slot.app)) : ""
                                        font.pointSize: Kirigami.Theme.smallFont.pointSize
                                        color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                                    }
                                }
                                VolumeSlider {
                                    Layout.fillWidth: true
                                    appId: slot.modelData
                                    app: slot.app
                                }
                            }
                            // Which chat hears you when no key is held. The checked one is the default.
                            QQC2.ToolButton {
                                id: defaultMic
                                readonly property bool isDefault: page.status !== null && page.status.default_target === slot.modelData
                                text: isDefault ? "Default mic" : "Make default"
                                icon.name: card.hasMic ? "audio-input-microphone" : "audio-input-microphone-muted"
                                display: QQC2.AbstractButton.TextBesideIcon
                                // The same width on every card, so the bars line up.
                                Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                                icon.color: slot.app && slot.app.mic === "muted-other" ? Kirigami.Theme.negativeTextColor
                                          : card.hasMic ? Kirigami.Theme.positiveTextColor
                                          : Kirigami.Theme.textColor
                                checkable: true
                                checked: isDefault
                                // A click on the default one would only un-tick it, and there is always one.
                                onClicked: {
                                    if (!isDefault) page.backend.setDefaultTarget(page.status.profile, slot.modelData)
                                    checked = Qt.binding(() => defaultMic.isDefault)
                                }
                                QQC2.ToolTip.visible: hovered
                                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                                QQC2.ToolTip.text: isDefault
                                    ? "Your microphone goes to this chat when no key is held."
                                    : "Send your microphone to this chat when no key is held."
                            }
                            QQC2.ToolButton {
                                text: "⋮"
                                font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.4
                                onClicked: menu.popup()
                                QQC2.Menu {
                                    id: menu
                                    QQC2.MenuItem {
                                        text: "Move up"
                                        enabled: slot.index > 0
                                        onTriggered: page.moveChat(slot.modelData, slot.index - 1)
                                    }
                                    QQC2.MenuItem {
                                        text: "Move down"
                                        enabled: slot.index < page.chatIds.length - 1
                                        onTriggered: page.moveChat(slot.modelData, slot.index + 1)
                                    }
                                    QQC2.MenuItem {
                                        text: "Leave alone in this profile"
                                        checkable: true
                                        checked: page.isAlone(slot.modelData)
                                        onTriggered: page.backend.leaveAlone(page.status.profile, slot.modelData, checked)
                                    }
                                    QQC2.MenuSeparator { }
                                    QQC2.MenuItem {
                                        text: "Edit…"
                                        onTriggered: page.askEditApp(slot.modelData)
                                    }
                                    QQC2.MenuItem {
                                        text: "Remove this app"
                                        onTriggered: page.backend.removeApp(slot.modelData)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
                QQC2.Label {
                    visible: page.chatIds.length === 0
                    text: "No voice chat yet. Drop one here."
                    color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                }
            }
        }

        Repeater {
            id: roleAreas
            model: [
                { role: "game", title: "Games", live: page.gameLive, idle: page.gameIdle, hint: "No game yet. Drop one here." },
                { role: "media", title: "Media", live: page.mediaLive, idle: page.mediaIdle, hint: "No media app yet. Drop one here." }
            ]
            delegate: Item {
                id: area
                required property var modelData
                Layout.fillWidth: true
                implicitHeight: areaColumn.implicitHeight
                visible: modelData.live.length + modelData.idle.length > 0 || page.others.length > 0
                DropFrame { }
                ColumnLayout {
                    id: areaColumn
                    width: parent.width
                    spacing: Kirigami.Units.smallSpacing
                    Kirigami.Heading {
                        level: 4
                        text: area.modelData.title
                        color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                    }
                    QQC2.Label {
                        visible: area.modelData.live.length + area.modelData.idle.length === 0
                        text: area.modelData.hint
                        color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                    }
                    ColumnLayout {
                        spacing: page.cardSpacing
                        Layout.fillWidth: true
            Repeater {
                model: area.modelData.live
                delegate: Rectangle {
                    id: other
                    required property string modelData
                    readonly property var app: page.appById(modelData)
                    visible: app !== undefined
                    Layout.fillWidth: true
                    Layout.preferredHeight: page.cardHeight * 0.8
                    radius: Kirigami.Units.cornerRadius
                    Kirigami.Theme.colorSet: Kirigami.Theme.View
                    Kirigami.Theme.inherit: false
                    color: Kirigami.Theme.backgroundColor
                    border.width: 1
                    border.color: Qt.alpha(Kirigami.Theme.textColor, 0.2)
                    opacity: app && app.streams === 0 ? 0.6 : 1

                    RowLayout {
                        anchors.fill: parent
                        anchors.margins: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
                        spacing: Kirigami.Units.largeSpacing
                        Kirigami.Icon {
                            source: other.app && other.app.icon ? other.app.icon : (other.app ? page.roleIcon(other.app) : "")
                            fallback: other.app ? page.roleIcon(other.app) : "audio-card"
                            implicitWidth: Kirigami.Units.iconSizes.large
                            implicitHeight: Kirigami.Units.iconSizes.large
                        }
                        ColumnLayout {
                            spacing: 0
                            Layout.preferredWidth: Kirigami.Units.gridUnit * 9
                            QQC2.Label {
                                text: other.app ? other.app.label : ""
                                font.bold: true
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                            QQC2.Label {
                                text: other.app ? Format.roleName(other.app.role) + "  ·  " + Format.stateText(other.app, page.status.paused) + (page.isAlone(other.modelData) ? "  ·  left alone" : "") : ""
                                color: other.app && other.app.gain < 0.995 && other.app.streams > 0
                                    ? Kirigami.Theme.neutralTextColor : Qt.alpha(Kirigami.Theme.textColor, 0.7)
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                        }
                        VolumeSlider {
                            Layout.fillWidth: true
                            appId: other.modelData
                            app: other.app
                        }
                        QQC2.Label {
                            // Room for "100%", so the bars line up whatever the number.
                            Layout.minimumWidth: Kirigami.Units.gridUnit * 2
                            horizontalAlignment: Text.AlignRight
                            text: other.app && other.app.streams > 0 ? Format.percent(Format.volume(other.app)) : ""
                            color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                        }
                        LeaveAloneButton { appId: other.modelData }
                        QQC2.ToolButton {
                            text: "⋮"
                            font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.4
                            onClicked: otherMenu.popup()
                            QQC2.Menu {
                                id: otherMenu
                                QQC2.MenuItem {
                                    text: "Leave alone in this profile"
                                    checkable: true
                                    checked: page.isAlone(other.modelData)
                                    onTriggered: page.backend.leaveAlone(page.status.profile, other.modelData, checked)
                                }
                                QQC2.MenuItem {
                                    text: "Edit…"
                                    onTriggered: page.askEditApp(other.modelData)
                                }
                                QQC2.MenuItem {
                                    text: "Remove this app"
                                    onTriggered: page.backend.removeApp(other.modelData)
                                }
                            }
                        }
                    }
                }
            }
                    }

                    // Set up but not running: small, three to a row, out of the way.
                    GridLayout {
                        id: idleFlow
                        Layout.fillWidth: true
                        visible: area.modelData.idle.length > 0
                        columnSpacing: page.cardSpacing
                        rowSpacing: page.cardSpacing
                        uniformCellWidths: true
                        // Three to a row, fewer when the window is narrow.
                        columns: Math.max(1, Math.min(3, Math.floor(width / (Kirigami.Units.gridUnit * 9))))
                        Repeater {
                            model: area.modelData.idle
                            delegate: Rectangle {
                                id: small
                                required property string modelData
                                readonly property var app: page.appById(modelData)
                                visible: app !== undefined
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                // Exactly this tall, so the grid cannot stretch it.
                                Layout.preferredHeight: Kirigami.Units.gridUnit * 2.6
                                Layout.minimumHeight: Kirigami.Units.gridUnit * 2.6
                                Layout.maximumHeight: Kirigami.Units.gridUnit * 2.6
                                Layout.alignment: Qt.AlignTop
                                radius: Kirigami.Units.cornerRadius
                                Kirigami.Theme.colorSet: Kirigami.Theme.View
                                Kirigami.Theme.inherit: false
                                color: Kirigami.Theme.backgroundColor
                                border.width: 1
                                border.color: Qt.alpha(Kirigami.Theme.textColor, 0.15)
                                opacity: 0.65
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: Kirigami.Units.smallSpacing * 2
                                    spacing: Kirigami.Units.smallSpacing * 2
                                    Kirigami.Icon {
                                        Layout.alignment: Qt.AlignVCenter
                                        source: small.app && small.app.icon ? small.app.icon : (small.app ? page.roleIcon(small.app) : "")
                                        fallback: small.app ? page.roleIcon(small.app) : "audio-card"
                                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                                        implicitHeight: Kirigami.Units.iconSizes.smallMedium
                                    }
                                    QQC2.Label {
                                        text: small.app ? small.app.label + (page.isAlone(small.modelData) ? "  ·  alone" : "") : ""
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                        Layout.fillHeight: true
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                    LeaveAloneButton {
                                        appId: small.modelData
                                        compact: true
                                        Layout.alignment: Qt.AlignVCenter
                                        Layout.preferredHeight: Kirigami.Units.gridUnit * 2
                                        Layout.preferredWidth: Layout.preferredHeight
                                    }
                                    QQC2.ToolButton {
                                        Layout.alignment: Qt.AlignVCenter
                                        // The KDE style pads and insets buttons unevenly; centre the glyph exactly.
                                        padding: 0
                                        topPadding: 0
                                        bottomPadding: 0
                                        topInset: 0
                                        bottomInset: 0
                                        text: "⋮"
                                        Layout.preferredHeight: Kirigami.Units.gridUnit * 2
                                        Layout.preferredWidth: Layout.preferredHeight
                                        onClicked: smallMenu.popup()
                                        QQC2.Menu {
                                            id: smallMenu
                                            QQC2.MenuItem {
                                                text: "Leave alone in this profile"
                                                checkable: true
                                                checked: page.isAlone(small.modelData)
                                                onTriggered: page.backend.leaveAlone(page.status.profile, small.modelData, checked)
                                            }
                                            QQC2.MenuItem {
                                                text: "Edit…"
                                                onTriggered: page.askEditApp(small.modelData)
                                            }
                                            QQC2.MenuItem {
                                                text: "Remove this app"
                                                onTriggered: page.backend.removeApp(small.modelData)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // Empty cells to finish the last row. Without them a row of two would stretch
                        // its tiles across the whole width and Games and Media would not line up.
                        Repeater {
                            model: (idleFlow.columns - area.modelData.idle.length % idleFlow.columns) % idleFlow.columns
                            delegate: Item {
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                Layout.preferredHeight: 0
                            }
                        }
                    }
                }
            }
        }

        // Programs that are playing sound but that no app claims. Drag one onto a role to add it.
        Kirigami.Heading {
            visible: page.others.length > 0
            level: 4
            text: "Other apps playing sound: drag one onto Voice chats, Games or Media"
            color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
        }

        ColumnLayout {
            spacing: page.cardSpacing
            Layout.fillWidth: true

            Repeater {
                model: page.others
                delegate: Item {
                    id: stray
                    required property var modelData
                    Layout.fillWidth: true
                    Layout.preferredHeight: page.cardHeight * 0.8

                    function claim(role) {
                        // The daemon says what tells this program apart: its Flatpak id, its
                        // binary, or (for `java` or Wine, which every program shares) its name.
                        const by = modelData.match_by
                        page.backend.addApp(modelData.label, role,
                                            by === "binary" ? (modelData.binary ?? "") : "",
                                            by === "name" ? (modelData.name ?? "") : "",
                                            by === "flatpak" ? (modelData.flatpak ?? "") : "")
                    }

                    Rectangle {
                        id: strayCard
                        width: stray.width
                        height: stray.height
                        radius: Kirigami.Units.cornerRadius
                        Kirigami.Theme.colorSet: Kirigami.Theme.View
                        Kirigami.Theme.inherit: false
                        color: Kirigami.Theme.backgroundColor
                        border.width: strayHandler.active ? 2 : 1
                        border.color: strayHandler.active ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.2)
                        z: strayHandler.active ? 10 : 0
                        scale: strayHandler.active ? 1.02 : 1
                        Behavior on x { enabled: !strayHandler.active; NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
                        Behavior on y { enabled: !strayHandler.active; NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
                        Behavior on scale { NumberAnimation { duration: 100 } }

                        DragHandler {
                            id: strayHandler
                            target: strayCard
                            cursorShape: active ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                            onActiveChanged: {
                                page.draggingOther = active
                                if (active) return
                                // Which section is the card over?
                                for (const role of ["chat", "game", "media"]) {
                                    const area = page.areaFor(role)
                                    if (!area || !area.visible) continue
                                    const p = strayCard.mapToItem(area, strayCard.width / 2, strayCard.height / 2)
                                    if (p.x >= 0 && p.y >= 0 && p.x <= area.width && p.y <= area.height) {
                                        stray.claim(role)
                                        break
                                    }
                                }
                                strayCard.x = 0
                                strayCard.y = 0
                            }
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
                            spacing: Kirigami.Units.largeSpacing
                            Kirigami.Icon {
                                source: stray.modelData.icon ?? "audio-card"
                                fallback: "audio-card"
                                implicitWidth: Kirigami.Units.iconSizes.large
                                implicitHeight: Kirigami.Units.iconSizes.large
                            }
                            ColumnLayout {
                                spacing: 0
                                Layout.fillWidth: true
                                QQC2.Label {
                                    text: stray.modelData.label
                                    font.bold: true
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                                QQC2.Label {
                                    text: stray.modelData.suggested_role
                                        ? "Looks like a " + stray.modelData.suggested_role + ": " + stray.modelData.reason
                                        : stray.modelData.streams + (stray.modelData.streams === 1 ? " stream" : " streams") + " playing, not managed"
                                    color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }
                            QQC2.Button {
                                visible: !!stray.modelData.suggested_role
                                text: "Add as game"
                                highlighted: true
                                icon.name: "applications-games"
                                onClicked: stray.claim(stray.modelData.suggested_role)
                            }
                            QQC2.ToolButton {
                                icon.name: "view-hidden"
                                display: QQC2.AbstractButton.IconOnly
                                text: "Ignore"
                                QQC2.ToolTip.visible: hovered
                                QQC2.ToolTip.text: "Stop listing this program, for example text-to-speech. You can list it again in Settings."
                                onClicked: page.backend.ignoreProgram(stray.modelData.key, true)
                            }
                            QQC2.ToolButton {
                                text: "Add as…"
                                onClicked: strayMenu.popup()
                                QQC2.Menu {
                                    id: strayMenu
                                    QQC2.MenuItem { text: "Voice chat"; onTriggered: stray.claim("chat") }
                                    QQC2.MenuItem { text: "Game"; onTriggered: stray.claim("game") }
                                    QQC2.MenuItem { text: "Media"; onTriggered: stray.claim("media") }
                                }
                            }
                        }
                    }
                }
            }
        }

        Kirigami.Separator { Layout.fillWidth: true; visible: page.status !== null }

        // The keys that move the microphone. One lights up while it is held or switched on.
        Flow {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            visible: page.status !== null && page.status.hotkeys.length > 0
            Repeater {
                model: page.status ? page.status.hotkeys : []
                delegate: Rectangle {
                    id: chip
                    required property var modelData
                    radius: Kirigami.Units.cornerRadius
                    implicitWidth: chipRow.implicitWidth + Kirigami.Units.largeSpacing * 2
                    implicitHeight: chipRow.implicitHeight + Kirigami.Units.smallSpacing * 2
                    color: modelData.active ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.06)
                    border.width: 1
                    border.color: modelData.active ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.25)
                    Behavior on color { ColorAnimation { duration: 100 } }
                    Row {
                        id: chipRow
                        anchors.centerIn: parent
                        spacing: Kirigami.Units.smallSpacing
                        QQC2.Label {
                            text: modelData.trigger !== "" ? modelData.trigger : "no key"
                            font.bold: true
                            color: chip.modelData.active ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                            opacity: modelData.trigger !== "" ? 1 : 0.5
                        }
                        QQC2.Label {
                            text: Format.hotkeyText(chip.modelData, page.status)
                            color: chip.modelData.active ? Kirigami.Theme.highlightedTextColor : Qt.alpha(Kirigami.Theme.textColor, 0.7)
                        }
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            visible: page.status !== null
            QQC2.Label {
                text: "Status: " + Format.summary(page.findings)
                color: Format.worstSeverity(page.findings) === "error" ? Kirigami.Theme.negativeTextColor
                     : Format.worstSeverity(page.findings) === "warn" ? Kirigami.Theme.neutralTextColor
                     : Kirigami.Theme.positiveTextColor
            }
            Item { Layout.fillWidth: true }
            QQC2.Button {
                text: "Run checks again"
                icon.name: "view-refresh"
                onClicked: page.backend.runChecks()
            }
        }
    }
}
