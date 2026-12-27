pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var idle: idleTopic.data

    Topic { id: notifyTopic; name: "notify" }
    Topic { id: sendersTopic; name: "notify.apps" }
    Topic { id: idleTopic; name: "idle" }
    aside: Menu { id: menu }

    QuietNow {
        roomy: true
        told: QuietTold { notify: notifyTopic.data }
        onLiftAsked: page.run("notify.lift", {}, null)
    }
    Senders {
        list: sendersTopic.list
        wanted: page.wantedRow
        known: sendersTopic.ready
        menu: menu
        act: (change, done) => page.run("notify.app", change, done)
    }
    QuietTimes {
        page: page
        notify: notifyTopic.data
        senders: sendersTopic.list
        menu: menu
    }

    Header { text: "Lock screen and sounds" }
    SettingsGroup {
        LockShowsRow {
            title: "Lock screen shows"
            idle: page.idle
            act: (shows, done) => page.run("idle.set", { lock_screen: { notifications: shows } }, done)
        }
        SettingsRow {
            objectName: "notifications.sounds"
            title: "Sounds"
            sub: "Choose what plays for a new notification"
            chevron: true
            clickable: true
            onClicked: page.run("settings.open", { page: "sounds", row: "Notifications" }, null)
        }
    }
}
