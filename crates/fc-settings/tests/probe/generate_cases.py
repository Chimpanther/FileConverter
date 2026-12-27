#!/usr/bin/env python3
"""Emit the probe cases (documents fed to the original code) as JSON."""

import base64
import json
import pathlib
import sys

REPO = pathlib.Path(__file__).resolve().parents[4]
DECL = '<?xml version="1.0" encoding="utf-8"?>\n'
XSI = 'http://www.w3.org/2001/XMLSchema-instance'
cases = []


def add(kind, name, document, culture=None):
    if isinstance(document, str):
        document = document.encode("utf-8")
    case = {"id": f"{kind}/{name}", "kind": kind,
            "input": base64.b64encode(document).decode("ascii")}
    if culture:
        case["culture"] = culture
    cases.append(case)


def preset(name="A", output="Mp3", body="<InputTypes>wav</InputTypes>", attrs=""):
    name_attr = "" if name is None else f' Name="{name}"'
    output_attr = "" if output is None else f' OutputType="{output}"'
    return f"<ConversionPreset{name_attr}{output_attr}{attrs}>{body}</ConversionPreset>"


def doc(children, attrs=' SerializationVersion="4"', root="Settings", decl=DECL):
    return f"{decl}<{root}{attrs}>{children}</{root}>"


def with_preset(extra, **kwargs):
    return doc(extra + preset(), **kwargs)


def element(tag, value):
    return with_preset(f"<{tag}>{value}</{tag}>")


# ------------------------------------------------------------------ scalars
for i, value in enumerate(["99", "-3", "NaN", "INF", "-INF", "-0", "0.1", "0.3", "2.9",
                           "2.9000001", "0.00001", "1E1", " 2.5 ", "2,5", "", "+3", ".5",
                           "5.", "nan", "1_0", "0x1", "3.14159274", "0.00012345678"]):
    add("settings", f"duration-{i}", element("DurationBetweenEndOfConversionsAndApplicationExit", value))
for i, value in enumerate(["1", "0", " true ", "TRUE", "", "yes", "\n false\t"]):
    add("settings", f"bool-{i}", element("CheckUpgradeAtStartup", value))
add("settings", "bool-self-closing", with_preset("<CheckUpgradeAtStartup />"))
for i, value in enumerate([" 4 ", "+4", "-5", "2.0", "", "2147483648", "0007", "1 000"]):
    add("settings", f"int-{i}", element("MaximumNumberOfSimultaneousConversions", value))
for i, value in enumerate(["Off", " Off", "cuda", "AMF", "", "1"]):
    add("settings", f"enum-{i}", element("HardwareAccelerationMode", value))
add("settings", "duplicate-scalar", with_preset(
    "<CheckUpgradeAtStartup>false</CheckUpgradeAtStartup><CheckUpgradeAtStartup>junk</CheckUpgradeAtStartup>"))
add("settings", "child-in-string", with_preset("<ApplicationLanguageName><a/></ApplicationLanguageName>"))
add("settings", "child-in-bool", with_preset("<CheckUpgradeAtStartup>true<a/></CheckUpgradeAtStartup>"))
add("settings", "comment-in-bool", with_preset("<CheckUpgradeAtStartup>fal<!--x-->se</CheckUpgradeAtStartup>"))

# ------------------------------------------------------------------ languages
for i, value in enumerate(["fr-FR", "FR-fr", "nb-NO", "xx-ZZ", "not a culture", "en_US", "zh-hans",
                           "sr-latn-rs", " ", "english", "a", "abcdefghijk", "de", "es-419",
                           "zh-CN", "ZH-HANT-tw", "fr-", "-fr", "fr--FR", "12", "iv"]):
    add("settings", f"language-{i}", element("ApplicationLanguageName", value))

add("settings", "language-empty-element", with_preset("<ApplicationLanguageName />"))
add("settings", "language-duplicate", with_preset(
    "<ApplicationLanguageName></ApplicationLanguageName><ApplicationLanguageName>fr-FR</ApplicationLanguageName>"))
for culture in ["fr-FR", "fr-CA", "de-AT", "es-MX", "nb-NO", "pt-BR", "zh-HK", "zh-SG", "zh-TW",
                "zh-CN", "ru-RU", "ru-BY", "sr-Cyrl-RS", "sr-Latn-RS", "en-US", "ja-JP", "ur-PK", "sv-FI"]:
    add("settings", f"detect-{culture}", with_preset(""), culture=culture)

