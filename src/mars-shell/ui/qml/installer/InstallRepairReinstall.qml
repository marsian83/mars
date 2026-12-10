pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    title: InstallerWords.repair.reinstallTitle
    line: InstallerWords.repair.reinstallLine
    nextText: InstallerWords.repair.reinstall
    nextEnabled: Engine.connected
    onProceeded: {
        busy = true
        flow.orderRepair({ kind: "reinstall_keep_files" }, () => page.busy = false)
    }

    Group {
        width: page.bodyWidth

        SettingsRow {
            title: InstallerWords.repair.stays
            value: InstallerWords.repair.staysWhat
        }
        SettingsRow {
            title: InstallerWords.repair.replaced
            value: InstallerWords.repair.replacedWhat
        }
        SettingsRow {
            title: InstallerWords.repair.keptAside
            value: InstallerWords.repair.keptAsideWhat
        }
    }
}
