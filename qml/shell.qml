// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from Ryogami Picker.qml and CardChrome.qml at 5c8db9c.
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import Quickshell.Hyprland
import Lithic
import Ryoku.Ryogami as R
import WindowSource

ShellRoot {
    id: root
    property var order: []
    property var session: ({})
    property bool syncing: false
    property bool shown: false
    property bool closing: false
    readonly property string cli: Quickshell.env("HYPR_SWITCH_CLI")
    readonly property string token: Quickshell.env("HYPR_SWITCH_TOKEN")
    readonly property var selected: session.info?.[order[field.currentIndex]] ?? ({})

    function hide() {
        if (closing) return
        closing = true
        shown = false
        if (Lithic.reduceMotion || !order.length) Qt.quit()
    }
    function finish(row) {
        if (!shown) return
        const address = order[row]
        Quickshell.execDetached(address ? [cli, "pick", address, token] : [cli, "cancel", token])
        hide()
    }
    function choose(row) {
        if (!shown || !order[row]) return
        field.select(row)
    }
    function step(delta) {
        if (order.length) choose((field.currentIndex + delta + order.length) % order.length)
    }
    function loadSession(text) {
        if (closing) return
        let next
        try { next = JSON.parse(text) } catch (error) { hide(); return }
        if (!next || next.token !== token || !next.windows?.length) { hide(); return }
        syncing = true
        session = next
        if (order.join() !== next.windows.join()) {
            order = next.windows
            windows.reset(order, next.info, R.Theme.surface, R.Theme.surfaceText)
        }
        field.select(next.window_index)
        syncing = false
        if (!shown) {
            shown = true
            Qt.callLater(() => field.forceActiveFocus())
        }
    }
    Windows { id: windows }
    FileView {
        path: Quickshell.env("HYPR_SWITCH_SESSION")
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onLoaded: root.loadSession(text())
        onLoadFailed: root.hide()
    }
    Timer {
        interval: 50
        running: root.closing
        repeat: true
        property int ticks: 0
        onTriggered: {
            ++ticks
            if ((!field.moving && ticks > 2) || ticks * interval > R.Theme.slow + 500)
                Qt.quit()
        }
    }
    PanelWindow {
        id: picker
        screen: Quickshell.screens.find(s => s.name === root.session.monitor) ?? Quickshell.screens[0]
        visible: root.shown || root.closing
        property Region passThrough: Region {}
        mask: root.closing ? passThrough : null
        color: "transparent"
        exclusionMode: ExclusionMode.Normal
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.namespace: "hypr-switch"
        WlrLayershell.keyboardFocus: root.shown ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None
        anchors { top: true; bottom: true; left: true; right: true }
        Binding { target: R.Settings; property: "viewportWidth"; value: picker.width; when: picker.width > 0 }

        // Grab the Wayland toplevel, never the output beneath the picker.
        Repeater {
            model: Hyprland.toplevels.values
            delegate: ScreencopyView {
                id: capture
                required property var modelData
                readonly property string key: "0x" + modelData.address.replace(/^0x/, "")
                readonly property int row: root.order.indexOf(key)
                readonly property bool current: row >= 0 && row === field.currentIndex
                x: -width - 1
                width: Math.max(1, Math.min(900, sourceSize.width))
                height: Math.max(1, Math.round(width * sourceSize.height / Math.max(1, sourceSize.width)))
                captureSource: root.shown && row >= 0 ? modelData.wayland : null
                live: current && root.shown
                onHasContentChanged: if (hasContent) Qt.callLater(snapshot)
                onSourceSizeChanged: if (hasContent) Qt.callLater(snapshot)
                function snapshot() {
                    if (width > 1 && hasContent && root.shown) windows.capture(key, capture)
                }
                Timer {
                    running: capture.current && capture.hasContent && root.shown
                    interval: 150
                    repeat: true
                    onTriggered: capture.snapshot()
                }
            }
        }
        FocusScope {
            anchors.fill: parent
            // Scale shader geometry, captions and hit targets around the same center.
            scale: 1.3
            focus: true
            Keys.onPressed: event => {
                switch (event.key) {
                case Qt.Key_Escape: root.finish(-1); break
                case Qt.Key_Return: case Qt.Key_Enter: root.finish(field.currentIndex); break
                case Qt.Key_Backtab: case Qt.Key_Up: case Qt.Key_Left: root.step(-1); break
                case Qt.Key_Tab: root.step(event.modifiers & Qt.ShiftModifier ? -1 : 1); break
                case Qt.Key_Right: case Qt.Key_Down: root.step(1); break
                default: return
                }
                event.accepted = true
            }
            Keys.onReleased: event => {
                if (event.key === Qt.Key_Alt && !event.isAutoRepeat) root.finish(field.currentIndex)
            }
            R.CardField {
                id: field
                anchors.fill: parent
                focus: true
                source: windows
                settings: R.Settings
                mode: "slices"
                activateOnClick: true
                active: root.shown
                interactive: root.shown
                previewAllowed: false
                palette: ({ primary: R.Theme.primary, accent: R.Theme.primary, surface: R.Theme.surface,
                    surfaceVariant: R.Theme.surfaceVariant, outline: R.Theme.outline,
                    text: R.Theme.surfaceText, shadow: R.Theme.background })
                onCurrentIndexChanged: {
                    if (root.shown && !root.syncing && root.order[currentIndex])
                        windows.selectAddress(root.order[currentIndex])
                }
                onActivated: row => root.finish(row)
                onBackgroundClicked: root.finish(-1)
                Keys.onPressed: event => {
                    if (event.key === Qt.Key_Left || event.key === Qt.Key_Right) {
                        root.step(event.key === Qt.Key_Left ? -1 : 1)
                        event.accepted = true
                    }
                }
            }
            R.CardOverlay {
                anchors.fill: parent
                visible: field.currentRect.width > 4
                opacity: field.currentOpacity
                cardRect: field.currentRect
                shear: field.currentShear
                radii: field.currentRadii
                reveal: field.currentReveal
                title: root.selected.title || root.selected.app || ""
                Row {
                    anchors { left: parent.left; top: parent.top; margins: 8 * R.Theme.scale }
                    spacing: 5 * R.Theme.scale
                    R.CardChip { text: root.selected.app || "" }
                    R.CardChip { text: "WS " + (root.selected.workspace ?? "") }
                }
            }
        }
    }
}