# ------------------------------------------------------------------ structure
add("settings", "empty-pair", doc(""))
add("settings", "empty-self-closing", DECL + '<Settings SerializationVersion="4" />')
add("settings", "default-namespace", with_preset("", attrs=' xmlns="urn:x" SerializationVersion="4"'))
add("settings", "prefixed-element", with_preset(
    '<x:CheckUpgradeAtStartup>false</x:CheckUpgradeAtStartup>', attrs=' xmlns:x="urn:x" SerializationVersion="4"'))
add("settings", "prefixed-attribute", with_preset("", attrs=' xmlns:x="urn:x" x:SerializationVersion="2"'))
add("settings", "undeclared-prefix", with_preset("<x:a/>"))
add("settings", "nil-template", with_preset("") .replace(
    "<InputTypes>wav</InputTypes>",
    f'<InputTypes>wav</InputTypes><OutputFileNameTemplate xmlns:i="{XSI}" i:nil="true" />'))
add("settings", "doctype", DECL + '<!DOCTYPE Settings>' + doc(preset(), decl=""))
add("settings", "processing-instruction", DECL + "<?pi x?>" + doc("<?pi y?>" + preset(), decl=""))
add("settings", "trailing-comment", doc(preset()) + "<!-- end -->\n")
add("settings", "trailing-element", doc(preset()) + "<Settings/>")
add("settings", "trailing-text", doc(preset()) + "junk")
add("settings", "trailing-garbage", doc(preset()) + "<")
add("settings", "unclosed", DECL + "<Settings>" + preset())
add("settings", "mismatched", DECL + "<Settings>" + preset() + "</Setting>")
add("settings", "undefined-entity", doc(preset(name="&nope;")))
add("settings", "duplicate-attribute", doc(preset(attrs=' Name="B"')))
add("settings", "lt-in-attribute", doc(preset(name="<")))
add("settings", "cdata-end-in-text", with_preset("<a>]]></a>"))
add("settings", "bad-element-name", with_preset("<1a/>"))
add("settings", "root-text", with_preset("hello"))
add("settings", "declaration-after-space", " " + with_preset(""))
add("settings", "no-declaration", with_preset("", decl=""))
add("settings", "version-1.0-single-quotes", with_preset("", decl="<?xml version='1.0'?>"))
add("settings", "version-1.1", with_preset("", decl='<?xml version="1.1"?>'))
add("settings", "standalone", with_preset("", decl='<?xml version="1.0" standalone="yes"?>'))
add("settings", "xsi-type-matching", with_preset("", attrs=f' xmlns:i="{XSI}" i:type="Settings" SerializationVersion="4"'))
add("settings", "xsi-type-unknown", with_preset("", attrs=f' xmlns:i="{XSI}" i:type="Nope" SerializationVersion="4"'))

# ------------------------------------------------------------------ text handling
SPECIAL = "a&amp;b&lt;c&gt;d&quot;e&apos;f'g&#9;h&#10;i&#13;j&#x85;k&#x2028;l&#x7F;m\U0001F3B5n&#xFFFD;"
add("settings", "special-attributes", doc(preset(
    name=SPECIAL, body=f'<InputTypes>wav</InputTypes><Settings Key="FFMPEGCustomCommand" Value="{SPECIAL}"/>')))
add("settings", "special-text", doc(preset(
    body=f"<InputTypes>{SPECIAL}</InputTypes><OutputFileNameTemplate>{SPECIAL}</OutputFileNameTemplate>")))
add("settings", "literal-newlines", doc(preset(
    name="a\r\nb\rc\nd\te",
    body="<InputTypes>wav</InputTypes><OutputFileNameTemplate>a\r\nb\rc\nd\te</OutputFileNameTemplate>")))
add("settings", "crlf-document", doc(preset()).replace("\n", "\r\n"))
for i, value in enumerate(["&#32;", "&#10;", " <!--c--> x", "x <!--c--> ", "  <![CDATA[x]]>  ",
                           "<![CDATA[  ]]>", "<![CDATA[a<b]]>c", "&#32; <!--c--> "]):
    add("settings", f"whitespace-{i}", doc(preset(body=f"<OutputFileNameTemplate>{value}</OutputFileNameTemplate>")))
