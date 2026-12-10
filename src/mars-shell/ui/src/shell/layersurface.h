#pragma once

#include <memory>
#include <optional>

#include <QMargins>
#include <QObject>
#include <QPointer>
#include <QQmlParserStatus>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegion>
#include <QtQml/qqmlregistration.h>

#include "surfaceitems.h"

class BackgroundEffect;
class QQuickWindow;
class QScreen;
class QWindow;
namespace LayerShellQt { class Window; }
struct wl_surface;

class LayerSurface : public SurfaceItems, public QQmlParserStatus
{
    Q_OBJECT
    QML_ELEMENT
    Q_INTERFACES(QQmlParserStatus)
    Q_PROPERTY(QString name READ name WRITE setName NOTIFY configChanged)
    Q_PROPERTY(Layer layer READ layer WRITE setLayer NOTIFY configChanged)
    Q_PROPERTY(int anchors READ anchors WRITE setAnchors NOTIFY configChanged)
    Q_PROPERTY(int marginTop READ marginTop WRITE setMarginTop NOTIFY marginsChanged)
    Q_PROPERTY(int marginLeft READ marginLeft WRITE setMarginLeft NOTIFY marginsChanged)
    Q_PROPERTY(int marginRight READ marginRight WRITE setMarginRight NOTIFY marginsChanged)
    Q_PROPERTY(int marginBottom READ marginBottom WRITE setMarginBottom NOTIFY marginsChanged)
    Q_PROPERTY(int exclusiveZone READ exclusiveZone WRITE setExclusiveZone NOTIFY configChanged)
    Q_PROPERTY(int implicitWidth READ implicitWidth WRITE setImplicitWidth NOTIFY implicitSizeChanged)
    Q_PROPERTY(int implicitHeight READ implicitHeight WRITE setImplicitHeight NOTIFY implicitSizeChanged)
    Q_PROPERTY(Keyboard keyboard READ keyboard WRITE setKeyboard NOTIFY configChanged)
    Q_PROPERTY(bool leaving READ leaving WRITE setLeaving NOTIFY leavingChanged)
    Q_PROPERTY(QString output READ output WRITE setOutput NOTIFY outputChanged)
    Q_PROPERTY(bool shown READ shown WRITE setShown NOTIFY shownChanged)
    Q_PROPERTY(bool inputTransparent READ inputTransparent WRITE setInputTransparent NOTIFY configChanged)
    Q_PROPERTY(bool keepWindow READ keepWindow WRITE setKeepWindow NOTIFY configChanged)
    Q_PROPERTY(bool lowLatency READ lowLatency WRITE setLowLatency NOTIFY configChanged)
    Q_PROPERTY(QQuickWindow *window READ window NOTIFY windowChanged)
    Q_PROPERTY(int width READ width NOTIFY sizeChanged)
    Q_PROPERTY(int height READ height NOTIFY sizeChanged)
    Q_PROPERTY(QSize screenSize READ screenSize NOTIFY outputChanged)
    Q_PROPERTY(QString screenName READ screenName NOTIFY windowChanged)
public:
    enum Layer { Background = 0, Bottom = 1, Top = 2, Overlay = 3 };
    Q_ENUM(Layer)
    enum Anchor { AnchorTop = 1, AnchorBottom = 2, AnchorLeft = 4, AnchorRight = 8 };
    Q_ENUM(Anchor)
    enum Keyboard { KeyboardNone = 0, KeyboardExclusive = 1, KeyboardOnDemand = 2 };
    Q_ENUM(Keyboard)

    explicit LayerSurface(QObject *parent = nullptr);
    ~LayerSurface() override;

    QString name() const { return m_name; }
    void setName(const QString &n);
    Layer layer() const { return m_layer; }
    void setLayer(Layer l);
    int anchors() const { return m_anchors; }
    void setAnchors(int a);
    int marginTop() const { return m_margins.top(); }
    int marginLeft() const { return m_margins.left(); }
    int marginRight() const { return m_margins.right(); }
    int marginBottom() const { return m_margins.bottom(); }
    void setMarginTop(int v);
    void setMarginLeft(int v);
    void setMarginRight(int v);
    void setMarginBottom(int v);
    int exclusiveZone() const { return m_zone; }
    void setExclusiveZone(int z);
    int implicitWidth() const { return m_size.width(); }
    int implicitHeight() const { return m_size.height(); }
    void setImplicitWidth(int w);
    void setImplicitHeight(int h);
    Keyboard keyboard() const { return m_keyboard; }
    void setKeyboard(Keyboard k);
    bool leaving() const { return m_leaving; }
    void setLeaving(bool leaving);
    void releaseKeyboardIfLeaving();
    bool holdsKeyboardWhileLeaving() const { return m_holdsKeyboardWhileLeaving; }
    QString output() const { return m_output; }
    void setOutput(const QString &o);
    bool shown() const { return m_shown; }
    void setShown(bool s);
    bool inputTransparent() const { return m_inputTransparent; }
    bool keepWindow() const { return m_keepWindow; }
    void setKeepWindow(bool k);
    bool lowLatency() const { return m_lowLatency; }
    void setLowLatency(bool l);
    void setInputTransparent(bool t);
    QQuickWindow *window() const { return m_window; }
    int width() const;
    int height() const;
    QSize screenSize() const;
    QString screenName() const;

    Q_INVOKABLE void setInputItems(const QList<QQuickItem *> &items);
    Q_INVOKABLE void takeKeyboard();

    void classBegin() override {}
    void componentComplete() override;

    bool eventFilter(QObject *watched, QEvent *event) override;

    void screensChanged();
    void screenResized();

Q_SIGNALS:
    void configChanged();
    void leavingChanged();
    void marginsChanged();
    void implicitSizeChanged();
    void outputChanged();
    void shownChanged();
    void windowChanged();
    void sizeChanged();
    void firstFrame();

private:

    QScreen *targetScreen() const;
    QString targetName() const;
    template <typename T> void setConfig(T &member, const T &value);
    void setMargins(const QMargins &margins);
    void sync();
    void followOutput();
    void createWindow();
    void destroyWindow();
    void hideWindow();
    void configure();
    void applyInput();
    void followInput();
    std::optional<QRegion> inputRegion() const;
    void keyboardArrived();
    void updateHoldsKeyboardWhileLeaving();

    QString m_name, m_output;
    Layer m_layer = Overlay;
    int m_anchors = 0;
    QMargins m_margins;
    int m_zone = -1;
    QSize m_size;
    Keyboard m_keyboard = KeyboardNone;
    bool m_takingKeyboard = false;
    bool m_leaving = false;
    bool m_keyboardReleased = false;
    bool m_holdsKeyboardWhileLeaving = false;
    bool m_keepWindow = false;
    bool m_lowLatency = false;
    bool m_holdsPointer = false;
    bool m_shown = false, m_inputTransparent = false, m_complete = false, m_swapped = false;
    QList<QPointer<QQuickItem>> m_inputItems;
    QQuickWindow *m_window = nullptr;
    LayerShellQt::Window *m_layerWin = nullptr;
    QPointer<QScreen> m_screen;
    QPointer<QScreen> m_target;
    std::unique_ptr<BackgroundEffect> m_background;
};
