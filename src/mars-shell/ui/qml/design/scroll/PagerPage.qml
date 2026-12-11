pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: page

    property Pager pager: null
    property string key
    property var entry: null
    property int place: 0
    readonly property bool current: entry !== null && place === 0
    readonly property real offset: pager?.offsetNow ?? 0

    x: (offset + place) * (pager?.page ?? 0)
    width: pager?.width ?? 0
    height: pager?.height ?? 0
    visible: current || entry !== null && place * offset < 0
    enabled: current
}
