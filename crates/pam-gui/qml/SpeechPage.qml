import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// How the daemon decides that somebody is speaking: a sound must rise above the start line and
// last long enough, and counts as speech until it falls below the keep line. The lines belong
// to the profile in effect. Drag them on the live chart, or let "Tune it for me" measure.
Kirigami.ScrollablePage {
    id: page

    required property var backend
    objectName: "speechPage"
    title: "Speech detection"

    readonly property var status: applicationWindow().status
    readonly property var levels: applicationWindow().levels
    readonly property string profileId: status ? status.profile : ""
    readonly property var detection: status ? status.detection : null

    // The chart runs from silence to this level. Speech on a desk microphone is 0.1 to 0.4.
    readonly property real maxLevel: 0.5
    readonly property real windowMs: 10000

    // ---- Live levels -------------------------------------------------------------------

    // The daemon only sends levels to someone who asked, and forgets after a while.
    Timer {
        interval: 20000
        repeat: true
        running: page.backend.connected
        triggeredOnStart: true
        onTriggered: page.backend.watchLevels(true)
    }
    Component.onDestruction: backend.watchLevels(false)

    // [{ t, v }]: the loudest chat's level over time, newest last.
    property var history: []
    property double lastSampleAt: 0
    property string loudestChat: ""
    property real loudestLevel: 0

    Connections {
        target: page.backend
        function onLevelsSeqChanged() { page.takeLevels() }
    }
    function takeLevels() {
        const now = Date.now()
        let best = ""
        let top = 0
        for (const chat in levels) {
            if (levels[chat] > top || best === "") {
                top = levels[chat]
                best = chat
            }
        }
        loudestChat = best
        loudestLevel = top
        lastSampleAt = now
        const kept = history.filter(s => now - s.t < windowMs)
        kept.push({ t: now, v: top })
        history = kept
        if (recording !== null) {
            for (const chat in levels) {
                if (!recording[chat]) recording[chat] = []
                recording[chat].push(levels[chat])
            }
        }
    }

    function chatLabel(id) {
        const app = status ? status.apps.find(a => a.id === id) : undefined
        return app ? app.label : id
    }

    // ---- The two lines -----------------------------------------------------------------

    // While one is being dragged, or until the daemon reports the new value, the page shows the
    // draft instead of what the daemon last said, so the line does not jump back.
    property bool editing: false
    property real draftStart: 0
    property real draftKeep: 0
    readonly property real startLevel: editing ? draftStart : (detection ? detection.start : 0.12)
    readonly property real keepLevel: editing ? draftKeep : (detection ? detection.keep : 0.06)
    readonly property bool dragging: startArea.pressed || keepArea.pressed

    function levelAt(y) {
        return Math.max(0, Math.min(maxLevel, (1 - y / plot.height) * maxLevel))
    }
    function yOf(level) {
        return plot.height * (1 - Math.min(level, maxLevel) / maxLevel)
    }
    function beginEdit() {
        draftStart = startLevel
        draftKeep = keepLevel
        editing = true
    }
    // The keep line can never be above the start line, so dragging start down pushes keep down.
    function dragStart(level) {
        draftStart = Math.max(0.01, level)
        if (draftKeep > draftStart) draftKeep = draftStart
    }
    function dragKeep(level) {
        draftKeep = Math.max(0.005, Math.min(level, draftStart))
    }
    // The daemon checks every change on its own, and keep must not exceed start, so lowering
    // start below the old keep has to lower keep first.
    function saveLevels(start, keep) {
        const s = start.toFixed(3)
        const k = keep.toFixed(3)
        if (detection && start < detection.keep) {
            backend.setField(profileId, "speech_keep", k)
            backend.setField(profileId, "speech_start", s)
        } else {
            backend.setField(profileId, "speech_start", s)
            backend.setField(profileId, "speech_keep", k)
        }
    }
    function endEdit() {
        saveLevels(draftStart, draftKeep)
        settle.restart()
    }
    // Back to the daemon's numbers once they have caught up, or after a moment if it refused.
    Timer { id: settle; interval: 1500; onTriggered: if (!page.dragging) page.editing = false }
    onStatusChanged: {
        if (editing && !dragging && detection
                && Math.abs(detection.start - draftStart) < 0.0006
                && Math.abs(detection.keep - draftKeep) < 0.0006)
            editing = false
    }

    // ---- Tune it for me ----------------------------------------------------------------

    // idle, ask1, rec1, ask2, rec2, result or error.
    property string phase: "idle"
    property var recording: null
    property var noiseRecording: ({})
    property var suggestion: null
    property string tuneError: ""
    property double phaseStartedAt: 0
    readonly property int recordMs: 5000
    readonly property bool recordingNow: phase === "rec1" || phase === "rec2"

    function startTune() {
        suggestion = null
        tuneError = ""
        phase = "ask1"
    }
    function cancelTune() {
        recordTimer.stop()
        recording = null
        phase = "idle"
    }
    function startRecording() {
        recording = ({})
        phaseStartedAt = Date.now()
        phase = phase === "ask1" ? "rec1" : "rec2"
        recordTimer.restart()
    }
    function finishRecording() {
        const heard = recording
        recording = null
        if (selfTest) {
            const counts = {}
            for (const chat in heard) counts[chat] = heard[chat].length + " samples, max " + Math.max.apply(null, heard[chat]).toFixed(3)
            console.log("TUNE recorded (" + phase + "): " + JSON.stringify(counts))
        }
        if (phase === "rec1") {
            noiseRecording = heard
            phase = "ask2"
            return
        }
        const reply = JSON.parse(backend.suggestThresholds(JSON.stringify(noiseRecording), JSON.stringify(heard)))
        if (reply.ok) {
            suggestion = reply
            phase = "result"
        } else {
            tuneError = reply.error
            phase = "error"
        }
    }
    function applySuggestion() {
        saveLevels(suggestion.start, suggestion.keep)
        backend.setField(profileId, "speech_min_ms", String(suggestion.min_ms))
        phase = "idle"
        applicationWindow().showPassiveNotification("Saved to the " + profileLabel + " profile")
    }
    readonly property string profileLabel: {
        const p = status ? status.profiles.find(x => x.id === profileId) : undefined
        return p ? p.label : profileId
    }
    Timer { id: recordTimer; interval: page.recordMs; onTriggered: page.finishRecording() }
    // Moves the progress bar and the chart, which scrolls with time even when nothing arrives.
    Timer {
        interval: 100
        repeat: true
        running: true
        onTriggered: {
            scope.requestPaint()
            progress.value = page.recordingNow ? Math.min(1, (Date.now() - page.phaseStartedAt) / page.recordMs) : 0
            page.feedStalled = page.backend.connected && Date.now() - page.lastSampleAt > 3000
        }
    }
    property bool feedStalled: false

    // For the tests: `pam-gui --page speech --selftest-tune` runs both recordings by itself, prints
    // what it got and quits. No clicks, so it can run with nobody there.
    readonly property bool selfTest: Qt.application.arguments.indexOf("--selftest-tune") >= 0
    Timer {
        running: page.selfTest
        interval: 1500
        onTriggered: page.runSelfTest()
    }
    Timer {
        id: selfTestStep
        interval: 300
        repeat: true
        running: page.selfTest
        onTriggered: {
            if (page.phase === "ask1" || page.phase === "ask2") page.startRecording()
            else if (page.phase === "result" || page.phase === "error") {
                console.log("TUNE " + page.phase + ": " + JSON.stringify(page.phase === "result" ? page.suggestion : page.tuneError))
                applicationWindow().quitApp()
            }
        }
    }
    function runSelfTest() { startTune() }

    // `--selftest-drag` makes the same calls a drag would: start down past the old keep line, then
    // keep dragged above start (which must stop at start), then both back up.
    readonly property bool selfTestDrag: Qt.application.arguments.indexOf("--selftest-drag") >= 0
    Timer {
        running: page.selfTestDrag
        interval: 1500
        onTriggered: {
            page.beginEdit(); page.dragStart(0.04); page.endEdit()
            page.editing = false
            dragNext.start()
        }
    }
    Timer {
        id: dragNext
        interval: 800
        onTriggered: {
            page.beginEdit(); page.dragKeep(0.9); page.endEdit()
            page.editing = false
            dragLast.start()
        }
    }
    Timer {
        id: dragLast
        interval: 800
        onTriggered: {
            page.beginEdit(); page.dragStart(0.2); page.dragKeep(0.1); page.endEdit()
            page.editing = false
            dragQuit.start()
        }
    }
    Timer { id: dragQuit; interval: 1000; onTriggered: applicationWindow().quitApp() }

    // ---- The page ----------------------------------------------------------------------

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing * 2

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            text: "Speech detection listens to the sound each voice chat plays to you, so it hears the other people talking. It does not listen to your microphone: your own voice only shows up here if the chat plays it back to you (Mumble's local loopback). Ducking starts when a chat's sound rises above the Start line for long enough, and stops once it has fallen below the Keep line. Background noise should stay under the lines and voices should go over them. These settings belong to " + Format.profileName(page.status) + "."
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.backend.connected
            type: Kirigami.MessageType.Warning
            text: "The Priority Audio Mixer daemon (pamd) is not running, so there is nothing to measure."
        }

        // The live chart.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 12
            radius: Kirigami.Units.cornerRadius
            Kirigami.Theme.colorSet: Kirigami.Theme.View
            Kirigami.Theme.inherit: false
            color: Kirigami.Theme.backgroundColor
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.2)

            // The chart itself, with room on the right for the two handles.
            Item {
                id: plot
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                anchors.rightMargin: Kirigami.Units.gridUnit * 8

                Canvas {
                    id: scope
                    anchors.fill: parent
                    onPaint: {
                        const ctx = getContext("2d")
                        ctx.reset()
                        const w = width
                        const h = height
                        // Faint guides every 0.1.
                        ctx.lineWidth = 1
                        ctx.strokeStyle = Qt.alpha(Kirigami.Theme.textColor, 0.1)
                        for (let v = 0.1; v < page.maxLevel; v += 0.1) {
                            const y = Math.round(h * (1 - v / page.maxLevel)) + 0.5
                            ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(w, y); ctx.stroke()
                        }
                        const now = Date.now()
                        const pts = page.history.filter(s => now - s.t < page.windowMs)
                        if (pts.length < 2) return
                        const x = s => w * (1 - (now - s.t) / page.windowMs)
                        const y = s => h * (1 - Math.min(s.v, page.maxLevel) / page.maxLevel)
                        ctx.beginPath()
                        ctx.moveTo(x(pts[0]), h)
                        for (const s of pts) ctx.lineTo(x(s), y(s))
                        ctx.lineTo(x(pts[pts.length - 1]), h)
                        ctx.closePath()
                        ctx.fillStyle = Qt.alpha(Kirigami.Theme.highlightColor, 0.25)
                        ctx.fill()
                        ctx.beginPath()
                        ctx.moveTo(x(pts[0]), y(pts[0]))
                        for (const s of pts) ctx.lineTo(x(s), y(s))
                        ctx.lineWidth = 2
                        ctx.strokeStyle = Kirigami.Theme.highlightColor
                        ctx.stroke()
                    }
                }

                // The two lines across the chart.
                Rectangle {
                    width: plot.width
                    height: 2
                    y: page.yOf(page.startLevel) - 1
                    color: Kirigami.Theme.positiveTextColor
                }
                Rectangle {
                    width: plot.width
                    height: 2
                    y: page.yOf(page.keepLevel) - 1
                    color: Kirigami.Theme.neutralTextColor
                }

                // Handles to grab, outside the chart on the right.
                Rectangle {
                    id: startHandle
                    x: plot.width + Kirigami.Units.smallSpacing
                    // Above its line, with the Keep chip below its own, so they never overlap.
                    y: Math.max(0, page.yOf(page.startLevel) - height)
                    width: Kirigami.Units.gridUnit * 7
                    height: Kirigami.Units.gridUnit * 1.7
                    radius: Kirigami.Units.cornerRadius
                    color: Qt.alpha(Kirigami.Theme.positiveTextColor, startArea.pressed ? 0.35 : 0.18)
                    border.width: 1
                    border.color: Kirigami.Theme.positiveTextColor
                    QQC2.Label {
                        anchors.centerIn: parent
                        text: "Start  " + page.startLevel.toFixed(3)
                    }
                    MouseArea {
                        id: startArea
                        anchors.fill: parent
                        enabled: page.detection !== null
                        cursorShape: Qt.SizeVerCursor
                        preventStealing: true
                        onPressed: page.beginEdit()
                        onPositionChanged: mouse => {
                            if (pressed) page.dragStart(page.levelAt(mapToItem(plot, mouse.x, mouse.y).y + startHandle.height / 2))
                        }
                        onReleased: page.endEdit()
                        onCanceled: page.endEdit()
                    }
                }
                Rectangle {
                    id: keepHandle
                    x: plot.width + Kirigami.Units.smallSpacing
                    y: Math.min(plot.height - height, page.yOf(page.keepLevel))
                    width: Kirigami.Units.gridUnit * 7
                    height: Kirigami.Units.gridUnit * 1.7
                    radius: Kirigami.Units.cornerRadius
                    color: Qt.alpha(Kirigami.Theme.neutralTextColor, keepArea.pressed ? 0.35 : 0.18)
                    border.width: 1
                    border.color: Kirigami.Theme.neutralTextColor
                    QQC2.Label {
                        anchors.centerIn: parent
                        text: "Keep  " + page.keepLevel.toFixed(3)
                    }
                    MouseArea {
                        id: keepArea
                        anchors.fill: parent
                        enabled: page.detection !== null
                        cursorShape: Qt.SizeVerCursor
                        preventStealing: true
                        onPressed: page.beginEdit()
                        onPositionChanged: mouse => {
                            if (pressed) page.dragKeep(page.levelAt(mapToItem(plot, mouse.x, mouse.y).y - keepHandle.height / 2))
                        }
                        onReleased: page.endEdit()
                        onCanceled: page.endEdit()
                    }
                }
            }
        }

        // What the chart is showing, in words.
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.WordWrap
            color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
            text: page.feedStalled
                ? "No chat is playing any sound to you, so there is nothing to measure. Join a voice channel and ask someone to talk, or turn on local loopback in Mumble to hear yourself."
                : page.loudestChat !== ""
                    ? "Loudest sound coming in right now: " + page.chatLabel(page.loudestChat) + ", level " + page.loudestLevel.toFixed(3) + ". The chart shows the last ten seconds."
                    : "Waiting for sound coming in from a chat. The chart shows the last ten seconds."
        }

        // How long a sound has to last, and how long ducking holds on.
        Kirigami.FormLayout {
            Layout.fillWidth: true
            QQC2.SpinBox {
                id: minBox
                Kirigami.FormData.label: "A sound must last at least:"
                from: 10
                to: 5000
                stepSize: 10
                editable: true
                textFromValue: (v) => v + " ms"
                valueFromText: (t) => parseInt(t)
                onValueModified: page.backend.setField(page.profileId, "speech_min_ms", String(value))
                Binding on value { value: page.detection ? page.detection.min_ms : 250; when: !minBox.activeFocus }
            }
            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                text: "Longer skips more keystrokes and coughs, but a short word may be missed."
            }
            QQC2.SpinBox {
                id: holdBox
                Kirigami.FormData.label: "Keep ducking after speech stops:"
                from: 10
                to: 5000
                stepSize: 10
                editable: true
                textFromValue: (v) => v + " ms"
                valueFromText: (t) => parseInt(t)
                onValueModified: page.backend.setField(page.profileId, "hold_ms", String(value))
                Binding on value { value: page.detection ? page.detection.hold_ms : 500; when: !holdBox.activeFocus }
            }
            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Qt.alpha(Kirigami.Theme.textColor, 0.7)
                text: "How long your game stays quiet in the gaps between sentences, so it does not pump up and down."
            }
        }

        // Tune it for me.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: tuneColumn.implicitHeight + Kirigami.Units.largeSpacing * 2
            radius: Kirigami.Units.cornerRadius
            Kirigami.Theme.colorSet: Kirigami.Theme.View
            Kirigami.Theme.inherit: false
            color: Kirigami.Theme.backgroundColor
            border.width: 1
            border.color: Qt.alpha(Kirigami.Theme.textColor, 0.2)

            ColumnLayout {
                id: tuneColumn
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Heading {
                    level: 3
                    text: "Tune it for me"
                }

                QQC2.Label {
                    visible: page.phase === "idle"
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    text: "Measures your own voice as the chat plays it back to you, so turn on local loopback in Mumble first. First the noises that should be ignored, then your voice. It takes ten seconds."
                }
                QQC2.Button {
                    visible: page.phase === "idle"
                    text: "Tune it for me…"
                    icon.name: "tools-wizard"
                    enabled: page.backend.connected
                    onClicked: page.startTune()
                }

                // Step 1 and 2: say what to do, then record when ready.
                QQC2.Label {
                    visible: page.phase === "ask1" || page.phase === "ask2"
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    font.bold: true
                    text: page.phase === "ask1"
                        ? "Step 1 of 2: type for a while, and make any other noise that should NOT duck your audio. Do not talk."
                        : "Step 2 of 2: now talk normally, as you would in a call."
                }
                QQC2.Label {
                    visible: page.recordingNow
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    font.bold: true
                    text: page.phase === "rec1" ? "Recording: keep typing, do not talk…" : "Recording: keep talking…"
                }
                QQC2.ProgressBar {
                    id: progress
                    visible: page.recordingNow
                    Layout.fillWidth: true
                    from: 0
                    to: 1
                }
                RowLayout {
                    visible: page.phase === "ask1" || page.phase === "ask2"
                    spacing: Kirigami.Units.largeSpacing
                    QQC2.Button {
                        text: "Start recording (5 seconds)"
                        highlighted: true
                        onClicked: page.startRecording()
                    }
                    QQC2.Button { text: "Cancel"; onClicked: page.cancelTune() }
                }
                QQC2.Button {
                    visible: page.recordingNow
                    text: "Cancel"
                    onClicked: page.cancelTune()
                }

                // The answer.
                QQC2.Label {
                    visible: page.phase === "result"
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    text: page.suggestion
                        ? "Heard on " + page.chatLabel(page.suggestion.chat) + ": noise up to " + page.suggestion.noise.toFixed(3)
                          + ", your voice around " + page.suggestion.voice.toFixed(3) + ".\n\nSuggested for the "
                          + page.profileLabel + " profile: start " + page.suggestion.start.toFixed(3)
                          + ", keep " + page.suggestion.keep.toFixed(3) + ", a sound must last " + page.suggestion.min_ms + " ms."
                        : ""
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    visible: page.phase === "result" && page.suggestion !== null && page.suggestion.tight
                    type: Kirigami.MessageType.Warning
                    text: "Your voice is only a little louder than the noise, so expect some mistakes. Moving the microphone away from the keyboard would help more than any setting."
                }
                RowLayout {
                    visible: page.phase === "result"
                    spacing: Kirigami.Units.largeSpacing
                    QQC2.Button { text: "Apply"; highlighted: true; onClicked: page.applySuggestion() }
                    QQC2.Button { text: "Discard"; onClicked: page.cancelTune() }
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    visible: page.phase === "error"
                    type: Kirigami.MessageType.Error
                    text: page.tuneError
                }
                QQC2.Button {
                    visible: page.phase === "error"
                    text: "Close"
                    onClicked: page.cancelTune()
                }
            }
        }
    }
}
