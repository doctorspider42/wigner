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


async def picture_style(preset):
    tv = PhilipsTV(host(), 6, secured_transport=True, **json.loads(credentials_file().read_bytes()))
    try:
        await tv.getSystem()
        structure = await tv.getMenuItemsSettingsStructure() or {}
        pending = [structure.get("node") or {}]
        while pending:
            node = pending.pop()
            if node.get("context") == "picture_style" and node.get("type") == "LIST_NODE":
                break
            pending.extend(node.get("data", {}).get("nodes", []))
        else:
            raise ValueError("Philips nie udostępnia ustawienia stylu obrazu przez API.")

        node_id = node["node_id"]
        async def read():
            values = await tv.getMenuItemsSettingsCurrentValue([node_id])
            if not values.get(node_id):
                raise RuntimeError("Brak odczytu stylu obrazu z TV.")
            return values[node_id]

        current = await read()
        data = current.get("data", {})
        names = {item["enum_id"]: item["string_id"].rsplit(".", 1)[-1].removeprefix("MAIN_")
                 for item in data.get("enum_values", []) if item.get("string_id")}
        available = {names[item["enum_id"]]: item["enum_id"] for item in data.get("enum_values", [])
                     if item["enum_id"] in names and item.get("available", True) and item.get("controllable", True)}
        if not current.get("Controllable", True) or not current.get("Available", True):
            available.clear()
        selected = data.get("selected_item")
        if preset is not None:
            key = preset.strip().upper()
            key = {"GRA": "GAME", "STANDARDOWY": "STANDARD"}.get(key, key)
            if key not in available:
                raise ValueError(f"TV nie oferuje tego trybu na aktualnym źródle. Dostępne: {list(available)}")
            wanted = available[key]
            if selected != wanted:
                if await tv.postMenuItemsSettingsUpdateData({node_id: {"select_item": wanted}}) is None:
                    raise RuntimeError("TV odrzucił zmianę stylu obrazu.")
                selected = (await read()).get("data", {}).get("selected_item")
                if selected != wanted:
                    raise RuntimeError("TV nie potwierdził zmiany stylu obrazu.")
        return {"aktywny": names.get(selected), "dostępne": list(available)}
    finally:
        await tv.aclose()


def picture(preset=None):
    return json.dumps(asyncio.run(picture_style(preset)), ensure_ascii=False)


if __name__ == "__main__":
    asyncio.run(pair())
