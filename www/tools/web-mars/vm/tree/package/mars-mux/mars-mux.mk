MARS_MUX_VERSION = 1
MARS_MUX_SITE = $(BR2_EXTERNAL_MARS_WEB_PATH)/package/mars-mux/src
MARS_MUX_SITE_METHOD = local
MARS_MUX_LICENSE = MIT

define MARS_MUX_BUILD_CMDS
	$(TARGET_CC) $(TARGET_CFLAGS) $(TARGET_LDFLAGS) -o $(@D)/mars-mux $(@D)/mars-mux.c
endef

define MARS_MUX_INSTALL_TARGET_CMDS
	$(INSTALL) -D -m 0755 $(@D)/mars-mux $(TARGET_DIR)/usr/sbin/mars-terminal
endef

$(eval $(generic-package))
