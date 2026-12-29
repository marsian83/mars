mod acts;
mod awake;
mod claude_code;
mod core_topics;
mod files;
#[cfg(test)]
mod goldens;
mod jump;
mod link;
mod paths;
mod places;
mod popup;
mod publishing;
mod remotes;
mod scanning;
mod session;
mod text;
mod util;
mod view;
mod watcher;

use mars_ext::Core;
use mars_ext::Events;

pub use places::Places;
use scanning::unseen;
use watcher::Watcher;

pub async fn serve(core: Core, events: Events, places: &Places) -> anyhow::Result<()> {
    Box::pin(Watcher::new(core, places)?.run(events)).await
}
