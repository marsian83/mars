pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: offer

    required property var device
    required property string extensionName
    required property ExtensionJobs jobs
    required property bool offline
    readonly property string extensionId: device.product?.extension ?? ""
    readonly property string pkg: `mars-ext-${extensionId}`
    readonly property bool getting: jobs.turnsFor(pkg, extensionName)
    readonly property string stage: jobs.stageOf(pkg, extensionName)
    readonly property string named: extensionName !== "" ? extensionName : "its extension"

    objectName: "extensions.offer." + extensionId
    size: "tall"
    leadSize: Tokens.extensionPicture
    leadControl: Component {
        DevicePicture {
            width: offer.leadSize
            height: offer.leadSize
            picture: offer.device.product?.picture ?? ""
            subject: offer.device.product?.id ?? ""
        }
    }
    title: device.name ?? ""
    sub: getting ? (stage !== "" ? stage : `Getting ${named}`) : `Get ${named} to change its settings here`
    trail: Component {
        ProgressButton {
            objectName: offer.objectName + ".get"
            primary: true
            label: "Get"
            busy: offer.getting
            blocked: offer.getting ? "" : offer.offline ? "Connect to the internet to get extensions" : offer.jobs.blockedWords(offer.pkg, offer.extensionName)
            progress: offer.jobs.progressOf(offer.pkg, offer.extensionName)
            cancellable: offer.getting && offer.jobs.cancellable
            onClicked: offer.jobs.get(offer.pkg, offer.extensionName)
            onCancelled: offer.jobs.cancel()
        }
    }
}
