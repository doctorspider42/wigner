"""Ambilight przez lokalny jointSPACE v6. Parowanie jest osobne od wywołań MCP."""
import asyncio
import json
import os
from pathlib import Path

from haphilipsjs import PhilipsTV


def host():
    return os.environ["WIGNER_TV_ADDRESS"].rsplit(":", 1)[0]


def credentials_file():
    return Path(__file__).parent / "data" / f"philips-{host()}.json"


async def pair():
    tv = PhilipsTV(host(), 6, secured_transport=True)
    try:
        await tv.getSystem()
        state = await tv.pairRequest("wigner", "Wigner", "Wigner", "Windows", "native")
        pin = input("PIN z telewizora: ").strip()
        username, password = await tv.pairGrant(state, pin)
        path = credentials_file()
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(dict(username=username, password=password)), encoding="utf-8")
        os.replace(tmp, path)
    finally:
        await tv.aclose()


async def control(action, style, preset):
    path = credentials_file()
    if not path.exists():
        raise ValueError("Philips wymaga jednorazowego sparowania Wignera kodem PIN z TV.")
    tv = PhilipsTV(host(), 6, secured_transport=True, **json.loads(path.read_bytes()))
    try:
        await tv.getSystem()
        if action in ("styles", "set_style"):
            await tv.getAmbilightSupportedStyles()
            options = {k: v.get("menuSettings", []) for k, v in tv.ambilight_styles.items()}
            if action == "styles":
                return options
            if style not in options or (preset and preset not in options[style]):
                raise ValueError(f"Wybierz styl i wariant dostępny na TV: {options}")
            config = {"styleName": style, "isExpert": False}
            if preset:
                config["menuSetting"] = preset
            if not await tv.setAmbilightCurrentConfiguration(config):
                raise RuntimeError("TV odrzucił zmianę stylu.")
        elif action in ("on", "off"):
            if not await tv.setAmbilightPower(action.title()):
                raise RuntimeError("TV odrzucił zmianę zasilania Ambilight.")
        elif action != "status":
            raise ValueError("Nieznana akcja Ambilight.")
        return {"power": await tv.getAmbilightPower(), "configuration": await tv.getAmbilightCurrentConfiguration()}
    finally:
        await tv.aclose()


def ambilight(action, style=None, preset=None):
    return json.dumps(asyncio.run(control(action, style, preset)), ensure_ascii=False)


if __name__ == "__main__":
    asyncio.run(pair())
