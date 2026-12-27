pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var arrangement: arrangementTopic.data
    readonly property var things: arrangement.things ?? []
    readonly property var devices: arrangement.devices ?? []
    readonly property var device: devices.find(entry => entry.id === picked) ?? null
    readonly property var choices: arrangement.choices ?? ({})
    readonly property var trying: arrangement.trying ?? null
    readonly property var backlight: displayTopic.data.backlight ?? null
    readonly property var monitors: displayTopic.data.monitors ?? ({})
    readonly property var thing: things.find(entry => entry.id === picked && entry.use !== "off")
                                 ?? things.find(entry => entry.use !== "off" && !entry.internal)
                                 ?? things.find(entry => entry.use === "main") ?? null
    property string picked
    property bool answered: false
    readonly property string allDisplaysReach: "Applies to all mirrored and extended displays."
    readonly property Component allDisplaysNote: Component {
        Column {
            padding: Tokens.pad
            Txt {
                role: "sub"
                text: page.allDisplaysReach
            }
        }
    }

    function goingBack(): string {
        const left = trying ? trying.left : 0
        return `Going back in ${left} ${left === 1 ? "second" : "seconds"}.`
    }
    function followTrial(): void {
        if (trying === null) {
            answered = false
            keep.withdraw()
            return
        }
        if (answered)
            return
        if (!keep.isOpen)
            keep.askWithAnswer("Keep these settings?", goingBack(), "Keep", confirmed => page.answerTrial(confirmed))
        keep.text = goingBack()
    }
    function answerTrial(keeps: bool): void {
        if (trying === null)
            return
        answered = true
        run(keeps ? "arrangement.keep" : "arrangement.revert", {}, null)
    }
    onTryingChanged: followTrial()
    Component.onCompleted: Core.call("display.monitors_read", {}, Core.logged("arrangement: monitors_read"))

    Topic { id: arrangementTopic; name: "arrangement" }
    Topic { id: displayTopic; name: "display" }
    Topic { id: wallpaperTopic; name: "wallpaper" }

    head: [
        ArrangementPicture {
            id: picture
            width: parent.width
            height: Tokens.arrangementPicture
            visible: page.things.length > 0
            things: page.things
            devices: page.devices
            wallpaper: wallpaperTopic.data
            picked: page.device ? page.device.id : page.thing ? page.thing.id : ""
            menu: rowMenu
            onChose: id => page.picked = id
            onPlaced: (id, at, settled) => page.run("arrangement.place", { id: id, x: at.x, y: at.y }, settled)
            onMadeMain: id => page.run("arrangement.main", { id: id }, null)
            onTurnedOn: id => {
                page.picked = id
                page.run("arrangement.use", { id: id, use: "extend" }, null)
            }
            onAdvanced: advancedDialog.open()
        }
    ]

    listShown: page.thing !== null

    Gap {}
    DeviceSettings {
        width: parent.width
        visible: page.device !== null
        thing: page.device ?? ({})
        act: page.run
    }
    ScreenSettings {
        visible: page.device === null
        width: parent.width
        thing: page.thing ?? ({})
        things: page.things
        backlight: page.backlight
        monitors: page.monitors
        wallpaper: wallpaperTopic.data
        menu: rowMenu
        act: page.run
    }
    Header {
        text: "All Displays"
        trail: Component {
            GlyphButton {
                id: reachButton
                glyph: Tokens.glyphInfo
                tip: page.allDisplaysReach
                onClicked: {
                    rowMenu.overChoices = page.allDisplaysNote
                    rowMenu.under(reachButton, [], "")
                }
            }
        }
    }
    NightLightGroup {
        night: displayTopic.data.nightlight ?? ({})
        menu: rowMenu
        act: page.run
    }

    aside: [
        Menu { id: rowMenu },
        WindowDialog {
            id: advancedDialog
            title: "Advanced"
            firstFocus: doneButton
            buttons: Button {
                id: doneButton
                kind: "primary"
                text: "Done"
                onClicked: advancedDialog.close()
            }
            SettingsGroup {
                SettingsRow {
                    title: "When the lid closes with a screen connected"
                    pickMenu: rowMenu
                    pickOptions: [["Keep working", "keep"], ["Sleep", "sleep"]]
                    pickChosen: page.choices.lid
                    onPickMade: lid => page.run("arrangement.choose", { lid: lid }, null)
                }
                SettingsRow {
                    title: "When a new screen is plugged in"
                    pickMenu: rowMenu
                    pickOptions: [["Ask", "ask"], ["Extend", "extend"], ["Mirror", "mirror"]]
                    pickChosen: page.choices.new_screen
                    onPickMade: choice => page.run("arrangement.choose", { new_screen: choice }, null)
                }
                SettingsRow {
                    title: "Remember the arrangement for each set of screens"
                    trail: Component {
                        Switch {
                            checked: !!page.choices.remember
                            act: (on, done) => page.run("arrangement.choose", { remember: on }, done)
                        }
                    }
                }
                SettingsRow {
                    title: "Quiet notifications while mirroring"
                    trail: Component {
                        Switch {
                            checked: !!page.choices.quiet_while_mirroring
                            act: (on, done) => page.run("arrangement.choose", { quiet_while_mirroring: on }, done)
                        }
                    }
                }
            }
        },

        ConfirmDialog {
            id: keep
            cancelText: "Go back"
        }
    ]
}
