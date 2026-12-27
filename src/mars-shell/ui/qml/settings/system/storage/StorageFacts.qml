import QtQuick

QtObject {
    id: facts

    property var disk: null
    property var rows: []
    property var drive: ({})
    readonly property bool known: disk !== null
    readonly property var safe: idsOf("safe")
    readonly property var look: idsOf("look").filter(id => row(id).known === "now")
    readonly property var big: idsOf("big")
    readonly property var rest: idsOf("rest")
    readonly property bool fromBefore: rows.some(row => row.known === "before")
    readonly property real filled: disk !== null && disk.total > 0 ? 1 - disk.free / disk.total : 0
    readonly property var parts: (drive.parts ?? []).map(part => Object.assign({ used: part.kind === "mars" ? filled : 0 }, part))
    readonly property var health: drive.health ?? null

    function idsOf(kind: string): var {
        return rows.filter(row => row.kind === kind).map(row => row.id)
    }
    function row(id: string): var {
        return rows.find(row => row.id === id)
            ?? { id: id, kind: "", bytes: 0, safe_bytes: 0, known: "not_yet", used_by: [], items: 0, names: [], folder: "" }
    }
}
