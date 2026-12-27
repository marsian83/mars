pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property string key
    required property var person
    required property bool canManage
    required property RowAccordion accordion
    readonly property string shownName: Format.personName(person)
    readonly property bool admin: person.admin ?? false
    readonly property int weekDays: 7
    readonly property string lastSignIn: person.last_sign_in ? `Last signed in ${daySaid(new Date(person.last_sign_in * 1000))}` : "No recent sign-in"
    signal adminAsked(bool on, var done)
    signal passwordAsked()
    signal removeAsked()

    function daySaid(when: date): string {
        const back = Format.daysBack(when)
        if (back <= 0)
            return "today"
        if (back === 1)
            return "yesterday"
        return back < weekDays ? `${back} days ago` : `on ${Format.longDate(when)}`
    }

    objectName: "users.person." + (person.name ?? "")
    size: "tall"
    leadControl: Component {
        Avatar {
            size: row.leadWidth
            name: row.shownName
            picture: row.person.picture ?? ""
        }
    }
    title: shownName
    sub: admin ? `Administrator · ${lastSignIn}` : lastSignIn
    clickable: true
    focusable: true
    expanded: accordion.opened === key
    onClicked: accordion.toggle(row, key)
    detail: Component {
        Column {
            SettingsRow {
                nested: true
                title: "Administrator"
                sub: row.canManage ? "Can add people and change the whole system" : "Only an administrator can change this"
                trail: Component {
                    Switch {
                        activeFocusOnTab: true
                        enabled: row.canManage
                        checked: row.admin
                        act: (on, done) => row.adminAsked(on, done)
                    }
                }
            }
            SettingsRow {
                objectName: row.objectName + ".password"
                nested: true
                title: "Set a new password…"
                sub: "If they forgot the old one"
                visible: row.canManage
                clickable: true
                focusable: true
                onClicked: row.passwordAsked()
            }
            SettingsRow {
                objectName: row.objectName + ".remove"
                nested: true
                title: `Remove ${row.shownName}…`
                destructive: true
                visible: row.canManage
                clickable: true
                focusable: true
                onClicked: row.removeAsked()
            }
        }
    }
}
