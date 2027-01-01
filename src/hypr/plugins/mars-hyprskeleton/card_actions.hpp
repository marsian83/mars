#pragma once
// What a card can be asked to do for the window it waits for (fill, minimize, close, come back), and handing that to the window when it opens.
#include "cards.hpp"

namespace mars_hyprskeleton {

void closeCard(const SP<SCard>& card);
void toggleFill(const SP<SCard>& card, Fullscreen::eFullscreenMode mode);
void openFilled(SCard& c);
void refill(SCard& c);
bool canMinimize(const SCard& c);
bool minimizeCard(const SP<SCard>& card);
bool bringBack(const SP<SCard>& card);
void fillAsCard(const SCard& c, const PHLWINDOW& w);
void minimizeAsCard(const PHLWINDOW& w);

}
