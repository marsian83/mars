import QtQuick

QtObject {
    id: facts

    property var disk: null
    property var rows: []
    property var order: []
    property var lastTold: ({})
    property var grew: null
    property bool isHeld: false
    property bool keepsRoom: false
    property var keptFrom: null
    property var drive: ({})
    readonly property bool known: disk !== null && (rows.length > 0 || !disk.counting)
    readonly property bool settled: known && !disk.counting
    readonly property var safe: idsOf("safe")
    readonly property var look: idsOf("look")
    readonly property var big: idsOf("big")
    readonly property var rest: idsOf("rest")
    readonly property bool fromBefore: rows.some(row => row.known === "before")
    readonly property real filled: disk !== null && disk.total > 0 ? 1 - disk.free / disk.total : 0
    readonly property var parts: (drive.parts ?? []).map(part => Object.assign({ used: part.kind === "mars" ? filled : 0 }, part))
    readonly property var health: drive.health ?? null

    onRowsChanged: {
        for (const row of rows)
            lastTold[row.id] = row
        followOrder()
        followRoom()
    }
    onDiskChanged: {
        followGrowth()
        followRoom()
    }
    onIsHeldChanged: {
        followOrder()
        followGrowth()
        followRoom()
    }

    function take(newDisk: var, newRows: var): void {
        rows = newRows
        disk = newDisk
    }
    function followOrder(): void {
        const wanted = rows.map(row => row.id)
        const standsAlready = wanted.length === order.length && wanted.every((id, i) => id === order[i])
        const holds = isHeld && order.some(id => wanted.includes(id))
        if (!standsAlready && !holds)
            order = wanted
    }
    function followGrowth(): void {
        const now = disk?.grew ?? null
        if (!isHeld || disk === null || (now === null) === (grew === null))
            grew = now
    }
    function followRoom(): void {
        const isCounting = disk?.counting === true
        if (!isCounting && isHeld)
            return
        keepsRoom = isCounting
        if (!isCounting)
            keptFrom = null
        else if (rows.some(row => row.known === "before"))
            keptFrom = disk.counted_at ?? null
    }
    function idsOf(kind: string): var {
        return order.filter(id => row(id).kind === kind)
    }
    function row(id: string): var {
        const nothing = { bytes: 0, safe_bytes: 0, known: "now", used_by: [], items: 0, names: [], folder: "", asks_first: false }
        return rows.find(row => row.id === id) ?? Object.assign({ id: id, kind: "" }, lastTold[id], nothing)
    }
}
