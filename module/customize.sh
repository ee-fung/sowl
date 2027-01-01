#!/system/bin/sh

ui_print "- 安装 Sowl 模块"
chmod 0755 "$MODPATH/bin/sowl" "$MODPATH/emulated-soft-reboot.sh" "$MODPATH/service.sh" "$MODPATH/action.sh" "$MODPATH/uninstall.sh" "$MODPATH/customize.sh" || exit 1
"$MODPATH/bin/sowl" install || exit 1
ui_print "- 核心路径: /data/adb/sowl/bin/sing-box"
ui_print "- 配置路径: /data/adb/sowl/config.json"
