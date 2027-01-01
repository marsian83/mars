pragma ComponentBehavior: Bound

LayerSurface {
    name: "dock-lift"
    layer: LayerSurface.Top
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    exclusiveZone: -1
    keyboard: LayerSurface.KeyboardNone
    inputTransparent: true
}
