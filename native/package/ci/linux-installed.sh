# In the bare container of linux.sh, as root: the deb is installed with what it declares, used by an ordinary user
# (linux-used.sh), then removed. The AppImage is started once too.
set -eu
. /src/native/package/ci/step.sh
deb=$(ls /results/*.deb)
# not `name`, which `step` uses
package=$(dpkg-deb -f "$deb" Package)

install() {
  apt-get update &&
    apt-get install -y --no-install-recommends "$deb"
}

libraries() {
  # ldd fails on a program that is not there, not on a library that is not
  ldd /opt/Atrium/atrium /opt/Atrium/atrium-webview /opt/Atrium/resources/atrium-server /opt/Atrium/resources/atrium-dictation >/tmp/libraries || return 1
  ! grep "not found" /tmp/libraries
}

remove() {
  apt-get remove -y "$package" || return 1
  for left in /opt/Atrium /usr/bin/atrium /usr/share/applications/atrium.desktop; do
    if [ -e "$left" ]; then
      echo "still there after the removal: $left"
      return 1
    fi
  done
}

step install install
step libraries libraries
step used su atrium -c 'sh /src/native/package/ci/linux-used.sh'
step remove remove
