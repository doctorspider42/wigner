"""Philips Hue — lokalne API mostka (v1, po LAN, bez chmury Philipsa).

  python hue.py pair          # znajdź mostek i sparuj (wciśnij przycisk na mostku)
  python hue.py list          # pokoje i lampy
  python hue.py do salon "kolor #ff6a00 jasność 40"
  python hue.py do wszystkie wyłącz

Asystent steruje światłem tagiem w odpowiedzi: [ŚWIATŁO <cel> | <polecenie>], np.
  [ŚWIATŁO salon | wyłącz]   [ŚWIATŁO sypialnia | kolor #ff3300 jasność 30]   [ŚWIATŁO wszystkie | ciepłe]
Klucz do mostka siedzi w data/settings.json (lokalnie, poza gitem).
"""
from __future__ import annotations

import json
import re
import sys
import time
import unicodedata
import warnings
from pathlib import Path

import httpx

SETTINGS = Path(__file__).parent / "data" / "settings.json"
warnings.filterwarnings("ignore", message="Unverified HTTPS request")


class HueError(Exception):
    pass


def norm(text: str) -> str:
    t = unicodedata.normalize("NFKD", text.lower().replace("ł", "l"))
    return " ".join(re.findall(r"[a-z0-9#]+", "".join(c for c in t if not unicodedata.combining(c))))


# nazwy kolorów, które ludzie mówią — reszta jako #HEX od modelu
COLORS = {
    "czerwony": "#ff0000", "czerwone": "#ff0000", "zielony": "#00ff00", "zielone": "#00ff00",
    "niebieski": "#0000ff", "niebieskie": "#0000ff", "zolty": "#ffd000", "zolte": "#ffd000",
    "pomaranczowy": "#ff6a00", "pomaranczowe": "#ff6a00", "fioletowy": "#8a2be2", "fioletowe": "#8a2be2",
    "rozowy": "#ff4fa0", "rozowe": "#ff4fa0", "turkusowy": "#00d5c8", "turkusowe": "#00d5c8",
    "bialy": "#ffffff", "biale": "#ffffff", "blekitny": "#4aa8ff", "blekitne": "#4aa8ff",
}
# polskie nazwy pokoi -> typowe angielskie z aplikacji Hue (zapas, gdyby model podał polską nazwę)
ALIASES = {"salon": "living room", "pokoj dzienny": "living room", "sypialnia": "bedroom", "sypialni": "bedroom",
           "korytarz": "hallway", "przedpokoj": "hallway", "kuchnia": "kitchen", "kuchni": "kitchen",
           "lazienka": "bathroom", "lazience": "bathroom", "biuro": "office", "gabinet": "office"}
WHITE = {"cieple": 2700, "cieply": 2700, "neutralne": 4000, "neutralny": 4000, "zimne": 6000, "zimny": 6000,
         "dzienne": 5000, "relaks": 2200}


def rgb_to_xy(hexcolor: str) -> list[float]:
    """sRGB -> CIE xy (wzór Philipsa: gamma + macierz Wide RGB D65). Mostek sam przytnie do gamutu lampy."""
    h = hexcolor.lstrip("#")
    r, g, b = (int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))
    lin = [((c + 0.055) / 1.055) ** 2.4 if c > 0.04045 else c / 12.92 for c in (r, g, b)]
    X = lin[0] * 0.664511 + lin[1] * 0.154324 + lin[2] * 0.162028
    Y = lin[0] * 0.283881 + lin[1] * 0.668433 + lin[2] * 0.047685
    Z = lin[0] * 0.000088 + lin[1] * 0.072310 + lin[2] * 0.986039
    s = X + Y + Z
    return [round(X / s, 4), round(Y / s, 4)] if s else [0.3227, 0.329]


