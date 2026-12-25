#!/system/bin/sh

DATA=/data/adb/sowl

ui_print "- 安装 Sowl 模块"

for f in ctl.sh update.sh service.sh action.sh uninstall.sh sing-box/service.sh sing-box/watchdog.sh sing-box/update.sh sing-box/update-source.sh; do
    chmod 0755 "$MODPATH/$f"
done

mkdir -p "$DATA/bin" "$DATA/run"
chmod 0755 "$DATA" "$DATA/bin" "$DATA/run"

ui_print "- 控制脚本: $MODPATH/ctl.sh"
ui_print "- 核心路径: $DATA/bin/sing-box"
ui_print "- 配置路径: $DATA/config.json"
