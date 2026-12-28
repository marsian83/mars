.pragma library

const beat = { lead: 550, mod: 130, key: 300, tap: 260, between: 750, rest: 320, linger: 1700, type: 95, stroke: 140, dent: 120 }
const shake = { strokesToGrow: 4, firstGrowth: 0.45, growthPerStroke: 0.12, holdMs: 700 }
const fingerWords = ["", "one", "two", "three", "four", "five"]
const directionWords = { "← →": "left or right", "↑ ↓": "up or down", "↑": "up", "↓": "down", "←": "left", "→": "right" }
const windowDefaults = { ws: 0, shown: true, lifted: false, solid: false, dented: false, sunk: false, buttons: false }
const sceneDefaults = {
    windows: [], focus: 0, ws: 0, split: 0.5, splitY: 0.5, group: null, bar: true, cover: false, gaps: true,
    panel: "", query: 0, osd: "", level: 0.5, toasts: 0, toastKind: "message", night: false, dark: false, locked: false,
    flash: false, flashWindow: false, thumb: "", swatch: false, overview: false, zoom: 1, pointer: null,
    pressed: false, cross: false, anchor: null, shoot: false, recording: false, lens: false, ring: false,
    pill: false, typed: 0, marked: false, grow: 0, brisk: false, dock: false, pulse: -1
}

function tiles(split, splitY) {
    const s = split, r = 1 - split, t = splitY
    return {
        full: [0, 0, 1, 1], left: [0, 0, s, 1], right: [s, 0, r, 1], top: [0, 0, 1, t], bottom: [0, t, 1, 1 - t],
        rightTop: [s, 0, r, t], rightBottom: [s, t, r, 1 - t], pseudo: [s + r * 0.15, 0.2, r * 0.7, 0.6],
        nextColumn: [s, 0, 0.5, 1], float: [0.22, 0.12, 0.56, 0.7], floatMoved: [0.4, 0.24, 0.56, 0.7], floatWide: [0.22, 0.12, 0.7, 0.84]
    }
}

function win(app, tile, more) {
    return Object.assign({ app: app, tile: tile }, more ?? {})
}

const two = { windows: [win("editor", "left"), win("terminal", "right")] }
const three = { windows: [win("editor", "left"), win("terminal", "rightTop"), win("chat", "rightBottom")] }
const spread = { windows: [win("editor", "left"), win("terminal", "right"), win("browser", "full", { ws: 1 }), win("chat", "full", { ws: 2 })] }
const grouped = Object.assign({}, three, { group: { tile: "full", members: [0, 1, 2], active: 0 } })

function scene(base, more) {
    return Object.assign({}, base, more ?? {})
}

function at(index, patch) {
    return { windows: { [index]: patch } }
}

function also(...patches) {
    const out = {}
    for (const patch of patches)
        for (const key in patch)
            out[key] = key === "windows" ? Object.assign({}, out.windows, patch.windows) : patch[key]
    return out
}

function opening(app) {
    return {
        scene: { windows: [win("editor", "full"), win(app, "right", { shown: false })] },
        taps: [[null, also(at(0, { tile: "left" }), at(1, { shown: true }), { focus: 1 })]]
    }
}

function osd(kind, levels) {
    return {
        scene: scene(two, { level: levels[0] }),
        taps: levels.slice(1).map(level => [null, { osd: kind, level: level }]),
        after: [{ wait: beat.linger, set: { osd: "" } }]
    }
}

function toggled(kind, on, off) {
    return { scene: scene(two, { osd: "" }), taps: [[null, { osd: on }], [null, { osd: off }]], after: [{ wait: beat.linger, set: { osd: "" } }] }
}

function region(finish) {
    return { scene: scene(two), steps: mods => keyed(mods, [[null, { shoot: true, cross: true, pointer: [0.28, 0.26] }]]).concat([
        { wait: beat.between, set: { pressed: true, anchor: [0.28, 0.26] } },
        { wait: beat.type, set: { pointer: [0.7, 0.72] } },
        { wait: beat.between, set: { pressed: false, shoot: false, cross: false, flash: true } },
        { wait: beat.tap, set: Object.assign({ flash: false, pointer: null }, finish) },
        { wait: beat.linger }
    ]) }
}

