#!/usr/bin/env python3
"""Generate a conventional checked-in Xcode project. Python stdlib only.

Run after adding/removing Swift or resource files. --check only detects drift.
IDs are derived from semantic keys, so changing one file does not churn others.
"""
from __future__ import annotations
import argparse, hashlib, json, re
from collections import defaultdict
from pathlib import Path
from xml.etree import ElementTree as ET

root = Path(__file__).resolve().parents[1]
project_dir = root / "RustifyIOS.xcodeproj"
def uid(key):
    return hashlib.sha256(("rustify-ios-project-v1/" + key).encode()).hexdigest()[:24].upper()
objects = {}
def add(key, isa, **fields):
    ident = uid(key)
    assert ident not in objects, key
    objects[ident] = {"isa": isa, **fields}
    return ident

def encode(value, depth=0):
    if isinstance(value, dict):
        return "{\n" + "".join("\t"*(depth+1) + encode(k)+ " = " + encode(v, depth+1) + ";\n"
                               for k,v in value.items()) + "\t"*depth + "}"
    if isinstance(value, list):
        if not value: return "()"
        return "(\n" + "".join("\t"*(depth+1)+encode(x, depth+1)+",\n" for x in value) + "\t"*depth+")"
    if isinstance(value, int): return str(value)
    if re.fullmatch(r'[A-Za-z_0-9.]+', value): return value
    return json.dumps(value,ensure_ascii=False)

def relative(p): return p.relative_to(root).as_posix()
def fileref(path, kind, name=None):
    return add("file/"+path, "PBXFileReference", lastKnownFileType=kind,
               name=name or Path(path).name, path=path, sourceTree="SOURCE_ROOT")
def group(name, children):
    return add("group/"+name, "PBXGroup", children=children, name=name, sourceTree="<group>")
def buildfile(target, key, ident):
    return add("build/"+target+"/"+key, "PBXBuildFile", fileRef=ident)
def phase(target, kind, files):
    return add("phase/"+target+"/"+kind, "PBX"+kind+"BuildPhase",
               buildActionMask=2147483647, files=files, runOnlyForDeploymentPostprocessing=0)
def cfglist(target, common, modes):
    ids = [add("config/"+target+"/"+name,"XCBuildConfiguration",buildSettings={**common,**modes.get(name,{})},name=name)
           for name in ("Debug","Release")]
    return add("configs/"+target,"XCConfigurationList",buildConfigurations=ids,
               defaultConfigurationIsVisible=0,defaultConfigurationName="Release")

targets = ("RustifyIOS","RustifyTests","RustifyUITests")
app, unit, ui = targets
products, sourcegroups, sourcephases = {}, {}, {}
for n in targets:
    path = n + (".app" if n == app else ".xctest")
    products[n]=add("product/"+n,"PBXFileReference",
                    explicitFileType="wrapper.application" if n==app else "wrapper.cfbundle",
                    includeInIndex=0,path=path,sourceTree="BUILT_PRODUCTS_DIR")
    fs, bfs=[],[]
    for f in sorted((root/n).rglob("*.swift")):
        rel=relative(f)
        ref=fileref(rel,"sourcecode.swift")
        fs.append(ref)
        bfs.append(buildfile(n,rel,ref))
    sourcegroups[n]=group(n,fs)
    sourcephases[n]=phase(n,"Sources",bfs)
resrefs,resbuild=[],[]
def resource(path,kind):
    ref=fileref(path,kind)
    resrefs.append(ref);resbuild.append(buildfile(app,path,ref))
resource("RustifyIOS/Assets.xcassets","folder.assetcatalog")
resource("Config/PrivacyInfo.xcprivacy","text.xml")
resource("rust-core/LICENSE","text")
resource("Config/AppIcon-NOTICE.txt","text")
localized=defaultdict(dict)
for f in sorted((root/app).rglob("*")):
    if not f.is_file(): continue
    if f.suffix==".xcstrings": resource(relative(f),"text.json.xcstrings")
    if f.suffix not in (".strings",".stringsdict") or f.parent.suffix!=".lproj": continue
    lang=f.parent.stem
    if lang in localized[f.name]: raise ValueError("Duplicate localization table and locale: "+str(f))
    kind="text.plist.strings" if f.suffix==".strings" else "text.plist.stringsdict"
    localized[f.name][lang]=fileref(relative(f),kind,lang)
for name,files in sorted(localized.items()):
    ref=add("variant/"+name,"PBXVariantGroup",children=list(files.values()),name=name,sourceTree="<group>")
    resrefs.append(ref);resbuild.append(buildfile(app,"variant/"+name,ref))
