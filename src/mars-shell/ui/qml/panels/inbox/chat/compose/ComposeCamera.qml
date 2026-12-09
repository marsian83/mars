pragma ComponentBehavior: Bound
import QtQuick

Viewfinder {
    id: camera

    required property ChatView chatView
    required property Item covered
    readonly property var cameraState: cameraTopic.data
    readonly property var selectedCamera: (cameraState.cameras ?? []).find(entry => entry.key === cameraState.selected) ?? null
    property string failure
    signal taken(string path)

    objectName: "inbox.camera"
    parent: covered.parent
    x: covered.x
    y: covered.y
    width: covered.width
    height: covered.height
    behind: covered
    cameraKey: cameraState.selected ?? ""
    recording: !!cameraState.recording
    said: failure !== "" ? failure
        : cameraState.off ? "The camera is off. Press the camera key to turn it on."
        : cameraState.cameras !== undefined && !cameraState.service ? "The camera service isn’t running, so cameras can’t be shown."
        : cameraState.cameras !== undefined && !selectedCamera ? "No camera is connected."
        : selectedCamera?.engine === "failed" ? "The camera didn’t start. Trying again…"
        : showing ? "" : "Starting the camera…"

    function open(): void {
        failure = ""
        shown = true
        forceActiveFocus()
    }
    function close(): bool {
        if (!shown)
            return false
        if (recording)
            Core.call("camera.record", { on: false, keep: false }, Core.logged("inbox: drop the clip"))
        shown = false
        chatView.focusField()
        return true
    }
    function ask(verb: string, args: var, then: var): void {
        failure = ""
        busy = true
        Core.call(verb, args, (ok, reply) => {
            camera.busy = false
            if (!camera.shown)
                return
            if (!ok) {
                const why = reply.msg ?? ""
                camera.failure = why.charAt(0).toUpperCase() + why.slice(1)
                return
            }
            then(reply)
        })
    }
    function keep(path: string): void {
        shown = false
        taken(path)
    }
    function snap(): void { ask("camera.snap", {}, reply => keep(reply.path)) }
    function startClip(): void { ask("camera.record", { on: true }, () => {}) }
    function endClip(): void { ask("camera.record", { on: false, keep: true }, reply => keep(reply.path)) }

    onShutterPressed: !video ? snap() : recording ? endClip() : startClip()
    onDismissed: close()

    Topic {
        id: cameraTopic
        name: camera.visible ? "camera" : ""
    }
}
