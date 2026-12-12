#pragma once

#include <QElapsedTimer>
#include <QHash>
#include <QList>
#include <QMargins>
#include <QObject>
#include <QPointer>
#include <QPointF>
#include <QQuickItem>
#include <QRect>

class QQuickWindow;

class WebDesktop : public QObject
{
    Q_OBJECT
public:
    bool altBinding(int key, Qt::KeyboardModifiers modifiers);
    enum Layer { Background, Bottom, Apps, Top, Overlay, Tips, Lock, LayerCount };

    static WebDesktop *instance();

    QQuickWindow *window() const { return m_window; }
    QQuickItem *layer(Layer layer) const { return m_layers[layer]; }
    QQuickItem *desk() const { return m_desk; }
    QSize size() const;
    QRect usable() const;

    void reserve(QObject *owner, int anchors, int zone);
    void release(QObject *owner);

    void addApp(QQuickItem *frame, QObject *app);
    void removeApp(QQuickItem *frame);
    void raiseApp(QQuickItem *frame);
    QQuickItem *activeApp() const { return m_active; }
    QQuickItem *appHost() const { return m_spaces[m_space]; }
    void setWorkspace(int number);
    void followSwipe(qreal shift);
    void requestClose(QQuickItem *frame);
    QString windowsJson() const;
    QQuickItem *frameOf(const QString &stableId) const;
    int spaceOf(const QQuickItem *frame) const;
    QQuickItem *space(int number) const { return number >= 1 && number <= kSpaces ? m_spaces[number] : nullptr; }
    void focusWindow(const QString &address);
    void moveWindow(const QString &address, int number);
    void setGaps(int inner, int outer);
    void pressAt(QPointF scene);
    void quietQuit() { m_quietUntil.start(); }
    bool quitIsEcho() const { return m_quietUntil.isValid() && m_quietUntil.elapsed() < 100; }

Q_SIGNALS:
    void sizeChanged();
    void usableChanged();
    void activeAppChanged();
    void closeAppRequested(QQuickItem *frame);
    void openRequested(const QString &app);
    void appPressed(QQuickItem *frame, QPointF at);

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    explicit WebDesktop(QObject *parent = nullptr);
    void resized();
    QQuickItem *appAt(QPointF at) const;
    void stopSliding();
    void focusMoved();

    struct Tile {
        QPointer<QQuickItem> frame;
        Tile *a = nullptr;
        Tile *b = nullptr;
        Tile *parent = nullptr;
        bool sideBySide = true;
        QRectF box;
    };
    static bool floats(const QQuickItem *frame);
    static Tile *leafOf(Tile *tile, const QQuickItem *frame);
    static Tile *lastLeaf(Tile *tile);
    static void split(Tile *tile, const QRectF &box);
    void tile(QQuickItem *frame, int space);
    int untile(QQuickItem *frame);
    void relayout(int space, bool animate, QQuickItem *arriving = nullptr);
    void relayoutAll(bool animate);
    QRectF placed(const QRectF &box) const;
    void dropDragged(QPointF at);

    static constexpr int kSpaces = 5;
    QQuickWindow *m_window;
    QPointer<QQuickItem> m_lastFocus;
    int m_nextWindow = 1;
    QQuickItem *m_desk;
    QQuickItem *m_layers[LayerCount];
    QQuickItem *m_spaces[kSpaces + 1] = {};
    int m_space = 1;
    struct Zone {
        int anchors;
        int zone;
    };
    QHash<QObject *, Zone> m_zones;
    QList<QPointer<QQuickItem>> m_apps;
    QPointer<QQuickItem> m_active;
    Tile *m_tiles[kSpaces + 1] = {};
    QElapsedTimer m_quietUntil;
    int m_gapsIn = 3;
    int m_gapsOut = 8;
    QPointer<QQuickItem> m_dragging;
    QPointF m_dragFrom;
    QPointF m_frameFrom;
};
