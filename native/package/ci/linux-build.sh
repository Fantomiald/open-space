# In the build container of linux.sh: the sources are copied, so that nothing of the computer's own node_modules or
# build output is used, then checked, tested, built and packaged.
set -eu
. /src/native/package/ci/step.sh

# chained with &&: `set -e` does not stop a function that `step` runs, and a pipe would hide the first tar's failure
copy() {
  tar -C /src --exclude=./.git --exclude=node_modules --exclude=./native/target --exclude=./server/target --exclude=./release --exclude=./out --exclude=./dist -cf /tmp/sources.tar . &&
    tar -C /work -xf /tmp/sources.tar &&
    # some tests ask git about the folder they run in
    cd /work && git init -q && git add -A && git -c user.name=ci -c user.email=ci@localhost commit -qm copy
}

step copy copy
cd /work
# a test run needs no debug symbols, and GNU ld takes a quarter of an hour to link each program with them
export CARGO_PROFILE_DEV_DEBUG=0
step npm-ci npm ci
step check npm run check
step lint npm run lint
step test npm test
step build npm run build
step package npm run app
cp release/native/linux/*.deb release/native/linux/*.AppImage /results/
