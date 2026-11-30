import json, time, urllib.request, urllib.error, concurrent.futures, threading

BASE = "http://127.0.0.1:18901"
TOKEN = {"Authorization": "Bearer loadtest-token"}

def req(method, path, body=None):
    data = body.encode() if body else None
    r = urllib.request.Request(BASE + path, data=data, method=method,
                               headers=dict(TOKEN, **({"Content-Type": "application/json"} if data else {})))
    t0 = time.perf_counter()
    try:
        with urllib.request.urlopen(r, timeout=30) as resp:
            resp.read(); return resp.status, time.perf_counter() - t0
    except urllib.error.HTTPError as e:
        e.read(); return e.code, time.perf_counter() - t0
    except Exception:
        return 0, time.perf_counter() - t0

workload = ([("GET", "/api/muse/bootstrap", None)] * 1250
            + [("POST", "/api/muse/draws", json.dumps(b)) for b in [
                {"categories": ["character"], "count": 1, "format": "text"},
                {"categories": ["character","weapon","clothing"], "count": 3, "format": "text"},
                {"categories": ["world","faction"], "count": 2, "format": "text"},
                {"categories": ["animal","plant","event","prop"], "count": 1, "format": "text"}]] * 312
            + [("GET", "/api/muse/materials?limit=50", None)] * 1250
            + [("GET", "/api/muse/draws?limit=20", None)] * 400)

t0 = time.time()
results = []
lock = threading.Lock()
def run(item):
    s, dt = req(*item)
    with lock: results.append((item[0], s, dt))
with concurrent.futures.ThreadPoolExecutor(max_workers=32) as pool:
    list(pool.map(run, workload))
elapsed = time.time() - t0

ok = [r for r in results if r[1] == 200]
fail = [r for r in results if r[1] != 200]
lat = sorted(r[2] for r in results)
def pct(p):
    return lat[min(len(lat) - 1, int(len(lat) * p))] if lat else 0
summary = {
    "total": len(results), "ok": len(ok), "failed": len(fail),
    "elapsed_sec": round(elapsed, 2), "rps": round(len(results) / elapsed, 1),
    "latency_ms": {"p50": round(pct(0.50) * 1000, 1), "p95": round(pct(0.95) * 1000, 1),
                   "p99": round(pct(0.99) * 1000, 1), "max": round(lat[-1] * 1000, 1)},
    "failure_detail": sorted({(m, s) for m, s, _ in fail}),
}
print(json.dumps(summary, ensure_ascii=False, indent=2))
open("summary.json", "w").write(json.dumps(summary, ensure_ascii=False, indent=2))