resgroup=group("Resources",resrefs)
xcpath="rust-core/build/RustifyCore.xcframework"
xc=fileref(xcpath,"wrapper.xcframework")
fwgroup=group("Frameworks",[xc])
plist=fileref("Config/Info.plist","text.plist.xml")
licensefiles=[]

cfggroup=group("Configuration",[plist]+licensefiles)
productgroup=group("Products",list(products.values()))
maingroup=group("Root",list(sourcegroups.values())+[resgroup,fwgroup,cfggroup,productgroup])
globalconfig=cfglist("project",{
    "ALWAYS_SEARCH_USER_PATHS":"NO","CLANG_ENABLE_MODULES":"YES","CLANG_ENABLE_OBJC_ARC":"YES",
    "COPY_PHASE_STRIP":"NO","DEAD_CODE_STRIPPING":"YES","ENABLE_USER_SCRIPT_SANDBOXING":"YES",
    "IPHONEOS_DEPLOYMENT_TARGET":"16.0","SDKROOT":"iphoneos","SWIFT_VERSION":"5.0",
    "TARGETED_DEVICE_FAMILY":"1,2"
},{"Debug":{"DEBUG_INFORMATION_FORMAT":"dwarf","ENABLE_TESTABILITY":"YES","GCC_OPTIMIZATION_LEVEL":"0",
            "ONLY_ACTIVE_ARCH":"YES","SWIFT_ACTIVE_COMPILATION_CONDITIONS":"DEBUG $(inherited)","SWIFT_OPTIMIZATION_LEVEL":"-Onone"},
   "Release":{"DEBUG_INFORMATION_FORMAT":"dwarf-with-dsym","SWIFT_COMPILATION_MODE":"wholemodule","SWIFT_OPTIMIZATION_LEVEL":"-O"}})
bundles={app:"com.abambony.RustifyIOS",unit:"com.abambony.RustifyIOS.tests",ui:"com.abambony.RustifyIOS.ui-tests"}
ids=[]
for n in targets:
    isapp=n==app
    bs={"CODE_SIGN_STYLE":"Automatic","GENERATE_INFOPLIST_FILE":"YES","PRODUCT_BUNDLE_IDENTIFIER":bundles[n],
        "PRODUCT_NAME":"$(TARGET_NAME)","SUPPORTED_PLATFORMS":"iphoneos iphonesimulator","SUPPORTS_MACCATALYST":"NO",
        "SWIFT_INCLUDE_PATHS":["$(inherited)","$(SRCROOT)/rust-core/include"],"MARKETING_VERSION":"0.1.0",
        "CURRENT_PROJECT_VERSION":"1","LD_RUNPATH_SEARCH_PATHS":["$(inherited)","@executable_path/Frameworks","@loader_path/Frameworks"]}
    if isapp:
        bs.update({"ASSETCATALOG_COMPILER_APPICON_NAME":"AppIcon","INFOPLIST_FILE":"Config/Info.plist",
                   "INFOPLIST_KEY_UIApplicationSceneManifest_Generation":"YES","INFOPLIST_KEY_UILaunchScreen_Generation":"YES",
                   "OTHER_LDFLAGS":["$(inherited)","-liconv"]})
    else:
        bs["SKIP_INSTALL"]="YES"
        if n==unit:
            bs["BUNDLE_LOADER"]="$(TEST_HOST)"
            bs["TEST_HOST"]="$(BUILT_PRODUCTS_DIR)/RustifyIOS.app/$(BUNDLE_EXECUTABLE_FOLDER_PATH)/RustifyIOS"
        else: bs["TEST_TARGET_NAME"]=app
    cfg=cfglist(n,bs,{})
    phases=[sourcephases[n], phase(n,"Frameworks",[buildfile(n,xcpath,xc)] if isapp else []),
            phase(n,"Resources",resbuild if isapp else [])]
    deps=[]
    if not isapp:
        proxy=add("proxy/"+n,"PBXContainerItemProxy",containerPortal=uid("project"),proxyType=1,
                  remoteGlobalIDString=uid("target/"+app),remoteInfo=app)
        deps.append(add("dep/"+n,"PBXTargetDependency",target=uid("target/"+app),targetProxy=proxy))
    ptype={"RustifyIOS":"application","RustifyTests":"bundle.unit-test","RustifyUITests":"bundle.ui-testing"}[n]
    ids.append(add("target/"+n,"PBXNativeTarget",buildConfigurationList=cfg,buildPhases=phases,buildRules=[],
                   dependencies=deps,name=n,productName=n,productReference=products[n],productType="com.apple.product-type."+ptype))
