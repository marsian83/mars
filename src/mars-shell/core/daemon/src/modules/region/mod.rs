mod change;
mod cities;
mod current;
mod keyboards;
mod languages;
mod last_check;
mod locale_source;
mod locales;
mod page;
mod shown_locale;
mod time_date;
mod weekday_names;
mod windows_found;

use std::path::Path;
use std::time::Duration;

use mars_core_proto::Kind;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::DEFAULT_COMMAND_TIMEOUT;
use crate::module::Module;
use crate::modules::theme::trial::SettingsFiles;
use crate::util::date_words;
use current::Current;
use current::PAGE;
use current::TOPIC;
use shown_locale::ShownLocale;

const PASSWORD_ASKS_AND_LOCALEDEF: Duration = Duration::from_mins(6);
const SET: &str = "region.set";

pub fn set_how_dates_and_times_read(core_dir: &Path) {
    let clock = SettingsFiles::of(core_dir).in_effect_or_default().clock;
    date_words::write_hours24(clock.hours24);
    date_words::write_month_first(ShownLocale::read().month_first());
}

pub struct Region;

impl Module for Region {
    fn id(&self) -> &'static str {
        "region"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State), (PAGE.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        Some(match verb {
            SET => PASSWORD_ASKS_AND_LOCALEDEF,
            _ => DEFAULT_COMMAND_TIMEOUT,
        })
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut current = Current::start(&ctx).await?;
            let mut followed = ctx
                .hub
                .subscribed(PAGE)
                .expect("the module declares its topics before it runs");
            followed.mark_changed();
            loop {
                tokio::select! {
                    cmd = ctx.cmd() => current.answer(&ctx, cmd).await,
                    heard = current.heard() => current.take(&ctx, heard).await,
                    changed = followed.changed() => {
                        changed?;
                        let followed = *followed.borrow_and_update();
                        current.page_followed(&ctx, followed).await;
                    }
                }
            }
        })
    }
}
