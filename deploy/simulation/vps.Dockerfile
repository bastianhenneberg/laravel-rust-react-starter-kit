# A fresh Ubuntu 26.04 LTS server as Hetzner hands it out, booting systemd: setup-server.sh does the rest, as on the real
# one. The cloud image comes with snapd, sudo-rs as sudo and unattended-upgrades; so does this one.
FROM ubuntu:26.04
RUN apt-get update -q \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
        systemd systemd-sysv dbus ca-certificates iproute2 snapd sudo-rs unattended-upgrades \
    && rm -rf /var/lib/apt/lists/* \
    && rm -f /usr/sbin/policy-rc.d
# Docker's image forbids starting services on install (policy-rc.d) and loads no kernel modules; a server does both.
RUN systemctl mask systemd-modules-load.service
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
