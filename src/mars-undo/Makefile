DESTDIR ?=

install:
	install -Dm755 mars-undo $(DESTDIR)/usr/lib/mars-undo/mars-undo
	install -Dm644 mars-undo-prepare.hook $(DESTDIR)/usr/share/libalpm/hooks/00-mars-undo-prepare.hook
	install -Dm644 mars-undo-arm.hook $(DESTDIR)/usr/share/libalpm/hooks/zzz-mars-undo-arm.hook
	install -Dm644 mars-undo-removals.hook $(DESTDIR)/usr/share/libalpm/hooks/00-mars-undo-note-removals.hook
	install -Dm644 mars-undo-held.hook $(DESTDIR)/usr/share/libalpm/hooks/zzz-mars-undo-held.hook
	install -Dm644 -t $(DESTDIR)/usr/lib/systemd/system mars-undo-check.service mars-undo-after.service mars-undo-mark.service mars-undo-give-back.service mars-undo-initrd.service mars-undo-sleep.service
	for target in hibernate hybrid-sleep suspend-then-hibernate; do \
		install -dm755 $(DESTDIR)/usr/lib/systemd/system/$$target.target.wants && \
		ln -sf ../mars-undo-sleep.service $(DESTDIR)/usr/lib/systemd/system/$$target.target.wants/mars-undo-sleep.service || exit 1; \
	done
	install -dm755 $(DESTDIR)/usr/lib/systemd/system/sysinit.target.wants
	ln -sf ../mars-undo-mark.service $(DESTDIR)/usr/lib/systemd/system/sysinit.target.wants/mars-undo-mark.service
	install -dm755 $(DESTDIR)/usr/lib/systemd/system/boot-complete.target.requires
	ln -sf ../mars-undo-check.service $(DESTDIR)/usr/lib/systemd/system/boot-complete.target.requires/mars-undo-check.service
	install -dm755 $(DESTDIR)/usr/lib/systemd/system/multi-user.target.wants
	ln -sf ../mars-undo-after.service $(DESTDIR)/usr/lib/systemd/system/multi-user.target.wants/mars-undo-after.service
	install -Dm644 initcpio-install $(DESTDIR)/usr/lib/initcpio/install/mars-undo
	[ -e $(DESTDIR)/etc/mars-undo/watch ] || install -Dm644 watch $(DESTDIR)/etc/mars-undo/watch
	install -Dm644 -t $(DESTDIR)/usr/lib/mars-undo/watch.d watch.d/mars.conf
	install -dm755 $(DESTDIR)/etc/mars-undo/watch.d
	install -Dm644 mars-undo-now.service $(DESTDIR)/usr/lib/systemd/system/mars-undo-now.service
	install -Dm644 mars-undo-cancel.service $(DESTDIR)/usr/lib/systemd/system/mars-undo-cancel.service
	install -Dm644 emergency.service.d/mars-undo.conf $(DESTDIR)/usr/lib/systemd/system/emergency.service.d/mars-undo.conf
	install -Dm644 -t $(DESTDIR)/usr/lib/systemd/user mars-undo-notice.path mars-undo-notice.service
	install -dm755 $(DESTDIR)/usr/lib/systemd/user/graphical-session.target.wants
	ln -sf ../mars-undo-notice.path $(DESTDIR)/usr/lib/systemd/user/graphical-session.target.wants/mars-undo-notice.path
	install -Dm644 50-mars-undo.rules $(DESTDIR)/usr/share/polkit-1/rules.d/50-mars-undo.rules
	install -Dm644 com.marslinux.undo.policy $(DESTDIR)/usr/share/polkit-1/actions/com.marslinux.undo.policy
	install -Dm644 sysctl.conf $(DESTDIR)/usr/lib/sysctl.d/50-mars-undo.conf
	[ -n "$(DESTDIR)" ] || systemctl daemon-reload
	[ -n "$(DESTDIR)" ] || mkinitcpio -P

.PHONY: install
