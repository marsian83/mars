pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var input: inputTopic.data
    readonly property var layouts: input.layouts ?? []
    readonly property bool severalLayouts: layouts.length > 1
    readonly property bool roomForLayouts: layouts.length < mostLayouts
    readonly property string switchWith: input.switch_with ?? ""
    readonly property int mostLayouts: 4
    readonly property real defaultSensitivity: input.sensitivity_default ?? 0
    readonly property real defaultScrollSpeed: input.scroll_speed_default ?? 1
    readonly property var copilot: input.copilot_key ?? null
    readonly property var dictation: dictationTopic.data
    readonly property bool dictationSupported: dictation.state !== "unsupported"
    readonly property var copilotChoices: [["Dictation", "dictation"], ["Right Ctrl", "right_ctrl"], ["Super + Shift", "super_shift"]]

    function set(change: var, then: var): void {
        run("input.set", change, then)
    }
    function setLayouts(list: var): void {
        set({ layouts: list.map(entry => ({ layout: entry.layout, variant: entry.variant })) }, null)
    }
    function others(index: int): var {
        return layouts.filter((_, at) => at !== index)
    }
    function percent(fraction: real): string {
        return `${Math.round(fraction * 100)}%`
    }
    function copilotOptions(): var {
        return copilotChoices.filter(option => option[1] !== "dictation" || dictationSupported || copilot.wanted === "dictation")
    }
    function copilotNote(): string {
        const wanted = copilotChoices.find(option => option[1] === copilot.wanted)?.[0] ?? ""
        const meanwhile = dictationSupported ? "Until then the key dictates." : "Until then the key does nothing."
        if (copilot.choice !== copilot.wanted)
            return copilot.installed ? `The key couldn't be set up as ${wanted}. ${meanwhile}`
                                     : `${wanted} needs the mars-copilot plugin, which isn't loaded in Hyprland. ${meanwhile}`
        if (copilot.wanted === "dictation" && !dictationSupported)
            return dictation.message ?? ""
        if (!copilot.holds && copilot.wanted !== "dictation")
            return "This key can't be held: tap it, then press the other key."
        return ""
    }
    function fromDefault(speed: real): string {
        const whole = Math.round((speed - defaultSensitivity) * 100)
        return whole > 0 ? `+${whole}%` : whole < 0 ? `−${-whole}%` : "Default"
    }

    Topic { id: inputTopic; name: "input" }
    Topic { id: dictationTopic; name: page.copilot ? "dictate.setup" : "" }
    aside: [
        Menu { id: rowMenu },
        AddLayoutDialog {
            id: addDialog
            taken: page.layouts
            run: page.run
            onPicked: layout => page.setLayouts(page.layouts.concat([layout]))
        }
    ]

    Header { text: "Keyboard"; first: true }
    SettingsGroup {
        Repeater {
            model: page.layouts
            SettingsRow {
                id: layoutRow
                required property var modelData
                required property int index
                title: layoutRow.modelData.name
                sub: layoutRow.index === 0 && page.severalLayouts ? "Used at login" : ""
                lead: Tokens.glyphKeyboard
                trail: Component {
                    Row {
                        spacing: Tokens.controlGap
                        Button {
                            visible: layoutRow.index > 0
                            text: "Make first"
                            filled: true
                            onClicked: page.setLayouts([layoutRow.modelData].concat(page.others(layoutRow.index)))
                        }
                        Button {
                            visible: page.severalLayouts
                            text: "Remove"
                            filled: true
                            onClicked: page.setLayouts(page.others(layoutRow.index))
                        }
                    }
                }
            }
        }
        SettingsRow {
            title: page.roomForLayouts ? "Type in another language or layout." : "Four layouts is the most."
            titleColor: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            trail: Component {
                Button {
                    text: "Add layout…"
                    filled: true
                    enabled: page.roomForLayouts
                    onClicked: addDialog.begin()
                }
            }
        }
        SettingsRow {
            visible: page.severalLayouts
            title: "Switch layouts with"
            pickMenu: rowMenu
            pickOptions: [["Alt + Space", "alt_space"], ["Alt + Shift", "alt_shift"], ["Ctrl + Shift", "ctrl_shift"], ["Caps Lock", "caps"]]
            pickChosen: page.switchWith
            onPickMade: key => page.set({ switch_with: key }, null)
        }
        SettingsRow {
            visible: page.switchWith !== "caps" || !page.severalLayouts
            title: "Caps Lock acts as"
            pickMenu: rowMenu
            pickOptions: [["Caps Lock", "caps"], ["Ctrl", "ctrl"], ["Escape", "escape"], ["Nothing", "off"]]
            pickChosen: page.input.caps ?? "caps"
            onPickMade: key => page.set({ caps: key }, null)
        }
        SettingsRow {
            visible: page.copilot !== null
            title: "Copilot key acts as"
            sub: page.copilot ? page.copilotNote() : ""
            pickMenu: rowMenu
            pickOptions: page.copilot ? page.copilotOptions() : []
            pickChosen: page.copilot ? page.copilot.wanted : ""
            onPickMade: key => page.set({ copilot_key: key }, null)
        }
        SliderRow {
            id: delayRow
            title: "Delay until repeat"
            from: 150
            to: 1000
            step: 10
            position: page.input.repeat_delay ?? 600
            value: `${delayRow.snappedValue} ms`
            settle: (value, done) => page.set({ repeat_delay: Math.round(value) }, done)
        }
        SliderRow {
            id: rateRow
            title: "Key repeat rate"
            from: 10
            to: 80
            step: 1
            position: page.input.repeat_rate ?? 40
            value: `${rateRow.snappedValue} a second`
            settle: (value, done) => page.set({ repeat_rate: Math.round(value) }, done)
        }
        SettingsRow {
            title: "Try it here"
            trail: Component {
                Field { placeholder: "Hold down a key" }
            }
        }
    }

    Header { text: "Pointer" }
    SettingsGroup {
        SliderRow {
            id: speedRow
            title: "Pointer speed"
            from: -1
            to: 1
            step: 0.05
            position: page.input.sensitivity ?? page.defaultSensitivity
            value: page.fromDefault(speedRow.snappedValue)
            settle: (value, done) => page.set({ sensitivity: value }, done)
        }
        SettingsRow {
            title: "Natural scrolling"
            sub: "The page moves the way the wheel turns."
            trail: Component {
                Switch {
                    checked: !!page.input.natural_scroll_mouse
                    act: (on, done) => page.set({ natural_scroll_mouse: on }, done)
                }
            }
        }
    }

    Header {
        visible: !!page.input.has_touchpad
        text: "Touchpad"
    }
    SettingsGroup {
        visible: !!page.input.has_touchpad
        SettingsRow {
            title: "Tap to click"
            trail: Component {
                Switch {
                    checked: page.input.tap_to_click ?? true
                    act: (on, done) => page.set({ tap_to_click: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Natural scrolling"
            sub: "The page moves with your fingers."
            trail: Component {
                Switch {
                    checked: page.input.natural_scroll_touchpad ?? true
                    act: (on, done) => page.set({ natural_scroll_touchpad: on }, done)
                }
            }
        }
        SliderRow {
            id: scrollRow
            title: "Scroll speed"
            from: 0.1
            to: 2
            step: 0.05
            position: page.input.scroll_speed ?? page.defaultScrollSpeed
            value: page.percent(scrollRow.snappedValue / page.defaultScrollSpeed)
            settle: (value, done) => page.set({ scroll_speed: value }, done)
        }
    }
}
