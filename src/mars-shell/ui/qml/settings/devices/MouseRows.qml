pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: rows

    required property KeyboardPage page
    readonly property var input: page.input
    readonly property real defaultScrollSpeed: input.mouse_scroll_speed_default ?? 1

    width: parent ? parent.width : implicitWidth

    Header { text: "Mouse" }
    SettingsGroup {
        SliderRow {
            id: speedRow
            title: "Speed"
            from: -1
            to: 1
            step: 0.05
            position: rows.input.sensitivity ?? rows.page.defaultSensitivity
            value: rows.page.fromDefault(speedRow.snappedValue)
            settle: (value, done) => rows.page.set({ sensitivity: value }, done)
        }
        SettingsRow {
            title: "Acceleration"
            sub: rows.input.mouse_acceleration ?? true ? "Quick moves go further" : "The pointer goes exactly as far as your hand"
            trail: Component {
                Switch {
                    checked: rows.input.mouse_acceleration ?? true
                    act: (on, done) => rows.page.set({ mouse_acceleration: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Natural scrolling"
            sub: rows.input.natural_scroll_mouse ? "The page moves the way the wheel turns" : "The page moves against the wheel"
            trail: Component {
                Switch {
                    checked: rows.input.natural_scroll_mouse ?? false
                    act: (on, done) => rows.page.set({ natural_scroll_mouse: on }, done)
                }
            }
        }
        SliderRow {
            id: scrollRow
            title: "Scroll speed"
            from: 0.25
            to: 3
            step: 0.05
            position: rows.input.mouse_scroll_speed ?? rows.defaultScrollSpeed
            value: rows.page.percent(scrollRow.snappedValue / rows.defaultScrollSpeed)
            settle: (value, done) => rows.page.set({ mouse_scroll_speed: value }, done)
        }
        SettingsRow {
            title: "Click with"
            sub: rows.input.left_handed ? "The left one opens menus" : "The right one opens menus"
            pickMenu: rows.page.pageMenu
            pickOptions: [["Left", false], ["Right", true]]
            pickChosen: !!rows.input.left_handed
            onPickMade: right => rows.page.set({ left_handed: right }, null)
        }
        SettingsRow {
            title: "Middle-click pastes"
            sub: rows.input.middle_click_paste ?? true ? "Pastes the text you last selected" : ""
            trail: Component {
                Switch {
                    checked: rows.input.middle_click_paste ?? true
                    act: (on, done) => rows.page.set({ middle_click_paste: on }, done)
                }
            }
        }
    }
}
