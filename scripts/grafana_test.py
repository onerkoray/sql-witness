"""Import the real dashboard and run every query against a replay of --observe-test --watch-ui.
Requires local Docker images. Only Grafana is published, on a random loopback port.
"""
import base64
from contextlib import ExitStack
import json
import os
from pathlib import Path
import secrets
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.parse import urlencode
from urllib.request import build_opener, ProxyHandler, Request

ROOT = Path(__file__).resolve().parents[1]
dashboard = json.loads((ROOT/"web/sql-witness-grafana.json").read_text(encoding="utf8"))
metrics = ROOT/"target/observability.prom"


def docker(*args, env=None):
    return subprocess.check_output(["docker", *args], text=True, env=env).strip()


def exercise():
    assert metrics.is_file() and "sql_witness_anomalies_total" in metrics.read_text()
    with TemporaryDirectory() as temporary, ExitStack() as stack:
        def start(*args, env=None):
            container = docker("run", "-d", "--pull=never", "--rm", *args, env=env)
            stack.callback(docker, "stop", "-t", "4", container)
            return container

        config = Path(temporary)/"prometheus.yml"
        config.write_text("""global:
  scrape_interval: 1s
scrape_configs:
  - job_name: sql-witness
    fallback_scrape_protocol: PrometheusText0.0.4
    static_configs:
      - targets: ['127.0.0.1:80']
""", encoding="utf8")
        front = start("-p", "127.0.0.1::3000", "--mount",
                      f"type=bind,source={metrics},target=/usr/share/nginx/html/metrics,readonly",
                      "nginx:1.28-alpine")
        network = "container:"+front
        start("--network", network, "--mount",
              f"type=bind,source={config},target=/etc/prometheus/prometheus.yml,readonly",
              "prom/prometheus:v3.9.1", "--config.file=/etc/prometheus/prometheus.yml",
              "--web.listen-address=127.0.0.1:9090")
        password = secrets.token_urlsafe(24)
        start("--network", network, "-e", "GF_SECURITY_ADMIN_PASSWORD", "-e", "GF_ANALYTICS_REPORTING_ENABLED=false",
              "-e", "GF_ANALYTICS_CHECK_FOR_UPDATES=false", "-e", "GF_PLUGINS_PREINSTALL_DISABLED=true",
              "grafana/grafana:12.3.2", env=dict(os.environ, GF_SECURITY_ADMIN_PASSWORD=password))
        host = docker("port", front, "3000/tcp")
        assert host.startswith("127.0.0.1:")
        client = build_opener(ProxyHandler({}))
        auth = "Basic "+base64.b64encode(("admin:"+password).encode()).decode()

        def api(path, body=None):
            req = Request("http://"+host+"/api/"+path, json.dumps(body).encode() if body else None,
                          {"Authorization":auth, "Content-Type":"application/json"})
            with client.open(req, timeout=7) as reply:
                return json.load(reply)

        for attempt in range(60):
            try:
                if api("health")["database"] == "ok":
                    break
            except OSError:
                pass
            time.sleep(1)
        else:
            raise RuntimeError("Grafana startup timeout")
        api("datasources", dict(name="local", uid="localprom", type="prometheus", access="proxy",
                                url="http://127.0.0.1:9090", isDefault=True))
        result = api("dashboards/db", dict(dashboard=dashboard))
        assert result["status"] == "success"
        panels = api("dashboards/uid/"+dashboard["uid"])["dashboard"]["panels"]
        assert len(panels) == 10
        checked = 0
        time.sleep(4)
        for panel in panels:
            for target in panel["targets"]:
                expr = target["expr"].replace("${source:regex}","default").replace("$__rate_interval","1m")
                data = api("datasources/proxy/uid/localprom/api/v1/query?"+urlencode(dict(query=expr)))
                assert data["status"] == "success" and data["data"]["result"], (expr, data)
                assert data["data"]["result"][0]["metric"]["source"] == "default"
                checked += 1
        print(json.dumps(dict(grafana="12.3.2", prometheus="3.9.1", panels=len(panels),
                              source="replayed_postgres_fixture", queries=checked)))


if __name__ == "__main__":
    exercise()
