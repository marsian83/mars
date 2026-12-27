#include "reducemotion.h"

#include "core/client.h"
#include "motion/motion.h"

using namespace Qt::StringLiterals;

void followReduceMotion()
{
    const TopicData *accessibility = CoreClient::instance()->acquire(u"accessibility"_s);
    QObject::connect(accessibility, &TopicData::changed, Motion::instance(), [accessibility] {
        if (accessibility->ready)
            Motion::instance()->setReduced(accessibility->state.value(u"reduce_motion"_s) == true);
    });
}
