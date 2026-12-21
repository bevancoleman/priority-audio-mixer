pragma Singleton
import QtQuick

QtObject {
    // Words for what the daemon reports, so the pages stay plain.

    // The profile in effect, in words ("the Ops profile"), or "the profile in use" while the
    // daemon is not there to say which.
    function profileName(status) {
        const p = status && status.profiles ? status.profiles.find(x => x.id === status.profile) : undefined
        return p ? "the " + p.label + " profile" : "the profile in use"
    }

    function percent(gain) {
        return Math.round(gain * 100) + "%"
    }

    function roleName(role) {
        return { chat: "Voice", game: "Game", media: "Media" }[role] || role
    }

    // What an app is doing, in a few words.
    function stateText(app, paused) {
        if (app.speaking) return "speaking"
        // The daemon sees audio streams, and (every couple of seconds) whether the program is
        // running. Discord opens no stream until you join a voice channel.
        if (app.streams === 0) return app.running ? "running, no audio yet" : "not running"
        if (paused) return "paused"
        if (app.gain < 0.995) return "ducked " + percent(app.gain)
        // A stream only says the app has audio open. A chat has one while you are in its channel.
        return app.role === "chat" ? "connected" : "streaming audio"
    }

    // The rows of the Now page, highest priority first: chats in the profile's order, then games, then media, each in
    // config order.
    function orderedApps(status) {
        if (!status) return []
        const rank = id => {
            const i = status.priority.indexOf(id)
            return i < 0 ? 1000 : i
        }
        const chats = status.apps.filter(a => a.role === "chat").sort((a, b) => rank(a.id) - rank(b.id))
        const ofRole = role => status.apps.filter(a => a.role === role)
        return chats.concat(ofRole("game"), ofRole("media"))
    }

    // What a hotkey does, for its chip: "hold: Mumble", "press: profile Casual".
    function hotkeyText(h, status) {
        const how = h.mode === "hold" ? "hold" : "press"
        if (h.kind === "mute-all") return how + ": mute all chats"
        if (h.kind === "profile") {
            const p = status.profiles.find(x => x.id === h.target)
            return how + ": profile " + (p ? p.label : h.target)
        }
        const a = status.apps.find(x => x.id === h.target)
        return how + ": talk to " + (a ? a.label : h.target)
    }

    // "Voice 1" for the highest-priority chat, and so on.
    function roleLabel(app, status) {
        if (app.role !== "chat") return roleName(app.role)
        return "Voice " + (status.priority.indexOf(app.id) + 1)
    }

    function worstSeverity(findings) {
        const order = { ok: 0, info: 1, warn: 2, error: 3 }
        let worst = "ok"
        for (const f of findings) if (order[f.severity] > order[worst]) worst = f.severity
        return worst
    }

    function summary(findings) {
        const problems = findings.filter(f => f.severity === "warn" || f.severity === "error").length
        if (problems === 0) return "all good"
        return problems === 1 ? "1 thing needs attention" : problems + " things need attention"
    }

    // Where the microphone really goes: the chats that have it open, and why that is not the chat
    // the hotkeys or the profile point at when it is not.
    // The chord text the daemon understands (`Ctrl+Shift+F9`) for a key press, or "" for a press
    // that is only a modifier or a key it has no name for. `modifiers` is Qt's bit mask.
    function chordFromKey(key, modifiers) {
        let name = ""
        if (key >= Qt.Key_F1 && key <= Qt.Key_F24) name = "F" + (key - Qt.Key_F1 + 1)
        else if (key >= Qt.Key_A && key <= Qt.Key_Z) name = String.fromCharCode(key)
        else if (key >= Qt.Key_0 && key <= Qt.Key_9) name = String.fromCharCode(key)
        else {
            const named = {}
            named[Qt.Key_Space] = "Space"
            named[Qt.Key_Tab] = "Tab"
            named[Qt.Key_Escape] = "Esc"
            named[Qt.Key_Insert] = "Insert"
            named[Qt.Key_Delete] = "Delete"
            named[Qt.Key_Home] = "Home"
            named[Qt.Key_End] = "End"
            named[Qt.Key_PageUp] = "PageUp"
            named[Qt.Key_PageDown] = "PageDown"
            named[Qt.Key_Up] = "Up"
            named[Qt.Key_Down] = "Down"
            named[Qt.Key_Left] = "Left"
            named[Qt.Key_Right] = "Right"
            named[Qt.Key_Pause] = "Pause"
            named[Qt.Key_ScrollLock] = "ScrollLock"
            named[Qt.Key_CapsLock] = "CapsLock"
            name = named[key] ?? ""
        }
        if (name === "") return ""
        let chord = ""
        if (modifiers & Qt.ControlModifier) chord += "Ctrl+"
        if (modifiers & Qt.AltModifier) chord += "Alt+"
        if (modifiers & Qt.ShiftModifier) chord += "Shift+"
        if (modifiers & Qt.MetaModifier) chord += "Meta+"
        return chord + name
    }

    // What a hotkey does, in words.
    function hotkeyDoes(hotkey, status) {
        const how = hotkey.mode === "hold" ? "Hold" : "Press"
        if (hotkey.kind === "mute-all") return how + " to mute every chat's microphone"
        if (hotkey.kind === "profile") {
            const p = (status.profiles || []).find(x => x.id === hotkey.target)
            return how + " to switch to the " + (p ? p.label : hotkey.target) + " profile"
        }
        const app = status.apps.find(a => a.id === hotkey.target)
        return how + " to talk to " + (app ? app.label : hotkey.target)
    }

    // How a hotkey is registered, in words.
    function hotkeyState(hotkey) {
        switch (hotkey.backend) {
        case "unbound": return "No key yet. Add one with Edit."
        case "invalid": return "The daemon does not know the key “" + hotkey.trigger + "”. Edit it."
        case "pending": return "Registering. If Plasma asks, confirm the shortcut."
        case "evdev": return "Read straight from the keyboard"
        case "none": return "Could not be registered"
        case "portal":
            if (hotkey.bound === "")
                return "Registered with Plasma, which reported no key for it. Check Plasma's shortcut settings."
            if (hotkey.bound.toLowerCase() === hotkey.trigger.toLowerCase())
                return "Registered with Plasma"
            return "Plasma bound it to " + hotkey.bound + ", not " + hotkey.trigger + ". Change it in Plasma's shortcut settings."
        }
        return ""
    }

    function micDestination(status) {
        if (!status) return ""
        const name = id => {
            const app = status.apps.find(a => a.id === id)
            return app ? app.label : id
        }
        const hearing = status.hearing || []
        // Paused, nothing is switched: every chat with an open microphone hears you.
        if (status.paused) {
            return hearing.length === 0 ? "Nobody has an open microphone"
                : hearing.map(name).join(" and ") + " (the mixer is paused)"
        }
        const target = status.apps.find(a => a.id === status.talk_target)
        const missing = hearing.indexOf(status.talk_target) < 0 && target
            ? " (" + target.label + this.micWhy(target) + ")"
            : ""
        if (hearing.length === 0) return "Nobody" + missing
        return hearing.map(name).join(" and ") + missing
    }

    // What an app's microphone state means, for a tooltip.
    // Why an app is not hearing you, when it has no open microphone.
    function micWhy(app) {
        if (app.mic !== "") return " has its microphone muted"
        return app.running ? " is open, but not in a voice channel" : " is not running"
    }
    function micText(app) {
        if (app.mic === "open") return "Its microphone is open: it hears you"
        if (app.mic === "muted") return "Its microphone is muted by Priority Audio Mixer, because another chat has the microphone"
        if (app.mic === "muted-other") return "Its microphone is muted by something else, so it hears nothing. It may be muted inside the app, or in a volume mixer"
        return app.running ? "No microphone stream: it is open but not in a voice channel or call" : ""
    }
}
