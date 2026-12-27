#pragma once

#include <QObject>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

#include "motion.h"

class OnScreen : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("OnScreen is an attached property")
    QML_ATTACHED(OnScreen)
    Q_PROPERTY(bool shown READ shown NOTIFY shownChanged)
    Q_PROPERTY(bool decorates READ decorates NOTIFY decoratesChanged)
public:
    explicit OnScreen(QQuickItem *item);
    static OnScreen *qmlAttachedProperties(QObject *object);

    bool shown() const { return m_shown; }
    bool decorates() const { return m_shown && !Motion::reduced(); }

Q_SIGNALS:
    void shownChanged();
    void decoratesChanged();

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    void follow();
    bool mapped() const;
    void check();
    void holdEnded();
    void show(bool shown);

    QQuickItem *m_item;
    QPointer<QQuickWindow> m_window;
    QTimer m_unexposedHold;
    bool m_shown = false;
};
