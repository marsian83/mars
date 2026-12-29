pragma Singleton
import QtQuick

QtObject {
    readonly property int revision: 0
    function first(icons: var, revision: int): string { return "" }
}
