use std::sync::Arc;

use crate::module::Module;
use mars_core_about::modules::about;
use mars_core_accessibility::modules::accessibility;
use mars_core_activity::modules::activity;
use mars_core_apps::modules::apps;
use mars_core_arrangement::modules::arrangement;
use mars_core_arrangement::modules::link;
use mars_core_audio::modules::audio;
use mars_core_bar::modules::bar;
use mars_core_bluetooth::modules::bluetooth;
use mars_core_calendar::modules::calendar;
use mars_core_camera::modules::camera;
use mars_core_capture::modules::capture;
use mars_core_clicks::modules::clicks;
use mars_core_clipboard::modules::clipboard;
use mars_core_core::modules::core;
use mars_core_corners::modules::corners;
use mars_core_depth::modules::depth;
use mars_core_dictate::modules::dictate;
use mars_core_display::modules::display;
use mars_core_dock::modules::dock;
use mars_core_dock::modules::switcher;
use mars_core_drivers::modules::drivers;
use mars_core_emoji::modules::emoji;
use mars_core_explorer::modules::explorer;
use mars_core_ext::modules::ext;
use mars_core_files::modules::{drives, fileops, files, props, trash};
use mars_core_fingerprint::modules::fingerprint;
use mars_core_firewall::modules::firewall;
use mars_core_focus::modules::focus;
use mars_core_fonts::modules::fonts;
use mars_core_gamemode::modules::gamemode;
use mars_core_github::modules::github;
use mars_core_handlers::modules::handlers;
use mars_core_handlers::modules::spawn;
use mars_core_history::modules::history;
use mars_core_hypr::modules::hypr;
pub(super) use mars_core_idle::modules::idle;
use mars_core_inbox::modules::inbox;
use mars_core_input::modules::input;
use mars_core_keyring::modules::keyring;
use mars_core_launch::modules::launch;
pub(super) use mars_core_launcher::modules::launcher;
use mars_core_lens::modules::lens;
use mars_core_lock::modules::lock;
use mars_core_media::modules::media;
use mars_core_notify::modules::notify;
use mars_core_osd::modules::osd;
use mars_core_pinentry::modules::pinentry;
use mars_core_pointer::modules::pointer;
use mars_core_polkit::modules::polkit;
use mars_core_portal::modules::portal;
use mars_core_power::modules::power;
use mars_core_printers::modules::printers;
use mars_core_record::modules::record;
use mars_core_region::modules::region;
use mars_core_secureboot::modules::secureboot;
use mars_core_session::modules::session;
use mars_core_settings::modules::settings;
use mars_core_setup::modules::setup;
use mars_core_share::modules::share;
use mars_core_sounds::modules::sounds;
use mars_core_startup::modules::startup;
use mars_core_storage::modules::storage;
use mars_core_store::modules::store;
use mars_core_terminal::modules::terminal;
use mars_core_test::modules::test;
pub(super) use mars_core_theme::modules::theme;
use mars_core_tripwire::modules::tripwire;
use mars_core_undone::modules::undone;
use mars_core_users::modules::users;
use mars_core_video_encoder::modules::video_encoder;
use mars_core_viewer::modules::viewer;
use mars_core_vpn::modules::vpn;
pub(super) use mars_core_wallpaper::modules::wallpaper;
use mars_core_welcome::modules::welcome;
use mars_core_wifi::modules::wifi;
use mars_core_windows::modules::windows;

use crate::hooks::Hooks;
use crate::options::{Options, Profile};
use crate::util::arrivals::ArrivalBoard;
use crate::util::beat::Beat;
use crate::util::news::News;
use files::archive::unlocked::Unlocked;
use files::renaming::ShownPlans;

pub(super) fn mark_modules_of_off_features(opts: &Options) {
    if opts.wants("activity") && opts.may_act("activity") {
        activity::mark_modules_of_off_features();
    }
}

pub(super) fn set_how_dates_and_times_read(opts: &Options) {
    if opts.wants("region") {
        region::set_how_dates_and_times_read(&opts.dir);
    }
}

pub(super) async fn put_back_before_exit(opts: &Options) {
    if opts.wants("focus") && opts.may_act("focus") {
        focus::put_back_before_exit().await;
    }
}

