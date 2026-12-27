pragma ComponentBehavior: Bound
import QtQuick

Field {
    id: field

    property bool stepsWhenEmpty: false
    signal stepped(int step)

    kind: "search"
    placeholder: "Search"
    onKeyPressed: event => {
        if (event.key === Qt.Key_Escape && field.text !== "") {
            field.clear()
            event.accepted = true
            return
        }
        if (event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab)
            return
        const step = ListKeys.step(event)
        if (step !== 0 && (field.text !== "" || field.stepsWhenEmpty)) {
            field.stepped(step)
            event.accepted = true
        }
    }
}
