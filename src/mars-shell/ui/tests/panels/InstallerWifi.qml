pragma Singleton
import QtQuick

QtObject {
    property bool watching
    property bool listed: true
    property var networks: []
    property string joining
    property string failed
    property string connected
    signal joinChanged()

    function join(ssid: string, password: string): void {
        joining = ssid
        failed = ""
        joinChanged()
    }
    function end(why: string): void {
        joining = ""
        failed = why
        joinChanged()
    }
    function forgetFailure(): void { failed = "" }
}
