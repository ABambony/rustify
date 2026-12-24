#!/usr/bin/env python3
"""Select a compatible iPhone UDID from xcodebuild -showdestinations."""
import re, sys
def pick(text, arch):
    choices = []
    for line in text.split("Ineligible destinations",1)[0].splitlines():
        f = dict(re.findall(r"(?:^|[,{])\s*(\w+):\s*([^,}]+?)\s*(?=[,}])",line))
        udid=f.get("id","")
        if f.get("platform")!="iOS Simulator" or not f.get("name","").startswith("iPhone"): continue
        if not re.fullmatch(r"[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}",udid): continue
        version=tuple(map(int,re.findall(r"\d+",f.get("OS","")))) or (0,)
        choices.append((version,"Pro Max" in f["name"],f.get("arch",arch)==arch,f["name"],udid))
    if not choices: raise ValueError("No compatible iPhone simulator in the active Xcode destinations")
    return max(choices)[-1]
if __name__=="__main__":
    try: print(pick(sys.stdin.read(),sys.argv[1] if len(sys.argv)>1 else "arm64"))
    except ValueError as e: sys.exit(str(e))
