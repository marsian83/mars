#include "keptclipboard.h"

class CopyLink {};

KeptClipboard::KeptClipboard(KeptFiles, std::function<void()> onEnded)
{
    if (onEnded)
        onEnded();
}

KeptClipboard::~KeptClipboard() = default;

void KeptClipboard::settleBeforeQuit() {}
