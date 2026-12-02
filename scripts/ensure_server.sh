#!/bin/bash
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPTS="$ROOT/scripts"
# Đảm bảo server radio-video-merger đang chạy, bind 0.0.0.0 và API thật sự sống.
# Kiểm tra 3 tầng: process → port bind đúng interface → API trả JSON thật.
# In: SERVER_OK | SERVER_BIND_LOOPBACK -> restart | SERVER_RESTARTED | SERVER_FAILED
BIN=$ROOT/target/release/radio-video-merger
APP_DIR=$ROOT
LOG=$ROOT/server.log

api_ok() { curl -s -m 3 -o /dev/null -w '%{http_code}' http://127.0.0.1:3000/api/presets | grep -q 200; }

if api_ok; then
  # Đã sống — nhưng phải bind 0.0.0.0 thì preview proxy mới chạm được.
  if (ss -tlnp 2>/dev/null | grep ':3000' | grep -q '127.0.0.1'); then
    echo "SERVER_BIND_LOOPBACK -> restart"
    pkill -f 'target/release/radio-video-merger' 2>/dev/null
    sleep 0.5
  else
    echo "SERVER_OK"
    exit 0
  fi
fi

# Dọn process rắn nếu còn sót
pkill -f 'target/release/radio-video-merger' 2>/dev/null
sleep 0.5

cd "$APP_DIR" || { echo "SERVER_FAILED (no app dir)"; exit 1; }
setsid nohup "$BIN" >> "$LOG" 2>&1 < /dev/null &

# Health-check: tối đa 10 lần × 1s, chờ API thật sự trả JSON
for i in $(seq 1 10); do
  sleep 1
  if api_ok; then
    echo "SERVER_RESTARTED"
    exit 0
  fi
done
echo "SERVER_FAILED"
tail -5 "$LOG"
exit 1
