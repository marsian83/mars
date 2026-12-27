pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: choices

    required property AppsFacts facts
    required property AppsChanges changes
    required property SolidWindows solid
    required property var app
    required property bool alone
    required property bool followed
    readonly property bool own: facts.isOwn(app)
    readonly property var sender: sendersTopic.list.find(sender => sender.id === app.id) ?? null

    width: parent ? parent.width : implicitWidth

    Topic { id: sendersTopic; name: choices.followed ? "notify.apps" : "" }
    SenderChoices { id: levels; list: sendersTopic.list; act: null }
    Header { text: choices.alone ? "Choices" : "Everything else" }
    SettingsGroup {
        SettingsRow {
            title: "Open at login"
            visible: choices.app.came !== "hidden" || choices.facts.startsAtLogin(choices.app)
            trail: Component {
                Switch {
                    objectName: "apps.login"
                    checked: choices.facts.startsAtLogin(choices.app)
                    act: (on, done) => choices.changes.setAtLogin(choices.app, on, done)
                }
            }
        }
        SettingsRow {
            title: "Keep in Dock"
            sub: choices.facts.dockShown ? "" : "The dock shows when windows float"
            trail: Component {
                Switch {
                    objectName: "apps.dock"
                    checked: choices.facts.isInDock(choices.app)
                    act: (on, done) => choices.changes.setInDock(choices.app, on, done)
                }
            }
        }
        SettingsRow {
            visible: !choices.app.terminal
            title: "Always solid"
            subLines: 2
            sub: choices.solid.canSwitch ? "The desk never shows through its window"
                 : choices.solid.listIsFull ? "Too many apps are always solid already" : `Open ${choices.app.name} to choose this`
            trail: choices.solid.canSwitch ? solidSwitch : null
        }
        SettingsRow {
            visible: !choices.own
            objectName: "apps.notifications"
            title: "Notifications"
            value: choices.sender !== null ? levels.levelName(choices.sender) : sendersTopic.ready ? "None this week" : ""
            chevron: choices.sender !== null
            clickable: choices.sender !== null
            onClicked: choices.changes.openPage("notifications", choices.sender.name)
        }
        SettingsRow {
            visible: !!choices.app.package && !choices.own
            objectName: "apps.store"
            title: "See it in the Store"
            chevron: true
            clickable: true
            onClicked: choices.changes.openStore(choices.app)
        }
    }

    Component {
        id: solidSwitch
        Switch {
            objectName: "apps.solid"
            checked: choices.solid.on
            act: (on, done) => choices.changes.setSolid(choices.solid.classesWith(on), done)
        }
    }
}