regions=["en","Base"]+sorted({lang for d in localized.values() for lang in d}-{"en","Base"})
add("project","PBXProject",attributes={"BuildIndependentTargetsInParallel":"YES","LastSwiftUpdateCheck":"1640",
    "LastUpgradeCheck":"1640","TargetAttributes":{uid("target/"+n):({"CreatedOnToolsVersion":"16.4"} if n==app else
    {"CreatedOnToolsVersion":"16.4","TestTargetID":uid("target/"+app)}) for n in targets}},
    buildConfigurationList=globalconfig,compatibilityVersion="Xcode 14.0",developmentRegion="en",hasScannedForEncodings=0,
    knownRegions=regions,mainGroup=maingroup,productRefGroup=productgroup,projectDirPath="",projectRoot="",targets=ids)
# Object format 56 opens on Xcode 14+, but we recommend Xcode 16.4+ for testing and the Swift source.
project="// !$*UTF8*$!\n"+encode({"archiveVersion":1,"classes":{},"objectVersion":56,
          "objects":dict(sorted(objects.items(),key=lambda pair:(pair[1]["isa"],pair[0]))),"rootObject":uid("project")})+"\n"

scheme = ET.Element("Scheme",LastUpgradeVersion="1640",version="1.7")
def addref(parent,n):
    return ET.SubElement(parent,"BuildableReference",BuildableIdentifier="primary",BlueprintIdentifier=uid("target/"+n),
                         BuildableName=n+(".app" if n==app else ".xctest"),BlueprintName=n,
                         ReferencedContainer="container:RustifyIOS.xcodeproj")
ba=ET.SubElement(scheme,"BuildAction",parallelizeBuildables="YES",buildImplicitDependencies="YES")
entries=ET.SubElement(ba,"BuildActionEntries")
for n in targets:
    y="YES" if n==app else "NO"
    addref(ET.SubElement(entries,"BuildActionEntry",buildForTesting="YES",buildForRunning=y,buildForProfiling=y,
                         buildForArchiving=y,buildForAnalyzing=y),n)
ta=ET.SubElement(scheme,"TestAction",buildConfiguration="Debug",selectedDebuggerIdentifier="Xcode.DebuggerFoundation.Debugger.LLDB",
                 selectedLauncherIdentifier="Xcode.DebuggerFoundation.Launcher.LLDB",shouldUseLaunchSchemeArgsEnv="YES")
addref(ET.SubElement(ta,"MacroExpansion"), app)
ts=ET.SubElement(ta,"Testables")
for n in [unit,ui]:
    addref(ET.SubElement(ts,"TestableReference",skipped="NO",parallelizable="NO"),n)
la=ET.SubElement(scheme,"LaunchAction",buildConfiguration="Debug",selectedDebuggerIdentifier="Xcode.DebuggerFoundation.Debugger.LLDB",
    selectedLauncherIdentifier="Xcode.DebuggerFoundation.Launcher.LLDB",launchStyle="0",useCustomWorkingDirectory="NO",
    ignoresPersistentStateOnLaunch="NO",debugDocumentVersioning="YES",allowLocationSimulation="YES")
addref(ET.SubElement(la,"BuildableProductRunnable",runnableDebuggingMode="0"),app)
pa=ET.SubElement(scheme,"ProfileAction",buildConfiguration="Release",shouldUseLaunchSchemeArgsEnv="YES",savedToolIdentifier="",
    useCustomWorkingDirectory="NO",debugDocumentVersioning="YES")
addref(ET.SubElement(pa,"BuildableProductRunnable",runnableDebuggingMode="0"),app)
ET.SubElement(scheme,"AnalyzeAction",buildConfiguration="Debug")
ET.SubElement(scheme,"ArchiveAction",buildConfiguration="Release",revealArchiveInOrganizer="YES")
ET.indent(scheme)
scheme_bytes=b'<?xml version="1.0" encoding="UTF-8"?>\n'+ET.tostring(scheme,encoding="utf-8")+b"\n"
files={project_dir/"project.pbxproj":project.encode(),project_dir/"xcshareddata"/"xcschemes"/"RustifyIOS.xcscheme":scheme_bytes}
p=argparse.ArgumentParser(description=__doc__)
p.add_argument("--check",action="store_true",help="Fail if the checked-in project or scheme is stale.")
args=p.parse_args()
stale=[]
for path,contents in files.items():
    if args.check:
        if not path.exists() or path.read_bytes()!=contents: stale.append(str(path.relative_to(root)))
    else:
        path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(contents)
if stale:
    raise SystemExit("Run python3 ios/scripts/generate-project.py and include these updated files: "+", ".join(stale))
print(f"Rustify project {'verified' if args.check else 'generated'} ({len(objects)} PBX objects).")
