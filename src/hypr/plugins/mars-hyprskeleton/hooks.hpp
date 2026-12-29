#pragma once
// Function hooks: the replacement functions, which hooks are on, and when they switch on and off.
#include "common.hpp"

namespace mars_hyprskeleton {

inline CFunctionHook*          g_updateTiledAlgoHook = nullptr;
inline CFunctionHook*          g_renderWindowsHook   = nullptr;
inline CFunctionHook*          g_renderCoveredHook   = nullptr;
inline CFunctionHook*          g_commitWindowHook    = nullptr;
inline CFunctionHook*          g_predictSizeHook     = nullptr;
inline CFunctionHook*          g_setGradientHook     = nullptr;
inline CFunctionHook*          g_borderDrawHook      = nullptr;
inline CFunctionHook*          g_closeWindowHook     = nullptr;
inline CFunctionHook*          g_fullscreenWindowHook = nullptr;
inline CFunctionHook*          g_readRulesHook       = nullptr;
inline CFunctionHook*          g_scrollingNewTargetHook = nullptr;
inline CFunctionHook*          g_windowAtHook        = nullptr;
inline CFunctionHook*          g_mouseActionHook     = nullptr;

inline UP<SEventLoopDoLaterLock> g_snapTidy;
inline PHLWINDOWREF g_snapping;
inline UP<SEventLoopDoLaterLock> g_tidy;
inline std::unordered_map<CFunctionHook*, bool> g_hooked;

void onUpdateTiledAlgo(Layout::CAlgorithm* self, UP<Layout::ITiledAlgorithm>&& algo);
void onSetGradient(CAnimatedDecorationGradient* self, const Config::CGradientValueData& gradient, bool transition);
void onBorderDraw(CHyprBorderDecoration* self, Render::CRenderContext& ctx, PHLMONITOR mon, float const& a, const Render::SWindowRenderPresentation& presentation);
Config::Actions::ActionResult onCloseWindow(std::optional<PHLWINDOW> window);
Config::Actions::ActionResult onFullscreenWindow(Fullscreen::eFullscreenMode mode, bool layoutAware, std::optional<PHLWINDOW> window);
void onCommitWindow(Desktop::View::CWindow* self, bool initial);
bool onReadStaticRules(Desktop::Rule::CWindowRuleApplicator* self, bool preRead);
std::optional<Vector2D> onPredictSize(Layout::CLayoutManager* self);
void onRenderWindows(Render::IHyprRenderer* self, Render::CRenderContext& ctx, PHLMONITOR mon, PHLWORKSPACE ws, const Time::steady_tp& time, Render::eSceneMode mode);
void onRenderCovered(Render::IHyprRenderer* self, Render::CRenderContext& ctx, PHLMONITOR mon, PHLWORKSPACE ws, const Time::steady_tp& time, Render::eSceneMode mode);
void setHook(CFunctionHook* hook, bool on);
void setFocusedCardHooks(bool on);
bool hooked(CFunctionHook* hook);
void setHooks(bool cards, bool claims);
void dropIdleHooks();

}
