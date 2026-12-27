pragma Singleton
import QtQuick

QtObject {
    readonly property string clockPattern: "HH:mm"
    readonly property string clockWeekdayPattern: "dddd"
    function personName(person: var): string { return person?.full_name ?? "" }
    function barClock(moment: var): string { return "12:00" }
}
