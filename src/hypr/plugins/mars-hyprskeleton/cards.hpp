#pragma once
// Placeholder card state: the cards, their animation and the frame listener that repaints them.
#include "common.hpp"

namespace mars_hyprskeleton {

struct SFill {
    Fullscreen::eFullscreenMode mode = Fullscreen::FSMODE_MAXIMIZED;
    CBox                        before;
};

// Started by dragging it out of the dock to a half or a quarter.
struct SInPart {
    std::string name;
    Vector2D    usual;
};

struct SCard {
    std::string                  token;
    PHLWORKSPACEREF              workspace;
    CBox                         box;
    CBox                         boxFrom;
    std::optional<Time::steady_tp> boxAt;
    bool                         grows = false;
    double                       contentFrom = 1;
    std::string                  appClass;
    bool                         mars = false;
    bool                         floating = false;
    bool                         landing = false;
    Time::steady_tp              bornAt;
    std::optional<Time::steady_tp> leaveAt;
    PHLWINDOWREF                 handoff;
    PHLWINDOWREF                 under;
    bool                         claimed = false;
    bool                         movedByHand = false;
    bool                         sizedByHand = false;
    bool                         handedOver = false;
    std::optional<SFill>         fill;
    std::optional<SInPart>       part;
    std::optional<Vector2D>      letGoAt; // out of the dock in the open: the window opens around it
    bool                         minimized = false;
    std::optional<CBox>          icon;
    std::string                  letter;
    SP<Hyprgraphics::CCairoSurface> iconPixels;
    double                       iconScale = 0;
    SP<Render::ITexture>         iconTex, letterTex, captionTex;
    double                       textScale = 0;
    int                          captionRoom = 0;
    std::string                  caption;
    Time::steady_tp              captionAt;
    bool                         settledFrameOwed = true;
    PHLANIMVAR<float>            focus;
    PHLANIMVAR<Vector2D>         slidePos, slideSize;
    PHLANIMVAR<float>            tucked;
    SP<Hyprutils::Animation::SAnimationPropertyConfig> tuckSpring;
};

inline std::vector<SP<SCard>> g_cards;
inline CHyprSignalListener       g_stageListener;

void damageCard(const SCard& c);

inline bool placedByHand(const SCard& c) {
    return c.movedByHand || c.sizedByHand;
}

inline bool opensInPart(const SCard& c) {
    return c.part && !placedByHand(c);
}

inline bool standing(const SCard& c) {
    return !c.claimed && !c.leaveAt && !c.minimized;
}

inline const CBox& boxToOpenIn(const SCard& c) {
    return c.fill ? c.fill->before : c.box;
}

struct SPresence {
    CBox   box;
    double scale   = 1;
    double alpha   = 1;
    double content = 1;
};

CBox shownBox(const SCard& c, const Time::steady_tp& now);
void moveCard(SCard& c, const CBox& to);
void placeCard(SCard& c, const CBox& to);
void slideCard(SCard& c, const CBox& to);
void slideAsWindow(SCard& c, const CBox& to);
void endSlide(SCard& c);
void tellMoved(const SCard& c);
void tuck(SCard& c, bool away);
void growFrom(SCard& c, const CBox& from);
SPresence presence(const SCard& c, const Time::steady_tp& now);
double handoffAlpha(const SCard& c);
void ensureStageListener();
void startLeaving(const SP<SCard>& card);
void liftOpenStyle(const SCard& c);
void dropCard(const SP<SCard>& card);
SP<SCard> cardFor(const std::string& token);
SP<SCard> cardBecoming(const PHLWINDOW& w);
bool handingOff();

}