function windowShot(thumb) {
    return { scene: scene(two), taps: [[null, { flashWindow: true }, { flashWindow: false, thumb: thumb }]] }
}

function typing(from, words) {
    const out = []
    for (let word = from + 1; word <= words; word++)
        out.push({ wait: beat.type, set: { typed: word } })
    return out
}

function swipe(fingers, from, to, set) {
    return [
        { wait: beat.between, touch: { n: fingers, x: from[0], y: from[1], spread: from[2] ?? 0 } },
        { wait: beat.tap, slide: { x: to[0], y: to[1], spread: to[2] ?? 0 }, set: set },
        { wait: beat.between, untouch: true }
    ]
}

function shaking(strokes) {
    const out = [{ wait: beat.lead, set: { brisk: true } }]
    for (let stroke = 0; stroke < strokes; stroke++) {
        const grown = stroke + 1 - shake.strokesToGrow
        const set = { pointer: stroke % 2 === 0 ? [0.32, 0.42] : [0.68, 0.36] }
        if (grown >= 0)
            set.grow = Math.min(1, shake.firstGrowth + grown * shake.growthPerStroke)
        out.push({ wait: beat.stroke, set: set })
    }
    return out.concat([{ wait: shake.holdMs, set: { grow: 0 } }, { wait: beat.linger, set: { brisk: false } }])
}

function pressing(spots) {
    const out = []
    spots.forEach(([window, spot]) => {
        out.push({ wait: beat.between, set: { pointer: spot, focus: window } })
        out.push({ wait: beat.between, set: also(at(window, { dented: true }), { pressed: true }) })
        out.push({ wait: beat.dent, set: also(at(window, { dented: false }), { pressed: false }) })
    })
    return out.concat([{ wait: beat.linger }])
}

function reaching(button) {
    return [
        { wait: beat.lead, set: at(1, { buttons: true }) },
        { wait: beat.between, set: { pointer: button } },
        { wait: beat.between, set: { pressed: true } },
        { wait: beat.dent, set: also(at(1, { sunk: true, buttons: false }), { pressed: false, focus: 0 }) },
        { wait: beat.linger }
    ]
}

function gestured(base, swipes) {
    return { scene: base, steps: mods => holdMods(mods).concat(...swipes, [{ wait: beat.rest, release: true }, { wait: beat.linger }]) }
}

