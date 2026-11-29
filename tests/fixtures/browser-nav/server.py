# scripts/check-browser-nav.sh가 쓰는 시험용 웹 서버. 127.0.0.1에서만 연다.
#   /page/<이름>          <body id="이름"> 페이지
#   /slow/<이름>?ms=3000  늦게 답하는 페이지
#   /nocontent            204(문서가 바뀌지 않는 이동)
#   /refuse               답 없이 연결을 끊는다(불러오기 실패)
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        url = urlparse(self.path)
        parts = url.path.strip("/").split("/")
        if parts[0] == "slow":
            time.sleep(int(parse_qs(url.query).get("ms", ["3000"])[0]) / 1000)
        if parts[0] in ("page", "slow") and len(parts) > 1:
            name = parts[1]
            body = f'<!doctype html><title>{name}</title><body id="{name}">{name}</body>'.encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        elif parts[0] == "nocontent":
            self.send_response(204)
            self.end_headers()
        elif parts[0] == "refuse":
            self.close_connection = True
            self.connection.shutdown(2)
        else:
            self.send_error(404)

    def log_message(self, *args):
        pass


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
