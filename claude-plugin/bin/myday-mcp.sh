#!/bin/sh
# Starts the MCP server built into the MyDay Mac app. It runs on this Mac, reads MyDay's own
# database here, and talks to Claude over stdin and stdout only: it opens no network connection.
if [ ! -x /Applications/MyDay.app/Contents/MacOS/myday ]; then
  echo "MyDay is not installed in /Applications. Get it at https://trymyday.com" >&2
  exit 1
fi
exec /Applications/MyDay.app/Contents/MacOS/myday --mcp