const scripts = {
    "open-terminal": opening("terminal"),
    "open-files": opening("files"),
    "open-browser": opening("browser"),
    "open-chat": opening("chat"),
    "open-vault": opening("vault"),
    "open-calculator": opening("calculator"),
    "dock": { scene: scene(two), taps: [[null, { dock: true }], [null, { dock: false }]] },
    "close": { scene: scene(two, { focus: 1 }), taps: [[null, also(at(1, { shown: false }), at(0, { tile: "full" }), { focus: 0 })]] },
    "split": { scene: scene(two), taps: [[null, also(at(0, { tile: "top" }), at(1, { tile: "bottom" }))], [null, also(at(0, { tile: "left" }), at(1, { tile: "right" }))]] },
    "pseudo": { scene: scene(two, { focus: 1 }), taps: [[null, at(1, { tile: "pseudo" })], [null, at(1, { tile: "right" })]] },
    "float": { scene: scene(two, { focus: 1 }), taps: [[null, also(at(1, { tile: "float", lifted: true }), at(0, { tile: "full" }))], [null, also(at(1, { tile: "right", lifted: false }), at(0, { tile: "left" }))]] },
    "fullscreen": { scene: scene(two), taps: [[null, also(at(0, { tile: "fullscreen" }), { cover: true })], [null, also(at(0, { tile: "left" }), { cover: false })]] },
    "minimize": { scene: { windows: [win("editor", "float"), win("chat", "float", { lifted: true })], focus: 1, dock: true }, taps: [[null, also(at(1, { sunk: true }), { focus: 0 })], [null, also(at(1, { sunk: false }), { focus: 1 })]] },
    "window-buttons": {
        scene: { windows: [win("editor", "full"), win("chat", "float", { lifted: true })], focus: 1, pointer: [0.5, 0.62], dock: true },
        still: at(1, { buttons: true }),
        steps: () => reaching([0.673, 0.185])
    },
    "maximize": { scene: scene(two), taps: [[null, at(0, { tile: "full" })], [null, at(0, { tile: "left" })]] },
    "column-width": { scene: { windows: [win("editor", "left"), win("terminal", "nextColumn")] }, taps: [[null, { split: 2 / 3 }], [null, { split: 1 }], [null, { split: 1 / 3 }], [null, { split: 0.5 }]] },
    "focus": { scene: scene(three), taps: [["→", { focus: 1 }], ["↓", { focus: 2 }], ["←", { focus: 0 }]] },
    "swap": { scene: scene(two), taps: [["→", also(at(0, { tile: "right" }), at(1, { tile: "left" }))], ["←", also(at(0, { tile: "left" }), at(1, { tile: "right" }))]] },
    "cycle": { scene: scene(three), taps: [[null, { focus: 1 }], [null, { focus: 2 }], [null, { focus: 0 }]] },
    "resize-x": { scene: scene(two, { focus: 1 }), taps: key => [[null, { split: key === "-" ? 0.42 : 0.58 }], [null, { split: key === "-" ? 0.34 : 0.66 }]] },
    "resize-y": { scene: scene(three, { focus: 1 }), taps: key => [[null, { splitY: key === "-" ? 0.4 : 0.6 }], [null, { splitY: key === "-" ? 0.3 : 0.7 }]] },
    "drag-move": {
        scene: { windows: [win("editor", "full"), win("chat", "float", { lifted: true })], focus: 1, pointer: [0.5, 0.3] },
        taps: [[null, also(at(1, { tile: "floatMoved" }), { pressed: true, pointer: [0.68, 0.42] }), { pressed: false }, 1100]]
    },
    "drag-resize": {
        scene: { windows: [win("editor", "full"), win("chat", "float", { lifted: true })], focus: 1, pointer: [0.78, 0.82] },
        taps: [[null, also(at(1, { tile: "floatWide" }), { pressed: true, pointer: [0.92, 0.96] }), { pressed: false }, 1100]]
    },
    "workspace": { scene: scene(spread), taps: [["2", { ws: 1, focus: 2 }], ["3", { ws: 2, focus: 3 }], ["1", { ws: 0, focus: 0 }]] },
    "move-to-workspace": { scene: { windows: [win("editor", "left"), win("terminal", "right"), win("chat", "full", { ws: 2 })], focus: 1 }, taps: [["2", also(at(1, { ws: 1 }), at(0, { tile: "full" }), { focus: 0, pulse: 1 }), { pulse: -1 }]] },
    "workspace-next": { scene: scene(spread), taps: [[null, { ws: 1 }], [null, { ws: 2 }]] },
    "workspace-previous": { scene: scene(spread, { ws: 2, focus: 3 }), taps: [[null, { ws: 1 }], [null, { ws: 0 }]] },
    "overview": { scene: scene(spread), taps: [[null, { overview: true }], [null, { overview: false }]] },
    "group": { scene: scene(two), taps: [[null, { group: { tile: "left", members: [0], active: 0 } }], [null, { group: null }]] },
    "group-out": {
        scene: scene(two, { group: { tile: "full", members: [0, 1], active: 1 }, focus: 1 }),
        taps: [[null, also(at(1, { tile: "right" }), { group: { tile: "left", members: [0], active: 0 } })]]
    },
    "group-into": {
        scene: scene(two, { group: { tile: "left", members: [0], active: 0 }, focus: 1 }),
        taps: [["←", { group: { tile: "full", members: [0, 1], active: 1 } }]]
    },
    "group-next": { scene: scene(grouped), taps: [[null, { group: { tile: "full", members: [0, 1, 2], active: 1 }, focus: 1 }], [null, { group: { tile: "full", members: [0, 1, 2], active: 2 }, focus: 2 }]] },
    "group-previous": { scene: scene(grouped, { group: { tile: "full", members: [0, 1, 2], active: 2 }, focus: 2 }), taps: [[null, { group: { tile: "full", members: [0, 1, 2], active: 1 }, focus: 1 }], [null, { group: { tile: "full", members: [0, 1, 2], active: 0 }, focus: 0 }]] },
    "group-pick": { scene: scene(grouped), taps: [["3", { group: { tile: "full", members: [0, 1, 2], active: 2 }, focus: 2 }], ["2", { group: { tile: "full", members: [0, 1, 2], active: 1 }, focus: 1 }]] },
    "launcher": { scene: scene(two), taps: [[null, { panel: "launcher" }]], after: typing(0, 4).map(step => ({ wait: step.wait, set: { query: step.set.typed } })).concat([{ wait: beat.linger }]) },
    "shortcuts": { scene: scene(two), taps: [[null, { panel: "shortcuts" }]], after: typing(0, 3).map(step => ({ wait: step.wait, set: { query: step.set.typed } })).concat([{ wait: beat.linger }]) },
    "power": { scene: scene(two), taps: [[null, { panel: "power" }]] },
    "activity": { scene: scene(two), taps: [[null, { panel: "activity" }]] },
    "transparency": { scene: scene(two), taps: [[null, at(0, { solid: true })], [null, at(0, { solid: false })]] },
    "gaps": { scene: scene(three), taps: [[null, { gaps: false }], [null, { gaps: true }]] },
    "night-light": { scene: scene(two), taps: [[null, { night: true }], [null, { night: false }]] },
    "dismiss": { scene: scene(two, { toasts: 2 }), taps: [[null, { toasts: 1 }]] },
    "dismiss-all": { scene: scene(two, { toasts: 3 }), taps: [[null, { toasts: 0 }]] },
    "clipboard": { scene: scene(two), taps: [[null, { panel: "clipboard" }]] },
    "emoji": { scene: scene(two), taps: [[null, { panel: "emoji" }]] },
    "notifications": { scene: scene(two), taps: [[null, { panel: "notifications" }]] },
    "lens": {
        scene: scene(two),
        taps: [[null, { lens: true, pointer: [0.62, 0.5] }]],
        after: [{ wait: beat.between, set: { ring: true } }, { wait: beat.between, set: { panel: "lens" } }, { wait: beat.linger }]
    },
    "bar": { scene: scene(two), taps: [[null, { bar: false }], [null, { bar: true }]] },
    "setup": { scene: scene(two), taps: [[null, { toasts: 1, toastKind: "updated" }]] },
    "color-pick": {
        scene: scene(two),
        taps: [[null, { cross: true, pointer: [0.3, 0.3] }]],
        after: [{ wait: beat.type, set: { pointer: [0.72, 0.4] } }, { wait: beat.between, set: { pressed: true } },
            { wait: beat.tap, set: { pressed: false, cross: false, pointer: null, swatch: true } }, { wait: beat.linger }]
    },
    "shot-region": region({ thumb: "picture" }),
    "shot-region-copy": region({ thumb: "copied" }),
    "shot-window": windowShot("picture"),
    "shot-window-copy": windowShot("copied"),
    "record": region({ recording: true }),
    "record-copy": region({ recording: true }),
    "dictate": {
        scene: scene(two),
        say: "Hold Copilot and talk; let go to type it",
        steps: mods => holdMods(mods).concat([{ wait: beat.key, key: null, set: { pill: true } },
            { wait: 1500, lift: true, set: { pill: false } }], typing(0, 5), [{ wait: beat.linger }])
    },
    "dictate-again": { scene: scene(two), taps: [[null, { typed: 1 }]], after: typing(1, 5).concat([{ wait: beat.linger }]) },
    "dictate-learn": { scene: scene(two, { typed: 5, marked: true }), taps: [[null, { toasts: 1, toastKind: "learned" }]] },
    "dictation-window": { scene: scene(two), taps: [[null, { panel: "dictation" }]] },
    "osd-mute": toggled("mute", "mute", "volume"),
    "osd-mic": toggled("mic", "mic-off", "mic"),
    "osd-touchpad": toggled("touchpad", "touchpad-off", "touchpad"),
    "osd-touchpad-on": { scene: scene(two), taps: [[null, { osd: "touchpad" }]], after: [{ wait: beat.linger, set: { osd: "" } }] },
    "osd-touchpad-off": { scene: scene(two), taps: [[null, { osd: "touchpad-off" }]], after: [{ wait: beat.linger, set: { osd: "" } }] },
    "osd-camera": toggled("camera", "camera-off", "camera"),
    "osd-camera-on": { scene: scene(two), taps: [[null, { osd: "camera" }]], after: [{ wait: beat.linger, set: { osd: "" } }] },
    "osd-camera-off": { scene: scene(two), taps: [[null, { osd: "camera-off" }]], after: [{ wait: beat.linger, set: { osd: "" } }] },
    "osd-keyboard-up": osd("keyboard", [0.2, 0.4, 0.7, 1]),
    "osd-keyboard-down": osd("keyboard", [1, 0.7, 0.4, 0.2]),
    "osd-keyboard-cycle": osd("keyboard", [0.4, 0.7, 1, 0, 0.4]),
    "open-arrangement": { scene: { windows: [win("editor", "left"), win("terminal", "right"), win("arrangement", "float", { shown: false, lifted: true })] }, taps: [[null, also(at(2, { shown: true }), { focus: 2 })]] },
    "osd-volume-up": osd("volume", [0.4, 0.5, 0.6, 0.7]),
    "osd-volume-down": osd("volume", [0.7, 0.6, 0.5, 0.4]),
    "osd-brightness-up": osd("brightness", [0.4, 0.5, 0.6, 0.7]),
    "osd-brightness-down": osd("brightness", [0.7, 0.6, 0.5, 0.4]),
    "media-next": { scene: scene(two), taps: [[null, { osd: "next" }]], after: [{ wait: beat.linger, set: { osd: "" } }] },
    "media-previous": { scene: scene(two), taps: [[null, { osd: "previous" }]], after: [{ wait: beat.linger, set: { osd: "" } }] },
    "media-play": toggled("play", "pause", "play"),
    "sleep": { scene: scene(two), taps: [[null, { dark: true }]] },
    "lock": { scene: scene(two), taps: [[null, { locked: true }]] },
    "shake": { scene: scene(two, { pointer: [0.5, 0.4] }), still: { grow: 1 }, steps: () => shaking(9) },
    "press-in": { scene: scene(two, { pointer: [0.5, 0.8] }), still: also(at(0, { dented: true }), { pointer: [0.18, 0.3], pressed: true }), steps: () => pressing([[0, [0.18, 0.3]], [1, [0.6, 0.3]]]) },
    "swipe-workspace": gestured(scene(spread), [swipe(3, [0.72, 0.5], [0.28, 0.5], { ws: 1, focus: 2 }), swipe(3, [0.28, 0.5], [0.72, 0.5], { ws: 0, focus: 0 })]),
    "swipe-fullscreen": gestured(scene(two), [swipe(3, [0.5, 0.75], [0.5, 0.25], also(at(0, { tile: "fullscreen" }), { cover: true }))]),
    "pinch-zoom": gestured(scene(two, { pointer: [0.3, 0.3] }), [swipe(2, [0.5, 0.5, 0.08], [0.5, 0.5, 0.3], { zoom: 2 }), swipe(2, [0.5, 0.5, 0.3], [0.5, 0.5, 0.08], { zoom: 1 })]),
    "zoom-in": { scene: scene(two, { pointer: [0.3, 0.3] }), taps: [[null, { zoom: 1.4 }], [null, { zoom: 2 }]] },
    "zoom-out": { scene: scene(two, { pointer: [0.3, 0.3], zoom: 2 }), taps: [[null, { zoom: 1.4 }], [null, { zoom: 1 }]] },
    "zoom-off": { scene: scene(two, { pointer: [0.3, 0.3], zoom: 2 }), taps: [[null, { zoom: 1 }]] },
    "swipe-overview": gestured(scene(spread), [swipe(4, [0.5, 0.75], [0.5, 0.25], { overview: true }), swipe(4, [0.5, 0.25], [0.5, 0.75], { overview: false })]),
    "pinch-overview": gestured(scene(spread), [swipe(4, [0.5, 0.5, 0.3], [0.5, 0.5, 0.08], { overview: true }), swipe(4, [0.5, 0.5, 0.08], [0.5, 0.5, 0.3], { overview: false })]),
    "swipe-screenshot": gestured(scene(two), [swipe(3, [0.5, 0.25], [0.5, 0.75], { flash: true }), [{ wait: beat.tap, set: { flash: false, thumb: "picture" } }]])
}

