use super::in_use::Running;
use super::places::Layout;
use super::plan::SameDisk;
use super::projects::Build;
use super::relied_on::ReliedOn;
use super::repository;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    InUse,
    Old,
}

#[must_use]
pub(super) fn old_builds(
    mut builds: Vec<Build>,
    running: Option<&Running>,
    layout: &Layout,
    disk: &SameDisk,
    now: i64,
) -> Vec<(Build, Verdict)> {
    builds
        .retain(|build| build.project.is_untouched(now) && build.contents.are_only_old_output(now));
    if builds.is_empty() {
        return Vec::new();
    }
    let relied_on = ReliedOn::read(layout, disk);
    builds.retain(|build| !relied_on.some_program_is_in(&build.project.folder.path()));
    let asked: Vec<_> = builds
        .iter()
        .map(|build| repository::Asked {
            folder: build.folder.path(),
            project: build.project.folder.path(),
        })
        .collect();
    let needed = repository::needed(&asked, disk, now);
    builds
        .into_iter()
        .zip(needed)
        .filter(|(_, is_needed)| !is_needed)
        .map(|(build, _)| {
            let verdict = verdict(&build, running);
            (build, verdict)
        })
        .collect()
}

fn verdict(build: &Build, running: Option<&Running>) -> Verdict {
    let project = build.project.folder.path();
    let is_used = running.is_none_or(|running| {
        let may_be_in_a_container = build.project.may_run_in_containers();
        running.holds(&project) || (may_be_in_a_container && running.has_containers())
    });
    if is_used {
        Verdict::InUse
    } else {
        Verdict::Old
    }
}
