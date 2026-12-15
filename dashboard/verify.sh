#!/bin/bash
set -eu
npm run build
node_modules/.bin/next start -H 127.0.0.1 -p 18713 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
sleep 2
kill -0 "$server"
npm test
CHROME_PATH=/usr/bin/chromium node_modules/.bin/lighthouse http://127.0.0.1:18713 --chrome-flags="--headless --disable-dev-shm-usage" --only-categories=performance,accessibility --output=json --output-path=.next/audit.json --quiet
node -e 'for(const c of Object.values(require("./.next/audit.json").categories)){console.log(c.title,c.score);if(c.score<.9)process.exitCode=1}'
