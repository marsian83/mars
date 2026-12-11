pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: viewerFolder

    required property string folder
    required property string order
    required property string path
    required property var details
    readonly property list<string> orders: ["name", "modified", "size", "kind"]
    readonly property string sorting: orders.includes(order.replace(/-desc$/, "")) ? order : "name"
    readonly property Topic listing: Topic {
        name: viewerFolder.folder !== "" ? `files.folder/${viewerFolder.sorting}/hidden/all/${Core.segment(viewerFolder.folder)}` : ""
    }
    readonly property var items: listing.list.filter(row => row.kind === "image" || row.kind === "pdf")
    readonly property int at: items.findIndex(row => row.path === path)
    readonly property var current: withDetails(at >= 0 ? items[at] : standIn())
    property string lastListed
    readonly property var shown: at >= 0 || lastListed === path ? items : details ? [standIn()] : []

    function noteListed(): void {
        if (items.some(row => row.path === path))
            lastListed = path
    }
    onAtChanged: noteListed()
    onPathChanged: noteListed()

    function standIn(): var {
        if (!details)
            return {}
        return { path: path, name: path.split("/").pop(), kind: details.kind ?? "", modified: details.modified }
    }
    function withDetails(row: var): var {
        if (!details || row.path !== path)
            return row
        return Object.assign({}, row, { animated: details.animated === true })
    }
}
