#!/bin/sh
# Stands in for atrium-dictation in the tests: leaves its process id in $STARTS, says it listens at $ADDRESS, and ends
# with its standard input.
echo "$$" >> "$STARTS"
echo "{\"address\":\"$ADDRESS\"}"
exec /bin/cat > /dev/null
