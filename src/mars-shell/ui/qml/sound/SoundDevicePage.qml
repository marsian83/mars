pragma ComponentBehavior: Bound
import QtQuick

Page {
    id: page
    required property Sound panel
    required property SoundNames names
    name: "device"
    title: panel.deviceLabel(panel.tuned)

    readonly property var tuning: panel.tuning
    readonly property bool mic: panel.tunedIsMic
    backName: mic ? "Input" : "Output"
    readonly property var current: panel.audioState[mic ? "source" : "sink"] ?? null
    readonly property bool isDefault: !!current && current.name === panel.tuned
    readonly property var boostRange: [0, 24]

    function tuningLine(): string {
        if (!tuning || tuning.rack.length === 0)
            return "Off"
        const preset = names.presets[tuning.preset] ?? tuning.preset
        const on = tuning.rack.filter(stage => stage.on).map(stage => (names.kinds[stage.kind] ?? stage.kind).toLowerCase())
        return `${tuning.edited ? preset + ", Edited" : preset} · ${on.join(", ")}`
    }

    ScrollBox {
        width: parent.width
        maxHeight: Math.max(page.panel.mainHeight - Tokens.navHeight, Tokens.tallPageMaxHeight)

        Group {
            width: parent.width
            SettingsRow {
                objectName: "sound.device.tuning"
                title: page.mic ? "Voice Effects" : "Tuning"
                sub: page.tuningLine()
                chevron: true
                clickable: true
                onClicked: page.panel.openTuning(page.panel.tuned)
            }
            SoundParamRow {
                objectName: "sound.device.boost"
                visible: page.mic
                names: page.names
                label: "Mic Boost"
                unit: "dB"
                range: page.boostRange
                current: page.tuning ? page.tuning.boost : 0
                onMoved: v => Core.send("audio.effects.output", { device: page.panel.tuned, boost: v })
            }
            SettingsRow {
                visible: page.mic
                title: "Hear Yourself"
                sub: "Plays the mic, with its effects, on the output"
                trail: Component {
                    Switch {
                        objectName: "sound.device.hear"
                        checked: !!page.tuning && page.tuning.hear
                        act: (on, done) => page.panel.editEffects("audio.effects.output", { hear: on }, done)
                    }
                }
            }
            BalanceRow {
                objectName: "sound.device.balance"
                title: "Balance"
                visible: !page.mic
                balance: page.tuning ? page.tuning.balance : 0
                onMoved: v => Core.send("audio.effects.output", { device: page.panel.tuned, balance: v })
            }
            SettingsRow {
                visible: !page.mic
                title: "Allow Above 100%"
                sub: "Up to 153%, may distort"
                trail: Component {
                    Switch {
                        objectName: "sound.device.loud"
                        checked: !!page.tuning && page.tuning.loud
                        act: (on, done) => page.panel.editEffects("audio.effects.output", { loud: on }, done)
                    }
                }
            }
        }

        Gap { visible: !page.isDefault }
        Group {
            width: parent.width
            visible: !page.isDefault
            SettingsRow {
                objectName: "sound.device.use"
                title: page.mic ? "Use This Microphone" : "Play Everything Here"
                titleColor: Theme.accent
                clickable: true
                onClicked: page.panel.pick(page.mic ? "source" : "sink", page.panel.tuned)
            }
        }
    }
}
