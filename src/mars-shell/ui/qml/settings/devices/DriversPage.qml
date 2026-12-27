pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool seen: OnScreen.shown
    readonly property var devices: driverChanges.devices
    readonly property var needing: devices.filter(device => device.card !== null)
    readonly property var others: devices.filter(device => device.card === null)
    readonly property bool allBuiltIn: needing.length === 0
    readonly property int firmwareWaiting: firmwareTopic.data.count ?? 0
    readonly property bool acting: acts.running
    readonly property var fixes: driverChanges.fixes

    function act(device: var, action: var, from: Item): void {
        if (driverChanges.busy && ["keep", "again", "restart"].includes(action.do))
            return
        switch (action.do) {
        case "change":
            driverChanges.change(device.id, (device.choices ?? []).find(choice => choice.id === action.choice))
            break
        case "keep":
            acts.run("keep", done => page.run("drivers.keep", {}, done))
            break
        case "again":
            pageMenu.confirm(from, "Restart", "Restart now to try NVIDIA’s driver again? Save your work first.", () => page.tryAgain())
            break
        case "restart":
            restart.ask(from)
            break
        case "add_fingerprint":
            run("settings.open", { page: "fingerprint" }, null)
            break
        case "store":
            run("store.open", { page: "installed" }, null)
            break
        }
    }
    function tryAgain(): void {
        acts.run("again", done => page.run("drivers.again", {}, (ok, reply) => {
            done(ok, reply)
            if (ok)
                restart.send("session.reboot")
        }))
    }

    aside: [
        Menu { id: pageMenu },
        DriverChanges {
            id: driverChanges
            shown: page.seen
            onAsked: page.showFailure("", "")
            onFailed: problem => page.showFailure("drivers.job", problem)
        },
        DriverReport { id: report }
    ]
    RestartAsk {
        id: restart
        menu: pageMenu
        onFailed: problem => page.showFailure("session.reboot", problem)
    }
    InFlight { id: acts }

    listShown: driverChanges.ready

    Topic { id: firmwareTopic; name: page.seen ? "store.firmware_waiting" : "" }

    Gap {}
    PageNote { visible: driverChanges.pageNotice !== ""; text: driverChanges.pageNotice }

    Repeater {
        model: page.needing.length
        DriverCard {
            required property int index
            width: page.contentWidth
            device: page.needing[index] ?? ({})
            changes: driverChanges
            held: page.acting
            onActed: (action, from) => page.act(device, action, from)
        }
    }

    Header { text: "Firmware"; above: Tokens.groupGap; visible: page.firmwareWaiting > 0 }
    SettingsGroup {
        visible: page.firmwareWaiting > 0
        SettingsRow {
            title: page.firmwareWaiting === 1 ? "An update is ready" : `${page.firmwareWaiting} updates are ready`
            sub: "Firmware is the software inside the hardware itself"
            trail: Component {
                Button {
                    text: "Open the Store"
                    filled: true
                    onClicked: page.run("store.open", { page: "installed" }, null)
                }
            }
        }
    }

    Header { text: page.allBuiltIn ? "In this computer" : "Also in this computer"; above: Tokens.groupGap; visible: page.others.length > 0 }
    SettingsGroup {
        visible: page.others.length > 0
        Repeater {
            model: page.others.length
            SettingsRow {
                required property int index
                readonly property var device: page.others[index] ?? ({})
                title: device.name ?? ""
                titleLines: 2
                sub: device.about ?? ""
                value: device.module ?? (device.kind === "processor" ? "" : "No driver")
            }
        }
    }
    PageNote { visible: page.allBuiltIn; text: "Nothing to install. These drivers come with Mars." }

    Header { text: driverChanges.laptop ? "Set up for your laptop" : "Set up for your computer"; above: Tokens.groupGap; visible: page.fixes.length > 0 }
    SettingsGroup {
        visible: page.fixes.length > 0
        Repeater {
            model: page.fixes.length
            SettingsRow {
                required property int index
                readonly property var fix: page.fixes[index] ?? ({})
                title: fix.part ?? ""
                sub: fix.summary ?? ""
                subLines: 2
            }
        }
    }

    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "Something not working?"
            sub: "Make a report to add to a bug report or forum post"
            trail: Component {
                Button {
                    objectName: "drivers.makeReport"
                    text: "Make a report…"
                    filled: true
                    onClicked: report.begin()
                }
            }
        }
    }
}
