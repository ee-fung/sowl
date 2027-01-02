#!/system/bin/sh
MODDIR=${0%/*}

# Spawn a detached waiter so KernelSU's service stage is never blocked.
exec "$MODDIR/bin/sowl" boot-start
