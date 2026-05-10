"""
RyzenAdj HTTP Bridge Server
Runs on Windows with Administrator/SYSTEM privileges.
Exposes ryzenadj commands over HTTP so WSL2 daemons can use them.

Usage:
    python ryzenadj_bridge.py [--port 5930] [--ryzenadj-path "C:\\Users\\barcz\\AppData\\Local\\ryzenadj\\ryzenadj.exe"]

Endpoints:
    GET  /info    -> returns ryzenadj --info output (temp, TDP, etc.)
    POST /apply   -> applies TDP settings (JSON body: {"stapm": 15000, "fast": 18000, "slow": 15000})
    GET  /health  -> returns {"status": "ok"}
"""

import json
import subprocess
import sys
import os
import signal
import argparse
from http.server import HTTPServer, BaseHTTPRequestHandler

DEFAULT_PORT = 5930
DEFAULT_RYZENADJ = os.path.join(
    os.environ.get("LOCALAPPDATA", r"C:\Users\barcz\AppData\Local"),
    "ryzenadj",
    "ryzenadj.exe",
)

ryzenadj_path = DEFAULT_RYZENADJ


class RyzenAdjHandler(BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        # Custom logging format
        print(f"[{self.log_date_time_string()}] {format % args}")

    def _send_json(self, data, status=200):
        body = json.dumps(data, indent=2).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", len(body))
        self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(body)

    def _send_text(self, text, status=200):
        body = text.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", len(body))
        self.end_headers()
        self.wfile.write(body)

    def do_OPTIONS(self):
        self.send_response(200)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.end_headers()

    def do_GET(self):
        if self.path == "/health":
            self._send_json({"status": "ok", "ryzenadj": ryzenadj_path})
        elif self.path == "/info":
            self._handle_info()
        else:
            self._send_json({"error": f"Unknown endpoint: {self.path}"}, 404)

    def do_POST(self):
        if self.path == "/apply":
            self._handle_apply()
        else:
            self._send_json({"error": f"Unknown endpoint: {self.path}"}, 404)

    def _handle_info(self):
        """Run ryzenadj --info and return the output."""
        try:
            result = subprocess.run(
                [ryzenadj_path, "--info"],
                capture_output=True,
                text=True,
                timeout=10,
            )
            if result.returncode != 0:
                self._send_json({
                    "error": f"ryzenadj exited with code {result.returncode}",
                    "stdout": result.stdout.strip(),
                    "stderr": result.stderr.strip(),
                }, 500)
                return

            # Parse the markdown table output into structured data
            parsed = parse_ryzenadj_output(result.stdout)
            parsed["raw"] = result.stdout.strip()
            self._send_json(parsed)
        except subprocess.TimeoutExpired:
            self._send_json({"error": "ryzenadj timed out"}, 504)
        except FileNotFoundError:
            self._send_json({"error": f"ryzenadj not found at {ryzenadj_path}"}, 500)
        except Exception as e:
            self._send_json({"error": str(e)}, 500)

    def _handle_apply(self):
        """Apply TDP limits via ryzenadj."""
        try:
            length = int(self.headers.get("Content-Length", 0))
            body = self.rfile.read(length)
            data = json.loads(body) if body else {}
        except (json.JSONDecodeError, ValueError):
            self._send_json({"error": "Invalid JSON body"}, 400)
            return

        args = [ryzenadj_path]
        if "stapm" in data:
            args += ["--stapm-limit", str(int(data["stapm"]))]
        if "fast" in data:
            args += ["--fast-limit", str(int(data["fast"]))]
        if "slow" in data:
            args += ["--slow-limit", str(int(data["slow"]))]
        if "tctl_temp" in data:
            args += ["--tctl-temp", str(int(data["tctl_temp"]))]

        if len(args) == 1:
            self._send_json({"error": "No TDP parameters provided"}, 400)
            return

        try:
            print(f"  Applying: {' '.join(args)}")
            result = subprocess.run(
                args,
                capture_output=True,
                text=True,
                timeout=10,
            )
            self._send_json({
                "success": result.returncode == 0,
                "returncode": result.returncode,
                "stdout": result.stdout.strip(),
                "stderr": result.stderr.strip(),
                "applied": data,
            })
        except Exception as e:
            self._send_json({"error": str(e)}, 500)


def parse_ryzenadj_output(output: str) -> dict:
    """Parse ryzenadj markdown table output into a dict."""
    result = {}
    for line in output.split("\n"):
        line = line.strip()
        if not line.startswith("|"):
            # Header lines
            if line.startswith("CPU Family:"):
                result["cpu_family"] = line.split(":", 1)[1].strip()
            elif line.startswith("SMU BIOS Interface Version:"):
                result["smu_version"] = line.split(":", 1)[1].strip()
            elif line.startswith("PM Table Version:"):
                result["pm_table_version"] = line.split(":", 1)[1].strip()
            continue

        parts = [p.strip() for p in line.split("|")]
        # parts: ['', name, value, parameter, '']
        parts = [p for p in parts if p]  # remove empty strings from pipe splits
        if len(parts) < 2:
            continue
        if parts[0] == "Name" or parts[0].startswith("---"):
            continue

        name = parts[0]
        try:
            value = float(parts[1])
        except (ValueError, IndexError):
            continue

        # Map important fields
        name_upper = name.upper()
        if "THM VALUE CORE" in name_upper:
            result["cpu_temp_c"] = value
        elif "THM LIMIT CORE" in name_upper:
            result["thermal_limit_c"] = value
        elif name_upper == "STAPM LIMIT":
            result["stapm_limit_mw"] = value
        elif name_upper == "STAPM VALUE":
            result["stapm_value_mw"] = value
        elif name_upper == "PPT LIMIT FAST":
            result["fast_limit_mw"] = value
        elif name_upper == "PPT VALUE FAST":
            result["fast_value_mw"] = value
        elif name_upper == "PPT LIMIT SLOW":
            result["slow_limit_mw"] = value
        elif name_upper == "PPT VALUE SLOW":
            result["slow_value_mw"] = value
        elif "STT LIMIT APU" in name_upper:
            result["skin_temp_limit_c"] = value
        elif "STT VALUE APU" in name_upper:
            result["skin_temp_value_c"] = value

    return result


def main():
    global ryzenadj_path

    parser = argparse.ArgumentParser(description="RyzenAdj HTTP Bridge")
    parser.add_argument("--port", type=int, default=DEFAULT_PORT)
    parser.add_argument("--ryzenadj-path", default=DEFAULT_RYZENADJ)
    args = parser.parse_args()

    ryzenadj_path = args.ryzenadj_path

    if not os.path.exists(ryzenadj_path):
        print(f"ERROR: ryzenadj not found at {ryzenadj_path}")
        sys.exit(1)

    # Verify ryzenadj works
    print(f"RyzenAdj path: {ryzenadj_path}")
    test = subprocess.run(
        [ryzenadj_path, "--info"],
        capture_output=True,
        text=True,
        timeout=10,
    )
    if test.returncode != 0:
        print(f"WARNING: ryzenadj --info failed (exit {test.returncode})")
        print(f"  stdout: {test.stdout.strip()}")
        print(f"  stderr: {test.stderr.strip()}")
        print("  This bridge needs to run with Administrator privileges!")
    else:
        print("ryzenadj --info OK, temperature data available")

    server = HTTPServer(("127.0.0.1", args.port), RyzenAdjHandler)
    print(f"\n🚀 RyzenAdj HTTP Bridge listening on http://127.0.0.1:{args.port}")
    print(f"   GET  /info   - read CPU temp & power state")
    print(f"   POST /apply  - set TDP limits")
    print(f"   GET  /health - health check")
    print(f"\n   Press Ctrl+C to stop\n")

    # Graceful shutdown
    def shutdown(sig, frame):
        print("\nShutting down...")
        server.shutdown()
        sys.exit(0)

    signal.signal(signal.SIGINT, shutdown)
    signal.signal(signal.SIGTERM, shutdown)

    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
        print("Bridge stopped.")


if __name__ == "__main__":
    main()
