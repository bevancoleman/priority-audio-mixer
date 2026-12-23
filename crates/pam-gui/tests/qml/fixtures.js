.pragma library

// What the daemon reports, as the pages receive it. Override any part with `over`.
function app(id, role, over) {
    return Object.assign({
        id: id, label: id, role: role, streams: 1, running: true, speaking: false, gain: 1.0,
        icon: null, match_by: "binary", match_value: id, mic: ""
    }, over || {})
}

function hotkey(id, over) {
    return Object.assign({
        id: id, label: "Talk to Mumble", trigger: "F9", mode: "hold", kind: "talk-to",
        target: "mumble", active: false, rpc: true, backend: "portal", bound: "F9", fired: true
    }, over || {})
}

function status(over) {
    return Object.assign({
        version: 1, profile: "ops", paused: false, talk_target: "mumble", default_target: "mumble", hearing: ["mumble"],
        priority: ["mumble", "discord"], leave_alone: [], hotkeys: [], ignored: [], others: [],
        detection: { start: 0.2, keep: 0.1, min_ms: 300, hold_ms: 800 },
        ducking: { chat: 0.5, game: 0.3, media: 0.2, attack_ms: 100, release_ms: 500 },
        cues: { enabled: true, volume: 0.3, osd: true },
        profiles: [{ id: "ops", label: "Ops", priority: ["mumble", "discord"] },
                   { id: "casual", label: "Casual", priority: ["discord"] }],
        apps: [app("mumble", "chat", { label: "Mumble" }), app("discord", "chat", { label: "Discord" }),
               app("music", "media", { label: "Music" })]
    }, over || {})
}
