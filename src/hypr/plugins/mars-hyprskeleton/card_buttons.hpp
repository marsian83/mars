#pragma once
// The window buttons on a launch card, on workspaces whose windows have them. How they look and answer is shared (mars_hypr/window_buttons).
#include "cards.hpp"

namespace mars_hyprskeleton::card_buttons {

void start();
void stop();
void queue(const SCard& c, Render::CRenderContext& ctx, const PHLMONITOR& mon);
void forget(const SCard& c);
void onKey(const IKeyboard::SKeyEvent& e);
bool onMove(const Vector2D& pos);
bool onButton(const IPointer::SButtonEvent& e);

}