fn every_module(hooks: &Hooks) -> Vec<Arc<dyn Module>> {
    let mut modules: Vec<Arc<dyn Module>> = vec![
        Arc::new(theme::Theme),
        Arc::new(portal::Portal),
        Arc::new(wallpaper::Wallpaper),
        Arc::new(depth::Depth),
        Arc::new(settings::Settings),
        Arc::new(store::Store),
        Arc::new(hypr::Hypr),
        Arc::new(notify::Notify::new(hooks.clone())),
        Arc::new(undone::UndoneNotice),
        Arc::new(launcher::Launcher),
        Arc::new(lens::Lens),
        Arc::new(media::Media),
        Arc::new(record::Record),
        Arc::new(capture::Capture),
        Arc::new(setup::Setup),
        Arc::new(dictate::Dictate),
        Arc::new(github::GitHub),
        Arc::new(wifi::Wifi),
        Arc::new(wifi::Internet),
        Arc::new(bluetooth::Bluetooth),
        Arc::new(bluetooth::Nearby),
        Arc::new(bluetooth::Controllers),
        Arc::new(audio::Audio),
        Arc::new(display::Display),
        Arc::new(arrangement::Arrangement),
        Arc::new(osd::Osd),
        Arc::new(emoji::Emoji),
        Arc::new(clipboard::Clipboard),
        Arc::new(calendar::Calendar),
        Arc::new(vpn::Vpn),
        Arc::new(inbox::Inbox),
        Arc::new(gamemode::GameMode),
        Arc::new(focus::Focus),
        Arc::new(clicks::Clicks),
        Arc::new(sounds::Sounds),
        Arc::new(fonts::Fonts),
        Arc::new(pointer::Pointer),
        Arc::new(camera::Camera),
        Arc::new(link::Link),
        Arc::new(apps::Apps),
        Arc::new(terminal::Terminal),
        Arc::new(corners::Corners),
        Arc::new(activity::Activity),
        Arc::new(windows::Windows),
        Arc::new(accessibility::Accessibility),
        Arc::new(input::Input),
    ];
    modules.extend(session_modules());
    modules.extend(prompt_modules());
    modules.extend(surface_modules(hooks));
    modules.extend(machine_modules());
    modules.extend(modules_that_hear_of_the_trash());
    modules
}

fn modules_that_hear_of_the_trash() -> Vec<Arc<dyn Module>> {
    let trash_news = News::default();
    let mut modules = modules_that_share_a_beat(trash_news.clone());
    modules.extend(file_modules(trash_news));
    modules
}

fn modules_that_share_a_beat(trash_news: News) -> Vec<Arc<dyn Module>> {
    let beat = Beat::default();
    vec![
        Arc::new(power::Power::new(beat.clone())),
        Arc::new(storage::Storage::new(beat, trash_news)),
    ]
}

fn session_modules() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(idle::Idle),
        Arc::new(session::Session),
        Arc::new(lock::Lock),
        Arc::new(fingerprint::Fingerprint),
        Arc::new(launch::Launch),
        Arc::new(spawn::Spawn),
        Arc::new(welcome::Welcome),
    ]
}

fn prompt_modules() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(polkit::Polkit),
        Arc::new(keyring::Keyring),
        Arc::new(pinentry::Pinentry),
        Arc::new(share::Share),
    ]
}

fn surface_modules(hooks: &Hooks) -> Vec<Arc<dyn Module>> {
    let extensions = ext::Extensions::installed(hooks.clone());
    let bar = bar::Bar {
        extension_items: extensions.bar_items(),
    };
    vec![
        Arc::new(extensions),
        Arc::new(bar),
        Arc::new(dock::Dock),
        Arc::new(switcher::Switcher),
    ]
}

fn machine_modules() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(tripwire::Tripwire),
        Arc::new(users::Users),
        Arc::new(region::Region),
        Arc::new(firewall::Firewall),
        Arc::new(printers::Printers),
        Arc::new(secureboot::SecureBoot),
        Arc::new(history::History),
        Arc::new(about::About),
        Arc::new(startup::Startup),
        Arc::new(drivers::Drivers),
        Arc::new(video_encoder::VideoEncoders),
    ]
}

fn file_modules(trash_news: News) -> Vec<Arc<dyn Module>> {
    let arrivals = ArrivalBoard::default();
    let unlocked = Unlocked::default();
    let shown_plans = ShownPlans::default();
    let job_news = News::default();
    vec![
        Arc::new(files::Files {
            arrivals: arrivals.clone(),
            unlocked: unlocked.clone(),
            shown_plans: shown_plans.clone(),
        }),
        Arc::new(trash::Trash(trash_news.clone())),
        Arc::new(fileops::FileOps {
            arrivals,
            unlocked,
            trash_news,
            job_news: job_news.clone(),
            shown_plans,
        }),
        Arc::new(handlers::Handlers),
        Arc::new(drives::Drives(job_news)),
        Arc::new(explorer::Explorer),
        Arc::new(viewer::Viewer),
        Arc::new(props::Props),
    ]
}

pub(super) fn for_profile(opts: &Options) -> anyhow::Result<Vec<Arc<dyn Module>>> {
    let hooks = Hooks::default();
    let mut all = every_module(&hooks);
    if opts.profile == Profile::Test {
        all.push(Arc::new(test::Test::new("test", hooks.clone())));
        all.push(Arc::new(test::Test::new("test2", hooks)));
    }
    if let Some(wanted) = &opts.modules {
        for id in wanted {
            if !all.iter().any(|module| module.id() == id) {
                anyhow::bail!("no module {id} in the {} profile", opts.profile.name());
            }
        }
    }
    all.retain(|module| opts.wants(module.id()));
    all.insert(0, Arc::new(core::Core));
    Ok(all)
}
