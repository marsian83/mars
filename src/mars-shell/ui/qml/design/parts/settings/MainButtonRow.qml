pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    required property SettingsPage page
    required property var input

    title: "Click with"
    sub: input.left_handed ? "The left one opens menus" : "The right one opens menus"
    pickOptions: [["Left", false], ["Right", true]]
    pickChosen: !!input.left_handed
    onPickMade: right => page.run("input.set", { left_handed: right }, null)
}