add("settings", "xml-space-preserve", doc(preset(
    body='<OutputFileNameTemplate xml:space="preserve">   </OutputFileNameTemplate>')))
for name, value in {"ref-nul": "&#0;", "ref-soh": "&#1;", "ref-fffe": "&#xFFFE;", "ref-surrogate": "&#xD800;",
                    "literal-soh": "\x01", "literal-fffe": "\uFFFE"}.items():
    add("settings", name, doc(preset(body=f"<OutputFileNameTemplate>{value}</OutputFileNameTemplate>")))

# ------------------------------------------------------------------ encodings
base = doc(preset(name="æ ø å"))
add("settings", "utf8-bom", b"\xef\xbb\xbf" + base.encode("utf-8"))
add("settings", "utf16le-bom", b"\xff\xfe" + base.encode("utf-16-le"))
add("settings", "utf16be-bom", b"\xfe\xff" + base.encode("utf-16-be"))
add("settings", "latin1-declared", base.replace("utf-8", "iso-8859-1").encode("latin-1"))
add("settings", "invalid-utf8", base.encode("utf-8").replace("æ".encode("utf-8"), b"\xff"))

# ------------------------------------------------------------------ presets
add("settings", "setting-no-value", doc(preset(body='<Settings Key="Bogus"/>')))
add("settings", "setting-no-key", doc(preset(body='<Settings Value="1"/>')))
add("settings", "setting-empty-key", doc(preset(body='<Settings Key="" Value="1"/>')))
add("settings", "setting-with-content", doc(preset(
    body='<Settings Key="AudioBitrate" Value="65"><x/>text</Settings>')))
add("settings", "setting-before-attributes-type", doc(preset(
    output="Jpg", body='<Settings Key="ImageQuality" Value="1"/><InputTypes>png</InputTypes>')))
add("settings", "post-action-bad", doc(preset(body="<InputPostConversionAction>delete</InputPostConversionAction>")))
add("settings", "post-action-duplicate", doc(preset(
    body="<InputPostConversionAction>Delete</InputPostConversionAction><InputPostConversionAction>x</InputPostConversionAction>")))
add("settings", "template-duplicate", doc(preset(
    body="<OutputFileNameTemplate>one</OutputFileNameTemplate><OutputFileNameTemplate>two</OutputFileNameTemplate>")))
add("settings", "empty-name", doc(preset(name="")))
add("settings", "slashes-name", doc(preset(name="a//b/")))
add("settings", "output-padded", doc(preset(output="Mp3 ")))
for i, value in enumerate(["TRUE", " 1 ", "0", ""]):
    add("settings", f"default-flag-{i}", doc(preset(attrs=f' IsDefaultSettings="{value}"')))
for i, value in enumerate(["abc", " 2 ", "-1", "", "3.0"]):
    add("settings", f"serialization-version-{i}", doc(
        preset(output="Jpg", body='<InputTypes>png</InputTypes><Settings Key="ImageScale" Value="0,5"/>'),
        attrs=f' SerializationVersion="{value}"'))
add("settings", "nan-scale-kept", with_preset("<DurationBetweenEndOfConversionsAndApplicationExit>NaN</DurationBetweenEndOfConversionsAndApplicationExit>"))
add("settings", "interleaved", doc(
    preset(body="<InputTypes>wav</InputTypes><OutputFileNameTemplate>t</OutputFileNameTemplate><InputTypes>flac</InputTypes>")
    + "<CheckUpgradeAtStartup>false</CheckUpgradeAtStartup>" + preset(name="B")))

# ------------------------------------------------------------------ import / export
for sample in sorted((REPO / "PresetSamples").glob("*.xml")):
    add("presets", f"sample-{sample.stem}", sample.read_bytes())
add("presets", "empty-self-closing", DECL + "<Presets />")
add("presets", "empty-pair", DECL + "<Presets></Presets>")
add("presets", "wrong-root", doc(preset()))
add("presets", "bad-output", doc(preset(output="Doge"), attrs="", root="Presets"))
add("presets", "not-normalised", doc(
    preset(name="Folder/To Pdf", output="Pdf", body="<InputTypes>MP4</InputTypes><InputTypes>Doc</InputTypes><InputTypes>mp3</InputTypes>"),
    attrs="", root="Presets"))
