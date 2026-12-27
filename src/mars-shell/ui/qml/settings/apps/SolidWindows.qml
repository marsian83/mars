pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: solid

    required property var app
    required property bool ownWindow
    required property bool followed
    property var open: []
    property int fullAt: 0
    property var seen: ({})
    readonly property var chosen: windowsTopic.data.solid_apps ?? []
    readonly property var shipped: windowsTopic.data.solid_shipped ?? []
    readonly property list<string> chosenClasses: chosen.map(row => row.class)
    readonly property bool listIsFull: fullAt > 0 && chosenClasses.length >= fullAt
    readonly property bool known: classes.length > 0
    readonly property bool canSwitch: known && (on || !listIsFull)
    readonly property bool on: chosen.some(row => row.app === solid.app.id)
    readonly property string openClasses: clientsTopic.list.map(client => client.class).sort().join(" ")
    readonly property list<string> classesNow: [].concat(chosen, shipped, open).filter(row => row.app === solid.app.id).map(row => row.class)
        .concat(ownWindow ? [app.id.replace(/\.desktop$/, "")] : [])
    readonly property list<string> classes: !windowsTopic.ready ? [] : Array.from(new Set([].concat(seen[app.id] ?? [], Array.from(classesNow))))

    function classesWith(turnedOn: bool): list<string> {
        const others = chosenClasses.filter(name => !classes.includes(name))
        return turnedOn ? others.concat(classes) : others
    }
    function askOpen(): void {
        if (!followed || !clientsTopic.ready)
            return
        Core.call("windows.open_apps", {}, (ok, reply) => {
            if (!ok)
                return
            solid.open = reply.apps ?? []
            solid.fullAt = reply.full === true ? solid.chosenClasses.length : 0
        })
    }

    onOpenClassesChanged: askOpen()
    onChosenClassesChanged: askOpen()
    onClassesNowChanged: {
        const known = seen[app.id] ?? []
        if (classesNow.some(name => !known.includes(name)))
            seen = Object.assign({}, seen, { [app.id]: Array.from(new Set(known.concat(classesNow))) })
    }

    Topic { id: windowsTopic; name: solid.followed ? "windows" : "" }
    Topic { id: clientsTopic; name: solid.followed ? "hypr.clients" : ""; onReadyChanged: solid.askOpen() }
}