const plain = { scene: scene(two), taps: [[null, {}]] }

function holdMods(count) {
    const out = []
    for (let index = 0; index < count; index++)
        out.push({ wait: index === 0 ? beat.lead : beat.mod, hold: index })
    return out
}

function keyed(mods, taps) {
    const out = holdMods(mods)
    taps.forEach((tap, index) => {
        out.push({ wait: index === 0 && mods > 0 ? beat.key : index === 0 ? beat.lead : beat.between, key: tap[0], set: tap[1] })
        out.push({ wait: tap[3] ?? beat.tap, lift: true, set: tap[2] })
    })
    return out
}

function script(demo) {
    return scripts[demo] ?? plain
}

function start(chosen) {
    const begun = Object.assign({}, sceneDefaults, chosen.scene)
    begun.windows = begun.windows.map(window => Object.assign({}, windowDefaults, window))
    return begun
}

function steps(chosen, mods, key) {
    if (chosen.steps)
        return chosen.steps(mods)
    const taps = typeof chosen.taps === "function" ? chosen.taps(key) : chosen.taps
    const tail = chosen.after ?? [{ wait: beat.rest, release: true }, { wait: beat.linger }]
    return keyed(mods, taps).concat(chosen.after ? [{ wait: beat.rest, release: true }] : [], tail)
}

