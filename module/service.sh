#!/system/bin/sh
MODDIR=${0%/*}

# Soft reboot restarts Android's network stack after this stage runs, so wait
# briefly for boot completion and a real default interface before starting.
i=0
while [ "$i" -lt 30 ]; do
  if [ "$(getprop sys.boot_completed)" = "1" ] && /system/bin/ip route show table all 2>/dev/null | grep -qE '^default .* dev (wlan|rmnet|eth)'; then
    break
  fi
  sleep 1
  i=$((i + 1))
done

exec "$MODDIR/bin/sowl" restart