add("presets", "legacy-keys", doc(
    preset(body='<Settings Key="Bitrate" Value="1,5"/><Settings Key="Encoding" Value="Mp3CBR"/>'), attrs="", root="Presets"))
add("presets", "defaults-and-nameless", doc(
    preset(name=None, body="") + preset(name="D", attrs=' IsDefaultSettings="true"'), attrs="", root="Presets"))
add("presets", "other-elements", doc("<x/>text" + preset(), attrs="", root="Presets"))
add("presets", "special", doc(preset(
    name=SPECIAL, body=f"<InputTypes>{SPECIAL}</InputTypes><OutputFileNameTemplate>{SPECIAL}</OutputFileNameTemplate>"),
    attrs="", root="Presets"))


# ------------------------------------------------------------------ registry
def registry(body):
    return f"{DECL}<Registry>{body}</Registry>"


add("registry", "empty", DECL + "<Registry />")
add("registry", "typical", registry(
    '<Entry Key="LastUpdateCheckDate">133000000000000000</Entry><Entry Key="ImportInitialFolder">C:\\Users\\me\\Documents &amp; more</Entry>'))
add("registry", "duplicate", registry('<Entry Key="a">1</Entry><Entry Key="a">2</Entry>'))
add("registry", "no-key", registry('<Entry>1</Entry><Entry Key="b">2</Entry>'))
add("registry", "empty-values", registry('<Entry Key="a"></Entry><Entry Key="b">2</Entry><Entry Key="c" /><Entry Key="d">  </Entry>'))
add("registry", "empty-key", registry('<Entry Key="">1</Entry>'))
add("registry", "special", registry('<Entry Key="&quot;&#9;&lt;">&quot;&apos;&lt;&gt;&amp;&#13;&#10;x\ny</Entry>'))
add("registry", "mixed-content", registry('<Entry Key="a">1<x/>2<!--c-->3</Entry><Other/>'))
add("registry", "cdata", registry('<Entry Key="a"> <![CDATA[<v>]]> </Entry>'))
add("registry", "wrong-root", DECL + "<Nope />")
add("registry", "bad-xml", DECL + "<Registry><Entry")


# ------------------------------------------------------------------ version
def version(body):
    return f"{DECL}<Version>{body}</Version>"


add("version", "repo", (REPO / "version.xml").read_bytes())
add("version", "repo-x86", (REPO / "version (x86).xml").read_bytes())
add("version", "empty", DECL + "<Version />")
add("version", "partial", version('<Latest Major="3"/>'))
add("version", "bad-int", version('<Latest Major="x"/>'))
add("version", "padded-int", version('<Latest Major=" 3 " Minor="+1" Patch="-2"/><URL> u </URL>'))
add("version", "duplicate", version('<Latest Major="3"/><Latest Major="4"/><URL>a</URL><URL>b</URL>'))
add("version", "latest-content", version('<Latest Major="3"><Minor>9</Minor>text</Latest><Extra/>'))
add("version", "empty-url", version('<URL />'))
add("version", "wrong-root", DECL + "<Nope />")

# ------------------------------------------------------------------ Explorer reader
add("refs", "default-file", (REPO / "Application/FileConverter/Settings.default.xml").read_bytes())
add("refs", "no-inputs", doc(preset(body="") + preset(name="B")))
add("refs", "not-normalised", doc(preset(output="Doge", body="<InputTypes>WAV</InputTypes><InputTypes> x </InputTypes><InputTypes/>",
                                         attrs=' IsDefaultSettings="TRUE"')))
add("refs", "bad-scalars", doc("<CheckUpgradeAtStartup>True</CheckUpgradeAtStartup>" + preset(name="F/G/H")))
add("refs", "no-name", doc(preset(name=None)))
add("refs", "empty", doc(""))
add("refs", "self-closing", DECL + "<Settings />")
add("refs", "wrong-root", DECL + "<Nope />")
add("refs", "bad-xml", DECL + "<Settings><oops")
add("refs", "other-elements", doc("<x><ConversionPreset Name='nested'/></x>text" + preset()))

json.dump(cases, sys.stdout, ensure_ascii=True, indent=1)
