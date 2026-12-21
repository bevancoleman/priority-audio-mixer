import QtQuick

// Stands in for the Rust `Backend`: the same properties the pages read, and every method the
// pages call, which only records that it was called.
QtObject {
    property bool connected: true
    property bool micLive: true
    property int micPermille: 0
    property string statusJson: ""
    property string findingsJson: ""
    property string levelsJson: ""

    // Every call made, as [name, ...arguments].
    property var calls: []
    function record(name, args) {
        calls = calls.concat([[name].concat(Array.from(args))])
    }
    function called(name) {
        return calls.filter(c => c[0] === name)
    }

    function setPaused() { record("setPaused", arguments) }
    function setProfile() { record("setProfile", arguments) }
    function setPriority() { record("setPriority", arguments) }
    function setDefaultTarget() { record("setDefaultTarget", arguments) }
    function leaveAlone() { record("leaveAlone", arguments) }
    function unmuteMicrophone() { record("unmuteMicrophone", arguments) }
    function watchLevels() { record("watchLevels", arguments) }
    function runChecks() { record("runChecks", arguments) }
    function startDaemon() { record("startDaemon", arguments) }
    function addApp() { record("addApp", arguments) }
    function editApp() { record("editApp", arguments) }
    function removeApp() { record("removeApp", arguments) }
    function ignoreProgram() { record("ignoreProgram", arguments) }
    function addProfile() { record("addProfile", arguments) }
    function cloneProfile() { record("cloneProfile", arguments) }
    function renameProfile() { record("renameProfile", arguments) }
    function deleteProfile() { record("deleteProfile", arguments) }
}
