use std::time::Duration;

use super::Checks;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::steps::Scope;
use crate::steps::StepError;
use crate::steps::target::EspPlace;
use crate::steps::target::boot_files;
use crate::steps::target::bootctl_list;
use crate::steps::target::layout;
use crate::steps::target::loader_entry;

const BOOTCTL: &str = "/usr/bin/bootctl";
const QUICK: Duration = Duration::from_secs(60);

impl<R: Runner, D: Devices> Checks<'_, R, D> {
    pub(super) async fn loader(&self) -> Result<(), StepError> {
        let esp = &self.disk.esp;
        let loaders = match esp {
            EspPlace::Ours => vec![
                boot_files::LOADER_ON_ESP,
                boot_files::FALLBACK_LOADER_ON_ESP,
            ],
            EspPlace::Windows { .. } => vec![boot_files::LOADER_ON_ESP],
        };
        for loader in loaders {
            if !self.files.is_regular_file(loader).await? {
                return Err(self.wrong("find the boot loader", format!("{loader} is missing")));
            }
        }
        if let EspPlace::Windows { .. } = esp {
            self.loader_is_the_signed_one().await?;
        }
        let loader_conf = self.files.read_text(boot_files::LOADER_CONF).await?;
        self.same_text(
            boot_files::LOADER_CONF,
            &loader_conf,
            boot_files::loader_conf(esp),
        )?;
        match self.expected.scope {
            Scope::Fresh => self.only_the_main_entry().await?,
            Scope::Repair => self.main_entry_among_ours().await?,
        }
        self.nothing_listed_by_itself().await
    }

    async fn only_the_main_entry(&self) -> Result<(), StepError> {
        let esp = &self.disk.esp;
        let main_entry = boot_files::main_entry_path(esp);
        let entry = self.files.read_text(&main_entry).await?;
        self.same_text(&main_entry, &entry, &boot_files::main_entry())?;
        let entry_files = self
            .files
            .names_in(&boot_files::entries_folder(esp))
            .await?;
        if entry_files != [boot_files::MAIN_ENTRY_ID] {
            return Err(self.wrong("list the boot entries", format!("found {entry_files:?}")));
        }
        let listed = self.bootctl_list().await?;
        match bootctl_list::only_default_entry(&listed) {
            Ok(id) if id == boot_files::MAIN_ENTRY_ID => Ok(()),
            Ok(id) => Err(self.wrong("ask bootctl", format!("its default is {id}"))),
            Err(why) => Err(self.wrong("ask bootctl", why)),
        }
    }

    async fn main_entry_among_ours(&self) -> Result<(), StepError> {
        let esp = &self.disk.esp;
        let main_entry = loader_entry::main_entry_file(&self.files, esp).await?;
        let entry = self.files.read_text(&main_entry).await?;
        self.same_text(&main_entry, &entry, &boot_files::main_entry())?;
        let entry_files = self
            .files
            .names_in(&boot_files::entries_folder(esp))
            .await?;
        if let Some(other) = entry_files
            .iter()
            .find(|name| loader_entry::mars_entry(name).is_none())
        {
            return Err(self.wrong("list the boot entries", format!("found {other}")));
        }
        let listed = self.bootctl_list().await?;
        bootctl_list::default_among_ours(&listed)
            .map(|_| ())
            .map_err(|why| self.wrong("ask bootctl", why))
    }

    async fn nothing_listed_by_itself(&self) -> Result<(), StepError> {
        let auto_listed_images = boot_files::auto_listed_images(&self.disk.esp);
        let auto_listed = match self.files.status(&auto_listed_images).await? {
            Some(_) => self.files.names_in(&auto_listed_images).await?,
            None => Vec::new(),
        };
        if auto_listed.is_empty() {
            Ok(())
        } else {
            Err(self.wrong("list EFI/Linux", format!("it holds {auto_listed:?}")))
        }
    }

    async fn loader_is_the_signed_one(&self) -> Result<(), StepError> {
        let on_esp = self.files.read(boot_files::LOADER_ON_ESP).await?;
        let signed = self.files.read(boot_files::SYSTEMD_BOOT_SIGNED).await?;
        if on_esp == signed {
            Ok(())
        } else {
            Err(self.wrong(
                "compare the loader on Windows' ESP",
                "it is not the signed systemd-boot".to_owned(),
            ))
        }
    }

    async fn bootctl_list(&self) -> Result<String, StepError> {
        let mut args = vec![format!("--esp-path={}", layout::ESP_MOUNT_POINT)];
        if let EspPlace::Windows { .. } = self.disk.esp {
            args.push(format!("--boot-path={}", layout::XBOOTLDR_MOUNT_POINT));
        }
        args.extend(["list", "--no-pager", "--json=short"].map(str::to_owned));
        let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
        let list = self.files.system.chrooted(BOOTCTL, &borrowed, QUICK);
        self.run(&list).await
    }
}
