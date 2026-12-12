#include "backgroundeffect.h"

BackgroundEffect::BackgroundEffect(QQuickWindow *window) : m_window(window) {}

BackgroundEffect::~BackgroundEffect() = default;

void BackgroundEffect::release() {}

void BackgroundEffect::surfaceCreated() {}

void BackgroundEffect::collect() {}

void BackgroundEffect::send(const QRegion &) {}
