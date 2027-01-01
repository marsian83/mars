import QtQuick

Txt {
    visible: InstallerWifi.failed !== ""
    role: "danger"
    wrapMode: Text.Wrap
    text: InstallerWords.wifi[InstallerWifi.failed] ?? ""
}