def parse_command(cmd: str) -> dict:
    """'kolor #ff0000 jasność 40' -> stan Hue. Rozumie: włącz/wyłącz, jasność N(%), kolor #hex|nazwa,
    temperatura N(K), ciepłe/zimne/neutralne."""
    raw = cmd.strip()
    n = norm(raw)
    words = n.split()
    st: dict = {}
    if any(w in words for w in ("wylacz", "zgas", "off", "wylaczone")):
        return {"on": False}
    if any(w in words for w in ("wlacz", "zapal", "on", "wlaczone", "zaswiec")):
        st["on"] = True
    if m := re.search(r"(?:jasnosc|jasno|bri)\s*(\d{1,3})", n):
        pct = max(1, min(100, int(m.group(1))))
        st.update(on=True, bri=round(pct * 254 / 100))
    if m := re.search(r"#([0-9a-f]{6})", raw.lower()):
        st.update(on=True, xy=rgb_to_xy(m.group(0)))
    else:
        for w in words:
            if w in COLORS:
                st.update(on=True, xy=rgb_to_xy(COLORS[w]))
                break
    if m := re.search(r"(?:temperatura|temp|barwa)\s*(\d{4,5})", n):
        st.update(on=True, ct=max(153, min(500, round(1e6 / int(m.group(1))))))
    else:
        for w in words:
            if w in WHITE:
                st.update(on=True, ct=max(153, min(500, round(1e6 / WHITE[w]))))
                break
    if not st:
        raise HueError(f"nie rozumiem polecenia „{raw}” (włącz / wyłącz / jasność N / kolor #hex / ciepłe / zimne)")
    return st


class Hue:
    def __init__(self, ip: str, user: str):
        self.ip, self.user = ip, user
        self.http = httpx.Client(timeout=4, verify=False)  # mostek ma certyfikat self-signed
        self.lights: dict[str, dict] = {}
        self.groups: dict[str, dict] = {}

    @classmethod
    def from_settings(cls) -> "Hue | None":
        cfg = load_settings().get("hue") or {}
        return cls(cfg["ip"], cfg["user"]) if cfg.get("ip") and cfg.get("user") else None

    def _url(self, path: str) -> str:
        return f"https://{self.ip}/api/{self.user}/{path}"

    def _check(self, r: httpx.Response):
        data = r.json()
        errs = [e["error"]["description"] for e in data if isinstance(e, dict) and "error" in e] if isinstance(data, list) else []
        if errs:
            raise HueError("; ".join(errs))
        return data

    def refresh(self):
        self.lights = self._check(self.http.get(self._url("lights")))
        self.groups = {k: v for k, v in self._check(self.http.get(self._url("groups"))).items()
                       if v.get("type") in ("Room", "Zone", "LightGroup")}
        return self

    def describe(self) -> str:
        """Kawałek promptu: co jest w domu i jak tym sterować."""
        if not self.lights:
            self.refresh()
        rooms = []
        for g in self.groups.values():
            names = [self.lights[i]["name"] for i in g.get("lights", []) if i in self.lights]
            rooms.append(f"{g['name']} ({', '.join(names)})" if names else g["name"])
        colorful = [lt["name"] for lt in self.lights.values() if "xy" in lt.get("state", {})]
        return ("Sterujesz światłami Philips Hue. Pokoje/strefy: " + "; ".join(rooms) + ". "
                + (f"Kolorowe lampy: {', '.join(colorful)}. " if colorful else "Lampy nie mają kolorów, tylko biel. ")
                + "W tagu podawaj nazwę DOKŁADNIE z tej listy (np. powiedziane „salon” -> nazwa pokoju z listy). "
                + "Żeby zmienić światło, dopisz NA KOŃCU odpowiedzi tag (jeden na cel, może być kilka):\n"
                  "[ŚWIATŁO <pokój albo lampa albo 'wszystkie'> | <polecenie>]\n"
                  "polecenia: włącz | wyłącz | jasność <1-100> | kolor #RRGGBB | ciepłe | neutralne | zimne "
                  "(można łączyć, np. 'kolor #ff6a00 jasność 40').\n"
                  "Przykłady: [ŚWIATŁO salon | wyłącz]  [ŚWIATŁO sypialnia | kolor #ff2a00 jasność 30]  [ŚWIATŁO wszystkie | ciepłe]\n"
                  "Kolor wybierz sam jako #RRGGBB (np. 'romantycznie' -> ciepła czerwień). Tag nie jest czytany na głos — "
                  "w zdaniu potwierdź krótko, co zrobiłeś.")

    def resolve(self, target: str) -> tuple[str, str, str]:
        """-> ('group'|'light', id, nazwa). Pokój wygrywa z lampą o podobnej nazwie."""
        if not self.lights:
            self.refresh()
        t = norm(target)
        t = ALIASES.get(t, t)
        if t in ("wszystkie", "wszystko", "dom", "caly dom", "wszedzie", "all"):
            return "group", "0", "wszystkie"
        for kind, items in (("group", self.groups), ("light", self.lights)):
            for i, v in items.items():
                if norm(v["name"]) == t:
                    return kind, i, v["name"]
        for kind, items in (("group", self.groups), ("light", self.lights)):
            for i, v in items.items():
                n = norm(v["name"])
                if t and (t in n or n in t):
                    return kind, i, v["name"]
        known = [g["name"] for g in self.groups.values()] + [lt["name"] for lt in self.lights.values()]
        raise HueError(f"nie znam „{target}”; są: {', '.join(known)}")

    def apply(self, target: str, command: str) -> dict:
        state = parse_command(command)
        kind, i, name = self.resolve(target)
        path = f"groups/{i}/action" if kind == "group" else f"lights/{i}/state"
        self._check(self.http.put(self._url(path), json=state))
        return {"target": name, "kind": kind, "state": state}


