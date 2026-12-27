pragma ComponentBehavior: Bound
import QtQuick

Page {
    id: page
    required property Sound panel
    required property SoundNames names
    required property Menu menu
    name: "effect"
    title: stage ? (names.kinds[stage.kind] ?? stage.kind) : ""

    readonly property var stage: panel.stage
    readonly property string kind: stage ? stage.kind : ""
    readonly property var ranges: panel.effectsState.ranges ? (panel.effectsState.ranges[kind] ?? ({})) : ({})
    readonly property string at: "/" + panel.stageIndex
    readonly property int bandCount: kind === "equalizer" ? stage.bands.length : 0
    readonly property var transfer: panel.tuning && panel.tuning.transfers ? (panel.tuning.transfers[panel.stageIndex] ?? []) : []
    readonly property var curveRange: panel.effectsState.curve_range ?? [20, 20000]
    readonly property var handles: kind === "equalizer" && panel.tuning && panel.tuning.handles ? (panel.tuning.handles[panel.stageIndex] ?? []) : []
    property int chosenBand: -1
    property var heldBand: null
    property var draft: null
    readonly property var serverCurve: panel.tuning && panel.tuning.curve ? panel.tuning.curve : []
    readonly property var shownCurve: draftCurve()
    readonly property int sampleRate: 48000
    readonly property int draftHoldMs: 1500

    function bandDb(band: var, freq: real): real {
        const omega = 2 * Math.PI * band.freq / sampleRate
        const sin = Math.sin(omega)
        const cos = Math.cos(omega)
        const alpha = sin / (2 * band.q)
        const g = Math.pow(10, band.gain / 40)
        const shelf = 2 * Math.sqrt(g) * alpha
        const shapes = {
            bell: [[1 + alpha * g, -2 * cos, 1 - alpha * g], [1 + alpha / g, -2 * cos, 1 - alpha / g]],
            low_shelf: [[g * ((g + 1) - (g - 1) * cos + shelf), 2 * g * ((g - 1) - (g + 1) * cos), g * ((g + 1) - (g - 1) * cos - shelf)],
                        [(g + 1) + (g - 1) * cos + shelf, -2 * ((g - 1) + (g + 1) * cos), (g + 1) + (g - 1) * cos - shelf]],
            high_shelf: [[g * ((g + 1) + (g - 1) * cos + shelf), -2 * g * ((g - 1) + (g + 1) * cos), g * ((g + 1) + (g - 1) * cos - shelf)],
                         [(g + 1) - (g - 1) * cos + shelf, 2 * ((g - 1) - (g + 1) * cos), (g + 1) - (g - 1) * cos - shelf]],
            high_pass: [[(1 + cos) / 2, -(1 + cos), (1 + cos) / 2], [1 + alpha, -2 * cos, 1 - alpha]],
            low_pass: [[(1 - cos) / 2, 1 - cos, (1 - cos) / 2], [1 + alpha, -2 * cos, 1 - alpha]],
            notch: [[1, -2 * cos, 1], [1 + alpha, -2 * cos, 1 - alpha]]
        }
        const c = shapes[band.shape]
        if (!c)
            return 0
        const w = 2 * Math.PI * freq / sampleRate
        const magnitude = k => Math.hypot(k[0] + k[1] * Math.cos(w) + k[2] * Math.cos(2 * w), k[1] * Math.sin(w) + k[2] * Math.sin(2 * w))
        const copies = band.shape === "high_pass" || band.shape === "low_pass" ? 2 : 1
        return copies * 20 * Math.log10(magnitude(c[0]) / magnitude(c[1]))
    }
    function freqOf(i: int, n: int): real {
        return curveRange[0] * Math.pow(curveRange[1] / curveRange[0], i / (n - 1))
    }
    function draftCurve(): var {
        const n = serverCurve.length
        const now = draft && stage && stage.bands ? stage.bands[draft.index] : null
        if (!now || !stage.on || n < 2)
            return serverCurve
        return serverCurve.map((db, i) => {
            const freq = freqOf(i, n)
            return db - bandDb(now, freq) + bandDb(draft.band, freq)
        })
    }
    function curveAt(freq: real): real {
        const n = shownCurve.length
        const at = Math.log(freq / curveRange[0]) / Math.log(curveRange[1] / curveRange[0]) * (n - 1)
        const i = Math.max(0, Math.min(n - 2, Math.floor(at)))
        const share = Math.max(0, Math.min(1, at - i))
        return shownCurve[i] * (1 - share) + shownCurve[i + 1] * share
    }
    function sameBand(a: var, b: var): bool {
        return !!a && !!b && a.shape === b.shape && a.freq === b.freq && a.gain === b.gain && a.q === b.q
    }
    onStageChanged: if (draft && stage && stage.bands && sameBand(stage.bands[draft.index], draft.band) && !draftHold.running) draft = null
    Timer {
        id: draftHold
        interval: page.draftHoldMs
        onTriggered: page.draft = null
    }
    readonly property var newBand: ({ shape: "bell", freq: 1000, gain: 0, q: 1 })

    function hasGain(band: var): bool {
        return !!band && ["bell", "low_shelf", "high_shelf"].indexOf(band.shape) >= 0
    }
    function moveBand(index: int, freq: real, dbChange: real): void {
        const band = heldBand
        const gain = hasGain(band) ? names.rounded("dB", band.gain + dbChange) : band.gain
        const moved = { shape: band.shape, freq: names.rounded("Hz", freq), gain: gain, q: band.q }
        draft = { index: index, band: moved }
        draftHold.restart()
        panel.setEffect(`${at}/bands/${index}`, moved)
    }
    function bandMenu(item: Item, index: int): void {
        const shapes = Object.keys(names.shapes).map(shape => [names.shapes[shape], () => page.panel.setEffect(`${page.at}/bands/${index}/shape`, shape)])
        shapes.push(["Remove Band", () => page.panel.editEffects("audio.effects.remove", { path: `${page.at}/bands/${index}` }, null), "danger"])
        menu.under(item, shapes, `Band ${index + 1}`)
    }
    function move(by: int): void {
        const from = panel.stageIndex
        panel.editEffects("audio.effects.move", { from: from, to: from + by }, null)
        panel.stageIndex = from + by
    }
    function removeStage(item: Item): void {
        const index = panel.stageIndex
        menu.confirm(item, "Remove", `Remove ${title}?`, () => {
            page.pages.stepBack()
            page.panel.editEffects("audio.effects.remove", { path: `/${index}` }, null)
        })
    }

    component Params: Group {
        id: params
        required property var fields
        required property var values
        required property string path
        width: parent ? parent.width : 0
        Repeater {
            model: params.fields.length
            SoundParamRow {
                required property int index
                readonly property var field: params.fields[index] ?? ["", ""]
                readonly property string key: field[0]
                names: page.names
                label: field[1]
                unit: page.names.unitOf(page.kind, key)
                range: page.ranges[key] ?? [0, 1]
                current: params.values ? (params.values[key] ?? 0) : 0
                onMoved: v => page.panel.setEffect(`${params.path}/${key}`, v)
            }
        }
    }

    ScrollBox {
        width: parent.width
        maxHeight: Math.max(page.panel.mainHeight - Tokens.navHeight, Tokens.tallPageMaxHeight)

        Group {
            width: parent.width
            SettingsRow {
                title: "On"
                trail: Component {
                    Switch {
                        objectName: "sound.effect.on"
                        checked: !!page.stage && page.stage.on
                        act: (on, done) => page.panel.editEffects("audio.effects.set", { path: `${page.at}/on`, value: on }, done)
                    }
                }
            }
        }
        Footer { text: page.names.about[page.kind] ?? "" }

        ResponseCurve {
            objectName: "sound.curve"
            width: parent.width
            visible: page.kind === "equalizer" && points.length > 0
            points: page.shownCurve
            lowest: page.curveRange[0]
            highest: page.curveRange[1]
            marks: page.handles.map((handle, index) => {
                const freq = page.draft && page.draft.index === index ? page.draft.band.freq : handle[0]
                return { freq: freq, db: page.draft ? page.curveAt(freq) : handle[1], vertical: page.hasGain(page.stage.bands[index]) }
            })
            chosen: page.chosenBand
            onPicked: index => {
                page.chosenBand = index
                page.heldBand = page.stage.bands[index]
            }
            onMoved: (index, freq, dbChange) => page.moveBand(index, freq, dbChange)
            following: page.draft !== null
            addable: page.kind === "equalizer"
            onAdded: (freq, db) => page.panel.editEffects("audio.effects.insert", { path: `${page.at}/bands/-`, value: { shape: "bell", freq: page.names.rounded("Hz", freq), gain: page.names.rounded("dB", db), q: page.newBand.q } }, null)
        }

        TransferCurve {
            objectName: "sound.transfer"
            width: parent.width
            visible: points.length > 0
            points: page.transfer
            quietest: page.panel.effectsState.transfer_range ? page.panel.effectsState.transfer_range[0] : -60
        }
        Gap { wide: false }
        Params {
            fields: page.names.fields[page.kind] ?? []
            values: page.stage
            path: page.at
        }

        Repeater {
            model: page.bandCount
            Column {
                id: band
                required property int index
                readonly property var values: page.stage && page.stage.bands ? page.stage.bands[index] : null
                width: parent.width
                Header {
                    text: `Band ${band.index + 1} · ${band.values ? (page.names.shapes[band.values.shape] ?? "") : ""}`
                    trail: Component {
                        RowButton {
                            id: bandButton
                            glyph: Tokens.glyphMore
                            tip: "Shape or remove"
                            onClicked: page.bandMenu(bandButton, band.index)
                        }
                    }
                }
                Params {
                    fields: page.hasGain(band.values) ? page.names.bandFields : page.names.bandFields.filter(field => field[0] !== "gain")
                    values: band.values
                    path: `${page.at}/bands/${band.index}`
                }
            }
        }
        Gap { visible: page.kind === "equalizer" }
        Group {
            width: parent.width
            visible: page.kind === "equalizer"
            SettingsRow {
                objectName: "sound.band.add"
                title: "Add Band"
                titleColor: Theme.accent
                clickable: true
                onClicked: page.panel.editEffects("audio.effects.insert", { path: `${page.at}/bands/-`, value: page.newBand }, null)
            }
        }

        Repeater {
            model: page.kind === "multiband" ? 3 : 0
            Column {
                id: split
                required property int index
                readonly property var values: page.stage && page.stage.bands ? page.stage.bands[index] : null
                width: parent.width
                Header {
                    text: page.names.bandNames[split.index]
                    trail: Component {
                        Switch {
                            Accessible.name: page.names.bandNames[split.index]
                            checked: !!split.values && split.values.on
                            act: (on, done) => page.panel.editEffects("audio.effects.set", { path: `${page.at}/bands/${split.index}/on`, value: on }, done)
                        }
                    }
                }
                Params {
                    visible: !!split.values && split.values.on
                    fields: page.names.dynamicsFields
                    values: split.values
                    path: `${page.at}/bands/${split.index}`
                }
            }
        }

        Gap {}
        Group {
            width: parent.width
            SettingsRow {
                objectName: "sound.effect.earlier"
                visible: page.panel.stageIndex > 0
                title: "Move Earlier"
                clickable: true
                onClicked: page.move(-1)
            }
            SettingsRow {
                objectName: "sound.effect.later"
                visible: page.panel.stageIndex < page.panel.rack.length - 1
                title: "Move Later"
                clickable: true
                onClicked: page.move(1)
            }
            SettingsRow {
                objectName: "sound.effect.reset"
                title: "Reset"
                clickable: true
                onClicked: page.panel.editEffects("audio.effects.set", { path: page.at, value: { kind: page.kind, on: !!page.stage && page.stage.on } }, null)
            }
            SettingsRow {
                id: removeRow
                objectName: "sound.effect.remove"
                title: "Remove Effect"
                destructive: true
                clickable: true
                onClicked: page.removeStage(removeRow)
            }
        }
    }
}
