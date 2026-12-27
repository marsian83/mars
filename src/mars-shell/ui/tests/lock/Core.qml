pragma Singleton
import QtQuick

QtObject {
    readonly property var catalog: ["hypr.rise"]
    function call(verb: string, args: var, answered: var): void { answered(true, null) }
    function logged(what: string): var { return () => {} }
}