# ---------------------------------------------------------------- ustawienia, wyszukiwanie, parowanie
def load_settings() -> dict:
    try:
        return json.loads(SETTINGS.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def save_hue(cfg: dict):
    st = load_settings()
    st["hue"] = cfg
    SETTINGS.parent.mkdir(exist_ok=True)
    SETTINGS.write_text(json.dumps(st, ensure_ascii=False, indent=2), encoding="utf-8")


def probe(ip: str) -> dict | None:
    try:
        c = httpx.get(f"https://{ip}/api/0/config", timeout=1.5, verify=False).json()
        return c if isinstance(c, dict) and c.get("bridgeid") else None
    except Exception:
        return None


def discover() -> list[tuple[str, dict]]:
    """Mostki odpowiadające w LAN: lista z discovery.meethue.com + skan własnej podsieci /24."""
    import concurrent.futures as cf
    import socket
    ips: list[str] = []
    try:
        ips += [b["internalipaddress"] for b in httpx.get("https://discovery.meethue.com/", timeout=6).json()]
    except Exception:
        pass
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.connect(("10.255.255.255", 1))
        base = s.getsockname()[0].rsplit(".", 1)[0]
        ips += [f"{base}.{i}" for i in range(1, 255)]
    except OSError:
        pass
    with cf.ThreadPoolExecutor(64) as ex:
        return [(ip, c) for ip, c in zip(ips, ex.map(probe, ips)) if c]


def pair(ip: str, wait_s: int = 300) -> str:
    """Czeka, aż ktoś wciśnie przycisk na mostku, i zwraca klucz (username)."""
    end = time.time() + wait_s
    while time.time() < end:
        r = httpx.post(f"https://{ip}/api", json={"devicetype": "wigner#asystent"}, timeout=4, verify=False).json()
        if r and "success" in r[0]:
            return r[0]["success"]["username"]
        time.sleep(2)
    raise HueError("nikt nie wcisnął przycisku na mostku")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    cmd = sys.argv[1:] or ["list"]
    if cmd[0] == "pair":
        bridges = [(cmd[1], probe(cmd[1]))] if len(cmd) > 1 else discover()
        bridges = [b for b in bridges if b[1]]
        if not bridges:
            raise SystemExit("Nie znalazłem mostka Hue w sieci.")
        ip, c = bridges[0]
        print(f"Mostek: {c.get('name')} ({c.get('modelid')}) pod {ip}. WCIŚNIJ PRZYCISK NA MOSTKU (czekam do 5 min)…", flush=True)
        user = pair(ip)
        save_hue({"ip": ip, "user": user, "bridge_id": c.get("bridgeid")})
        print("Sparowane ✅ — klucz zapisany w data/settings.json", flush=True)
        print(Hue(ip, user).refresh().describe())
        return
    h = Hue.from_settings()
    if not h:
        raise SystemExit("Hue niesparowane — najpierw: python hue.py pair")
    if cmd[0] == "list":
        h.refresh()
        for g in h.groups.values():
            print(f"[{g['type']}] {g['name']}: {', '.join(h.lights[i]['name'] for i in g.get('lights', []) if i in h.lights)}")
        for i, lt in h.lights.items():
            s = lt.get("state", {})
            print(f"  lampa {i}: {lt['name']} — {'ON' if s.get('on') else 'off'}, jasność {round(s.get('bri', 0) / 2.54)}%,"
                  f" {'kolor' if 'xy' in s else 'biel'}, osiągalna: {s.get('reachable')}")
    elif cmd[0] == "do":
        print(h.apply(cmd[1], " ".join(cmd[2:])))


if __name__ == "__main__":
    main()
