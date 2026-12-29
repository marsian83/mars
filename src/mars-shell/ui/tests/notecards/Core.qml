pragma Singleton
import QtQuick

QtObject {
    function call(command: string, args: var, answered: var): void {}
    function logged(what: string): var { return () => {} }
}
