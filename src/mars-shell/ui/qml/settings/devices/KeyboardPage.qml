pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var input: inputTopic.data
    readonly property alias pageMenu: rowMenu
    readonly property var layouts: input.layouts ?? []
    readonly property bool severalLayouts: layouts.length > 1
    readonly property bool roomForLayouts: layouts.length < KeyboardWords.mostLayouts
    readonly property string switchWith: input.switch_with ?? ""
    readonly property real defaultSensitivity: input.sensitivity_default ?? 0

    function set(change: var, then: var): void {
        run("input.set", change, then)
    }
    function setLayouts(list: var): void {
        set({ layouts: list.map(entry => ({ layout: entry.layout, variant: entry.variant })) }, null)
    }
    function others(index: int): var {
        return layouts.filter((_, at) => at !== index)
    }
    function moreHolds(): string {
        const holds = []
        if (input.copilot_key)
            holds.push("Copilot key")
        holds.push("accents")
        if (input.number_pad)
            holds.push("Num Lock")
        if ((input.keyboards ?? []).length > 0)
            holds.push("Mac keyboards")
        const listed = holds.join(", ")
        return listed.charAt(0).toUpperCase() + listed.slice(1)
    }
    function percent(fraction: real): string {
        return `${Math.round(fraction * 100)}%`
    }
    function fromDefault(speed: real): string {
        const whole = Math.round((speed - defaultSensitivity) * 100)
        return whole > 0 ? `+${whole}%` : whole < 0 ? `−${-whole}%` : "Default"
    }

    Topic { id: inputTopic; name: "input" }
    subpages: MoreKeyboardPage { page: page }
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
            title: page.roomForLayouts ? "Add layout…" : "Four layouts is the most"
            titleColor: page.roomForLayouts ? Theme.accent : Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            clickable: page.roomForLayouts
            onClicked: addDialog.begin()
        }
        SettingsRow {
            visible: page.severalLayouts
            title: "Switch layouts with"
            pickMenu: rowMenu
            pickOptions: KeyboardWords.switchKeys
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
    }

    Header { text: "Holding a key down" }
    SettingsGroup {
        RepeatDelayRow {
            page: page
            input: page.input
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

    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "More keyboard settings"
            sub: page.moreHolds()
            chevron: true
            clickable: true
            onClicked: page.enter("more")
        }
    }

    TouchpadRows {
        visible: !!page.input.has_touchpad
        page: page
    }
    MouseRows {
        visible: !!page.input.has_mouse
        page: page
    }
}
