import QtQuick

Item {
    property string connector
    property Item backdrop
    property rect backdropArea
    readonly property real room: 40

    function centreOf(name: string): real {
        return width / 2
    }
}
