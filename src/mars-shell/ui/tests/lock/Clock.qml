pragma Singleton
import QtQuick

QtObject {
    readonly property var minute: new Date(0)
    function format(pattern: string, moment: var): string { return "12:00" }
}
