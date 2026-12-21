pragma Singleton
import QtQuick

QtObject {
    // Words for what the daemon reports, so the pages stay plain.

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
}
