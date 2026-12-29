"""Opens the built program in a new folder and uses it as a program and an AI would. No account is needed.

python tests/smoke.py PATH_OF_THE_PROGRAM
"""
import json, os, pathlib, subprocess, sys, tempfile, time, urllib.error, urllib.request

program = str(pathlib.Path(sys.argv[1]).resolve())
folder = pathlib.Path(tempfile.mkdtemp(prefix="whatsapp-api-"))


def own(*words, text=None):
    done = subprocess.run([program, "--folder", str(folder), *words], input=text, capture_output=True, encoding="utf-8", timeout=60)
    return done.returncode, done.stdout


def http(url, token="", body=None, **headers):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(url, data, {**({"Authorization": "Bearer " + token} if token else {}), **headers})
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            return answer.status, answer.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


code, text = own("info")  # opens the program behind, as an AI does
assert code == 0, "the program did not open"
info = json.loads(text)
url, token = info["url"], info["token"]
try:
    assert pathlib.Path(info["folder"]) == folder
    if os.name == "posix":
        assert folder.stat().st_mode & 0o077 == 0 and (folder / "api.json").stat().st_mode & 0o077 == 0
    assert http(url + "/v1/status")[0] == 401
    assert http(url + "/v1/status", "x" * len(token))[0] == 401
    assert http(url + "/v1/status", token, Origin="http://example.com")[0] == 403
    assert http(url + "/v1/status", token, Host="example.com")[0] == 403
    assert http(url + "/v1/logout", token)[0] == 405
    status, body = http(url + "/v1/status", token)
    assert status == 200 and json.loads(body)["ok"] is True
    status, body = http(url + "/v1/send", token, {"chat": "14155550123", "text": "x", "lang": "en"})
    assert status == 503 and json.loads(body)["message"] == "WhatsApp is not connected", body
    assert b"<!doctype html>" in http(url + "/login")[1]
    assert "/v1/send" in json.loads(http(url + "/openapi.json")[1])["paths"]
    status, body = http(url + "/v1/upload", token, {"name": "a.txt", "data": "b2k="})
    assert status == 200 and http(url + "/files/a.txt", token)[1] == b"oi"
    assert http(url + "/call/sound", token)[0] == 404 and http(url + "/call/video", "x")[0] == 401
    assert own("ask", '{"op":"nothing"}')[0] == 1
    asked = [{"id": 1, "method": "initialize", "params": {}}, {"method": "notifications/initialized"}, {"id": 2, "method": "tools/list"},
             {"id": 3, "method": "tools/call", "params": {"name": "status", "arguments": {}}}]
    code, text = own("mcp", text="".join(json.dumps({"jsonrpc": "2.0", **one}) + "\n" for one in asked))
    answers = [json.loads(line) for line in text.splitlines()]
    assert code == 0 and [one["id"] for one in answers] == [1, 2, 3]
    assert len(answers[1]["result"]["tools"]) > 10 and answers[2]["result"]["isError"] is False
    # The page that opens in the browser gets the token once.
    login = json.loads(http(url + "/v1/login", token, {})[1])
    if login["ok"]:
        key = login["page"].split("#")[1]
        ask = lambda: urllib.request.urlopen(urllib.request.Request(url + "/session", key.encode()), timeout=10)
        assert json.loads(ask().read())["token"] == token
        try:
            ask()
            raise SystemExit("a key served twice")
        except urllib.error.HTTPError as error:
            assert error.code == 401
    print("ok;", "WhatsApp gave a code" if login["ok"] else f"no code from here: {login['message']}")
finally:
    if os.name == "nt":
        subprocess.run(["taskkill", "/f", "/im", pathlib.Path(program).name], capture_output=True)
    else:
        subprocess.run(["pkill", "-f", f"{program} --folder {folder}"])
    time.sleep(1)
