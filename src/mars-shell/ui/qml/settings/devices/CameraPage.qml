pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var camera: cameraTopic.data
    readonly property var cameras: camera.cameras ?? []
    readonly property var selected: cameras.find(entry => entry.key === camera.selected) ?? null
    readonly property bool hasCamera: selected !== null
    readonly property string linkedPrefix: "link:"
    readonly property string linkedDevice: selected?.kind === "link" ? selected.key.slice(linkedPrefix.length) : ""
    readonly property var linkedLens: lensesTopic.data[linkedDevice] ?? null
    readonly property var lensNames: ({ "front": "Front", "back": "Back" })
    readonly property bool effectsOn: !!selected?.effects
    readonly property string framing: selected?.framing ?? "off"
    readonly property var flags: camera.flags ?? ({})
    readonly property bool powerKnown: camera.usage?.watts !== null && camera.usage?.watts !== undefined
    readonly property var presets: camera.presets ?? []
    readonly property var ranges: camera.ranges ?? ({})
    readonly property var values: camera.values ?? ({})
    readonly property string preset: camera.preset ?? ""
    readonly property bool known: camera.ranges !== undefined
    readonly property list<string> cameraKeys: ["exposure", "shadows", "denoise"]
    readonly property list<string> lookKeys: ["saturation", "contrast", "brightness", "skin", "sharpness"]
    readonly property list<string> percentKeys: ["saturation", "contrast"]
    readonly property list<string> offAtZeroKeys: ["skin", "denoise"]
    readonly property var labels: ({
        "exposure": ["Exposure", ""],
        "shadows": ["Shadows", "Lifts dark areas without blowing out a window"],
        "saturation": ["Saturation", ""],
        "contrast": ["Contrast", ""],
        "brightness": ["Brightness", ""],
        "skin": ["Skin tone", "Warms and evens faces only"],
        "denoise": ["Noise reduction", "Averages the still parts of the picture over several frames. Costs some processor time"],
        "sharpness": ["Sharpness", "Left softens, right sharpens and shows more grain"]
    })
    readonly property var fpsNames: ({ "30": "Smooth · 30", "15": "Less grain · 15" })
    readonly property var warmths: [{ key: -100, name: "Cool" }, { key: 0, name: "Auto" }, { key: 50, name: "Warm" }, { key: 100, name: "Extra warm" }]

    function shown(key: string, value: real): string {
        const whole = Math.round(value)
        if (percentKeys.includes(key))
            return `${whole}%`
        if (offAtZeroKeys.includes(key))
            return whole === 0 ? "Off" : `${whole}`
        return whole > 0 ? `+${whole}` : whole < 0 ? `−${-whole}` : "0"
    }
    function listed(names: var): string {
        return names.length === 1 ? names[0] : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`
    }
    function status(): string {
        if (camera.off)
            return "The camera is off. Press the camera key to turn it on."
        if (selected?.engine === "failed")
            return "The camera didn’t start. Trying again…"
        const others = selected?.apps ?? []
        if (others.length > 0)
            return `${listed(others)} ${others.length === 1 ? "is" : "are"} also using the camera`
        return preview.showing ? "" : "Starting the camera…"
    }
    Topic { id: cameraTopic; name: "camera" }
    Topic { id: lensesTopic; name: page.linkedDevice !== "" ? "link.lenses" : "" }
    aside: Menu { id: pageMenu }

    component ValueRow: SliderRow {
        id: valueRow
        required property string modelData
        readonly property var range: page.ranges[modelData] ?? ({})
        title: page.labels[modelData][0]
        sub: page.labels[modelData][1]
        from: range.min ?? 0
        to: range.max ?? 1
        step: range.step ?? 1
        position: page.values[modelData] ?? range.neutral ?? 0
        value: page.shown(modelData, snappedValue)
        act: (amount, done) => page.runFor(`camera.${valueRow.modelData}`, "camera.set", { values: { [valueRow.modelData]: amount } }, done)
    }

    head: [
        VideoCompare {
            id: preview
            width: Math.min(parent.width, Math.round(page.height * Tokens.previewShare * Tokens.cameraAspect))
            height: page.hasCamera ? Math.round(width / Tokens.cameraAspect) : 0
            x: Math.round((parent.width - width) / 2)
            visible: page.hasCamera
            source: page.hasCamera ? `camera:${page.selected.key}` : ""
            before: "Camera"
            after: "With your look"
        },
        PageNote {
            y: preview.y + preview.height
            visible: page.hasCamera
            topPadding: Tokens.pad
            horizontalAlignment: Text.AlignHCenter
            text: page.status()
        }
    ]

    listShown: page.known

    Gap {}
    EmptyState {
        visible: !page.hasCamera
        glyph: Tokens.glyphCamera
        text: page.camera.service ? "No camera is connected." : "The camera service isn’t running, so cameras can’t be shown."
    }
    SettingsGroup {
        visible: page.hasCamera
        SettingsRow {
            visible: page.cameras.length > 1
            title: "Camera"
            below: Component {
                PillRow {
                    choices: page.cameras.map(entry => ({ key: entry.key, name: entry.name }))
                    chosen: page.selected?.key ?? null
                    act: (key, done) => page.runFor("camera.select", "camera.select", { key: key }, done)
                }
            }
        }
        SettingsRow {
            visible: (page.linkedLens?.lenses.length ?? 0) > 1
            title: "Lens"
            below: Component {
                PillRow {
                    choices: (page.linkedLens?.lenses ?? []).map(lens => ({ key: lens, name: page.lensNames[lens] ?? lens }))
                    chosen: page.linkedLens?.lens ?? null
                    act: (lens, done) => page.runFor("link.lens", "link.lens", { key: page.linkedDevice, lens: lens }, done)
                }
            }
        }
        SettingsRow {
            title: "Effects"
            sub: !page.effectsOn ? "Off: apps get the camera’s own picture"
                : page.framing === "on" ? "Your look, noise reduction and Auto framing, for every app"
                : "Your look and noise reduction, for every app"
            trail: Component {
                Switch {
                    checked: !!page.flags.effects
                    act: (on, done) => page.runFor("camera.effects", "camera.set", { effects: on }, done)
                }
            }
        }
        SettingsRow {
            enabled: page.effectsOn && page.framing !== "unavailable"
            title: "Auto framing"
            sub: page.framing === "unavailable" ? "Not available: its face finder isn’t installed" : "Keeps the people in view centred, slowly panning and zooming"
            trail: Component {
                Switch {
                    checked: page.framing !== "unavailable" && !!page.flags.framing
                    act: (on, done) => page.runFor("camera.framing", "camera.set", { framing: on }, done)
                }
            }
        }
    }
    Gap { visible: page.hasCamera }
    SettingsGroup {
        visible: page.hasCamera
        enabled: page.effectsOn
        SettingsRow {
            title: "Preset"
            sub: page.camera.edited && page.preset !== "" ? `Edited from ${page.preset}. Pick it again to go back.` : ""
            below: Component {
                PillRow {
                    choices: page.presets.map(entry => ({ key: entry.name, name: entry.name }))
                    chosen: page.preset !== "" ? page.preset : null
                    unchosenShowsNone: true
                    reorderable: true
                    act: (name, done) => presetRows.pick(name, done)
                    onMoved: (from, to) => presetRows.arrange(from, to)
                }
            }
        }
        PresetRows {
            id: presetRows
            prefix: "camera"
            run: page.run
            menu: pageMenu
            names: page.presets.map(entry => entry.name)
            chosen: page.preset
            own: page.presets.some(entry => entry.own && entry.name === page.preset)
            onFailed: why => page.showFailure("camera.save", why)
        }
    }
    Gap { visible: page.hasCamera }
    SettingsGroup {
        visible: page.hasCamera
        SettingsRow {
            title: "Frame rate"
            sub: "Fewer frames let each one take in more light. Saves little power."
            below: Component {
                PillRow {
                    choices: (page.camera.fps_choices ?? []).map(fps => ({ key: fps, name: page.fpsNames[fps] ?? `${fps} fps` }))
                    chosen: page.camera.fps ?? null
                    act: (fps, done) => page.runFor("camera.fps", "camera.set", { fps: fps }, done)
                }
            }
        }
    }

    Header { text: "Camera"; above: Tokens.groupGap; visible: page.hasCamera }
    SettingsGroup {
        visible: page.hasCamera
        enabled: page.effectsOn
        SettingsRow {
            title: "Mirror"
            sub: "Flips the picture left to right, for every app"
            trail: Component {
                Switch {
                    checked: !!page.flags.mirror
                    act: (on, done) => page.runFor("camera.mirror", "camera.set", { mirror: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Warmth"
            sub: "Auto follows the room's light. The others settle in a second or two."
            below: Component {
                PillRow {
                    choices: page.warmths
                    chosen: page.warmths.some(entry => entry.key === page.values.warmth) ? page.values.warmth : null
                    unchosenShowsNone: true
                    act: (warmth, done) => page.runFor("camera.warmth", "camera.set", { values: { warmth: warmth } }, done)
                }
            }
        }
        Repeater {
            model: page.cameraKeys
            ValueRow {}
        }
    }

    Header { text: "Look"; above: Tokens.groupGap; visible: page.hasCamera }
    SettingsGroup {
        visible: page.hasCamera
        enabled: page.effectsOn
        Repeater {
            model: page.lookKeys
            ValueRow {}
        }
    }

    Header { text: "Usage"; above: Tokens.groupGap; visible: page.powerKnown }
    SettingsGroup {
        visible: page.powerKnown
        SettingsRow {
            title: "Laptop power"
            value: `${(page.camera.usage?.watts ?? 0).toFixed(1)} W`
            valueNum: true
        }
    }
    PageNote {
        topPadding: Tokens.pad
        visible: page.powerKnown
        text: "Noise reduction runs on the processor. The rest of your look runs on the graphics chip and adds no processor time you can measure."
    }
}