function merged(current, patch) {
    const next = Object.assign({}, current, patch)
    if (patch.windows)
        next.windows = current.windows.map((window, index) => Object.assign({}, window, patch.windows[index] ?? {}))
    return next
}

function stillScene(chosen, mods, key) {
    const begun = start(chosen)
    if (chosen.still)
        return merged(begun, chosen.still)
    const played = steps(chosen, mods, key)
    const lingers = played.findIndex(step => step.wait === beat.linger)
    const scenes = [begun]
    played.slice(0, lingers < 0 ? played.length : lingers).filter(step => step.set)
          .forEach(step => scenes.push(merged(scenes[scenes.length - 1], step.set)))
    const changed = scenes.filter(scene => JSON.stringify(scene) !== JSON.stringify(begun))
    const last = scenes[scenes.length - 1]
    return changed.includes(last) ? last : changed[0] ?? begun
}

function said(chosen, caps) {
    if (chosen.say)
        return chosen.say
    const fingersAt = caps.findIndex(cap => cap.endsWith(" fingers"))
    const mods = caps.slice(0, fingersAt >= 0 ? fingersAt : caps.length - 1)
    const hold = mods.length ? `Hold ${mods.join(" + ")}, ` : ""
    const act = fingersAt >= 0 ? gestureWords(caps[fingersAt], caps[fingersAt + 1]) : keyWords(caps[caps.length - 1])
    return hold === "" ? act[0].toUpperCase() + act.slice(1) : hold + act
}

function gestureWords(fingers, direction) {
    const count = fingerWords[parseInt(fingers)] ?? fingers
    return direction === "Pinch" ? `spread or pinch ${count} fingers` : `swipe ${count} fingers ${directionWords[direction] ?? direction}`
}

function keyWords(key) {
    return key.endsWith(" drag") ? `drag with the ${key.split(" ")[0].toLowerCase()} button` : `press ${key}`
}
