pragma Singleton
import QtQuick

QtObject {
    property bool failing: false
    function call(command: string, args: var, answered: var): void {
        if (failing && answered)
            answered(false, {})
    }
    function logged(what: string): var { return () => {} }
}
