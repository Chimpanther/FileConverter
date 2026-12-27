// Usage: Probe.exe cases.json results.json
// Each case is { id, kind, input (base64 of the document bytes), culture? }.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading;

using FileConverter;
using FileConverter.Services;

internal static class Probe
{
    private static int Main(string[] args)
    {
        string appDirectory = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
        foreach (string culture in new[] { "ar-EG", "cs-CZ", "de-DE", "el-GR", "en", "es-ES", "fa-IR", "fr-FR", "he-IL", "hi-IN", "hu-HU", "id-ID", "it-IT", "ja-JP", "ko-KR", "pl-PL", "pt-BR", "pt-PT", "ru", "ru-RU", "sr-Cyrl", "sr-Latn", "sv-SE", "tr-TR", "ur", "vi-VN", "zh-CN", "zh-TW" })
        {
            Directory.CreateDirectory(Path.Combine(appDirectory, "Languages", culture));
        }

        string work = Path.Combine(Path.GetTempPath(), "fc-settings-probe");
        Directory.CreateDirectory(work);
        string input = Path.Combine(work, "in.xml");
        string output = Path.Combine(work, "out.xml");

        JsonArray cases = JsonNode.Parse(File.ReadAllText(args[0])).AsArray();
        var results = new JsonObject();
        foreach (JsonNode node in cases)
        {
            string id = (string)node["id"];
            File.WriteAllBytes(input, Convert.FromBase64String((string)node["input"]));
            File.Delete(output);
            try
            {
                CultureInfo culture = CultureInfo.GetCultureInfo((string)node["culture"] ?? "en-US");
                Thread.CurrentThread.CurrentCulture = culture;
                Thread.CurrentThread.CurrentUICulture = culture;
                results[id] = Run((string)node["kind"], input, output);
            }
            catch (Exception exception)
            {
                while (exception.InnerException != null) { exception = exception.InnerException; }
                results[id] = new JsonObject { ["ok"] = false, ["error"] = exception.GetType().Name };
            }
        }

        File.WriteAllText(args[1], results.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        Console.WriteLine($"cases={cases.Count}");
        return 0;
    }

    private static JsonObject Written(string output) => new JsonObject
    {
        ["ok"] = true,
        ["output"] = Convert.ToBase64String(File.ReadAllBytes(output)),
    };

    private static JsonObject Run(string kind, string input, string output)
    {
        switch (kind)
        {
            case "settings":
            {
                FileConverter.XmlHelpers.LoadFromFile<Settings>("Settings", input, out Settings settings);
                FileConverterExtension.XmlHelpers.SaveToFile("Settings", output, settings);
                return Written(output);
            }

            case "presets":
            {
                FileConverter.XmlHelpers.LoadFromFile<List<ConversionPreset>>("Presets", input, out List<ConversionPreset> presets);
                FileConverterExtension.XmlHelpers.SaveToFile("Presets", output, presets);
                return Written(output);
            }

            case "registry":
            {
                FileConverter.XmlHelpers.LoadFromFile<FileConverter.Registry>("Registry", input, out FileConverter.Registry registry);
                FileConverterExtension.XmlHelpers.SaveToFile("Registry", output, registry);
                GC.SuppressFinalize(registry);
                return Written(output);
            }

            case "version":
            {
                FileConverter.XmlHelpers.LoadFromFile<UpgradeVersionDescription>("Version", input, out UpgradeVersionDescription description);
                FileConverter.Version v = description.LatestVersion;
                return new JsonObject
                {
                    ["ok"] = true,
                    ["latest"] = new JsonArray(v.Major, v.Minor, v.Patch),
                    ["url"] = description.InstallerURL,
                };
            }

            case "refs":
            {
                FileConverterExtension.XmlHelpers.LoadFromFile("Settings", input, out FileConverterExtension.PresetReference[] refs);
                var list = new JsonArray();
                foreach (var reference in refs)
                {
                    list.Add(new JsonObject
                    {
                        ["name"] = reference.FullName,
                        ["inputs"] = reference.InputTypes == null
                            ? null
                            : new JsonArray(reference.InputTypes.Select(i => (JsonNode)i).ToArray()),
                    });
                }

                return new JsonObject { ["ok"] = true, ["refs"] = list };
            }

            default:
                throw new ArgumentException("unknown kind " + kind);
        }
    }
}
