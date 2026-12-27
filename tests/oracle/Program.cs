// Oracle runner: reads a JSON list of cases, drives the original code, and
// writes what it observed. Usage: Oracle.exe cases.json golden.json

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading;

using CommunityToolkit.Mvvm.DependencyInjection;

using FileConverter;
using FileConverter.ConversionJobs;
using FileConverter.Services;

using Microsoft.Extensions.DependencyInjection;

internal static partial class Program
{
    private const string EchoVariable = "ORACLE_ECHO_FILE";

    private sealed class FakeSettingsService : ISettingsService
    {
        public Settings Settings { get; set; } = new Settings();
        public event System.ComponentModel.PropertyChangedEventHandler PropertyChanged;
        public bool PostInstallationInitialization() => false;
        public void SaveSettings() { }
        public void RevertSettings() { }
    }

    private static readonly FakeSettingsService SettingsStub = new FakeSettingsService();

    private static string UserData => FileConverterExtension.PathHelpers.GetUserDataFolderPath;
    private static string AppDirectory => Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);

    private static int Main(string[] args)
    {
        string echo = Environment.GetEnvironmentVariable(EchoVariable);
        if (!string.IsNullOrEmpty(echo) && args.Length > 0 && args[0].StartsWith("--", StringComparison.Ordinal))
        {
            var seen = new JsonObject
            {
                ["raw"] = Environment.CommandLine,
                ["args"] = new JsonArray(args.Select(a => (JsonNode)a).ToArray()),
            };
            // Read the list here: the extension deletes it when this process exits.
            int list = Array.IndexOf(args, "--input-files");
            if (list >= 0) { seen["list_bytes"] = Convert.ToBase64String(File.ReadAllBytes(args[list + 1])); }
            File.WriteAllText(echo + ".tmp", seen.ToJsonString());
            File.Move(echo + ".tmp", echo, true);
            return 0;
        }

        Ioc.Default.ConfigureServices(new ServiceCollection()
            .AddSingleton<ISettingsService>(SettingsStub)
            .BuildServiceProvider());

        SimulateInstalledLanguages();

        if (args[0] == "scenarios") { return RecordScenarios(args); }
        if (args[0] == "scenario") { return RunScenario(args); }

        JsonArray cases = JsonNode.Parse(File.ReadAllText(args[0])).AsArray();
        var results = new JsonObject();
        int failures = 0;
        foreach (JsonNode node in cases)
        {
            JsonObject testCase = node.AsObject();
            string id = (string)testCase["id"];
            FileConverter.Diagnostics.Debug.Messages.Clear();
            FileConverter.Diagnostics.Debug.FirstErrorCode = 0;
            CultureInfo culture = CultureInfo.GetCultureInfo((string)testCase["culture"] ?? "en-US");
            Thread.CurrentThread.CurrentCulture = culture;
            Thread.CurrentThread.CurrentUICulture = culture;
            try
            {
                results[id] = Run(testCase);
            }
            catch (Exception exception)
            {
                Exception inner = exception;
                while (inner is TargetInvocationException && inner.InnerException != null) { inner = inner.InnerException; }
                results[id] = new JsonObject { ["exception"] = inner.GetType().Name, ["message"] = inner.Message };
                failures++;
            }
        }

        File.WriteAllText(args[1], results.ToJsonString(new JsonSerializerOptions { WriteIndented = true, Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping }));
        Console.WriteLine($"cases={cases.Count} threw={failures}");
        return 0;
    }

    private static void SimulateInstalledLanguages()
    {
        // The shipped build moves satellite assemblies to Languages/<culture>/.
        foreach (string culture in new[] { "ar-EG", "cs-CZ", "de-DE", "el-GR", "en", "es-ES", "fa-IR", "fr-FR", "he-IL", "hi-IN", "hu-HU", "id-ID", "it-IT", "ja-JP", "ko-KR", "pl-PL", "pt-BR", "pt-PT", "ru", "ru-RU", "sr-Cyrl", "sr-Latn", "sv-SE", "tr-TR", "ur", "vi-VN", "zh-CN", "zh-TW" })
        {
            Directory.CreateDirectory(Path.Combine(AppDirectory, "Languages", culture));
        }
    }

    private static JsonNode Run(JsonObject c)
    {
        switch ((string)c["op"])
        {
            case "locale": return Locale();
            case "classify": return Classify(c);
            case "defaults": return Defaults(c);
            case "template": return Template(c);
            case "path_info": return PathInfo(c);
            case "unique": return Unique(c);
            case "factory": return Factory(c);
            case "ffmpeg": return Ffmpeg(c);
            case "parse": return Parse(c);
            case "load": return Load(c);
            case "post_install": return PostInstall(c);
            case "menu": return Menu(c);
            case "version": return VersionCompare(c);
            case "run": return RunJob(c);
            default: throw new ArgumentException("unknown op " + c["op"]);
        }
    }

    private static string[] Strings(JsonNode node) => node == null ? Array.Empty<string>() : node.AsArray().Select(n => (string)n).ToArray();

    private static JsonArray Array_(IEnumerable<string> values) => new JsonArray(values.Select(v => (JsonNode)v).ToArray());

    private static OutputType Output(JsonNode node) => Enum.Parse<OutputType>((string)node);

    private static JsonNode Locale()
    {
        DateTimeFormatInfo f = CultureInfo.CurrentCulture.DateTimeFormat;
        return new JsonObject
        {
            ["day_names"] = Array_(f.DayNames),
            ["abbreviated_day_names"] = Array_(f.AbbreviatedDayNames),
            ["month_names"] = Array_(f.MonthNames.Take(12)),
            ["abbreviated_month_names"] = Array_(f.AbbreviatedMonthNames.Take(12)),
            ["month_genitive_names"] = Array_(f.MonthGenitiveNames.Take(12)),
            ["abbreviated_month_genitive_names"] = Array_(f.AbbreviatedMonthGenitiveNames.Take(12)),
            ["am"] = f.AMDesignator,
            ["pm"] = f.PMDesignator,
            ["date_separator"] = f.DateSeparator,
            ["time_separator"] = f.TimeSeparator,
            ["short_date"] = f.ShortDatePattern,
            ["long_date"] = f.LongDatePattern,
            ["short_time"] = f.ShortTimePattern,
            ["long_time"] = f.LongTimePattern,
            ["full_date_time"] = f.FullDateTimePattern,
            ["month_day"] = f.MonthDayPattern,
            ["year_month"] = f.YearMonthPattern,
            ["era"] = f.GetEraName(1),
        };
    }

    private static JsonNode Classify(JsonObject c)
    {
        var result = new JsonObject();
        foreach (string extension in Strings(c["extensions"]))
        {
            string category = Helpers.GetExtensionCategory(extension);
            result[extension] = new JsonObject
            {
                ["category"] = category,
                ["office"] = Helpers.GetOfficeApplicationCompatibleWithExtension(extension).ToString(),
                ["outputs"] = Array_(Enum.GetValues<OutputType>()
                    .Where(o => Helpers.IsOutputTypeCompatibleWithCategory(o, category))
                    .Select(o => o.ToString())),
            };
        }

        return new JsonObject
        {
            ["extensions"] = result,
            ["compatible_inputs"] = Array_(Helpers.CompatibleInputExtensions),
        };
    }

    private static JsonArray Settings_(ConversionPreset preset) =>
        new JsonArray(preset.Settings.Keys.Select(k => (JsonNode)new JsonArray(k, preset.Settings[k])).ToArray());

    private static JsonNode Defaults(JsonObject c)
    {
        var result = new JsonObject();
        foreach (OutputType type in Enum.GetValues<OutputType>().Where(t => t != OutputType.None))
        {
            var preset = new ConversionPreset("x", type, Strings(c["inputs"]));
            result[type.ToString()] = new JsonObject
            {
                ["settings"] = Settings_(preset),
                ["inputs"] = Array_(preset.InputTypes),
                ["template"] = preset.OutputFileNameTemplate,
            };
        }

        return result;
    }

    private static JsonNode Template(JsonObject c)
    {
        DateTime before = DateTime.Now;
        string path = PathHelpers.GenerateFilePathFromTemplate(
            (string)c["input"], Output(c["output_type"]), (string)c["template"], (int?)c["index"] ?? 1, (int?)c["count"] ?? 1);
        return new JsonObject
        {
            ["path"] = path,
            ["valid"] = path != null && PathHelpers.IsPathValid(path),
            ["now"] = before.ToString("yyyy-MM-ddTHH:mm:ss", CultureInfo.InvariantCulture),
        };
    }

    private static JsonNode PathInfo(JsonObject c)
    {
        string path = (string)c["path"];
        Environment.SetEnvironmentVariable("ORACLE_CD_DRIVES", (string)c["cd_drives"] ?? "");
        var result = new JsonObject
        {
            ["valid"] = PathHelpers.IsPathValid(path),
            ["drive_letter_valid"] = PathHelpers.IsPathDriveLetterValid(path),
            ["drive_letter"] = PathHelpers.GetPathDriveLetter(path),
            ["on_cd"] = PathHelpers.IsOnCDDrive(path),
            ["file_name"] = PathHelpers.GetFileName(path),
            ["drive"] = PathHelpers.GetDrive(path),
            ["directories"] = Array_(PathHelpers.GetDirectories(path)),
        };
        try { result["cda_track"] = PathHelpers.GetCDATrackNumber(path); }
        catch (FormatException) { result["cda_track"] = null; }
        return result;
    }

    private static string FreshDirectory(string name)
    {
        string root = Path.Combine(Path.GetTempPath(), "oracle", name);
        if (Directory.Exists(root)) { Directory.Delete(root, true); }
        Directory.CreateDirectory(root);
        return root;
    }

    private static JsonNode Unique(JsonObject c)
    {
        string root = FreshDirectory("unique");
        foreach (string file in Strings(c["files"])) { File.WriteAllText(Path.Combine(root, file), "x"); }
        string[] blacklist = Strings(c["blacklist"]).Select(b => Path.Combine(root, b)).ToArray();
        string result = PathHelpers.GenerateUniquePath(Path.Combine(root, (string)c["path"]), blacklist);
        return new JsonObject { ["name"] = result.Substring(root.Length + 1) };
    }

    private static ConversionPreset Preset(JsonObject c)
    {
        var preset = new ConversionPreset("Test preset", Output(c["output_type"]), Strings(c["inputs"]));
        if (c["settings"] is JsonObject settings)
        {
            foreach (KeyValuePair<string, JsonNode> setting in settings)
            {
                preset.SetSettingsValue(setting.Key, (string)setting.Value);
            }
        }

        if (c["template"] != null) { preset.OutputFileNameTemplate = (string)c["template"]; }
        if (c["post_action"] != null) { preset.InputPostConversionAction = Enum.Parse<InputPostConversionAction>((string)c["post_action"]); }
        return preset;
    }

    private static JsonNode Factory(JsonObject c)
    {
        ConversionJob job = ConversionJobFactory.Create(Preset(c), (string)c["input"]);
        return new JsonObject { ["job"] = job.GetType().Name };
    }

    private static object Field(object target, Type type, string name) =>
        type.GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(target);

    private static void SetHardware(JsonObject c)
    {
        SettingsStub.Settings = new Settings
        {
            HardwareAccelerationMode = Enum.Parse<Helpers.HardwareAccelerationMode>((string)c["hwaccel"] ?? "Off"),
        };
    }

    private static JsonNode Ffmpeg(JsonObject c)
    {
        SetHardware(c);
        var job = new ConversionJob_FFMPEG(Preset(c), (string)c["input"]);
        job.PrepareConversion((string)c["output"]);

        var passes = new JsonArray();
        foreach (object pass in (System.Collections.IEnumerable)Field(job, typeof(ConversionJob_FFMPEG), "ffmpegArgumentStringByPass"))
        {
            Type type = pass.GetType();
            string Get(string name) => (string)type.GetField(name).GetValue(pass);
            passes.Add(new JsonObject
            {
                ["name"] = Get("Name"),
                ["args"] = Get("Arguments").Replace(Path.GetTempPath(), "%TEMP%\\"),
                ["delete"] = (Get("FileToDelete") ?? "").Replace(Path.GetTempPath(), "%TEMP%\\"),
            });
        }

        return new JsonObject { ["state"] = job.State.ToString(), ["error"] = job.ErrorMessage, ["passes"] = passes };
    }

    private static JsonNode Parse(JsonObject c)
    {
        SetHardware(c);
        var job = new ConversionJob_FFMPEG(Preset(c), (string)c["input"]);
        job.PrepareConversion((string)c["output"]);
        MethodInfo parse = typeof(ConversionJob_FFMPEG).GetMethod("ParseFFMPEGOutput", BindingFlags.Instance | BindingFlags.NonPublic);

        var steps = new JsonArray();
        foreach (string line in Strings(c["lines"]))
        {
            string threw = null;
            try { parse.Invoke(job, new object[] { line }); }
            catch (TargetInvocationException exception) { threw = exception.InnerException.GetType().Name; }
            steps.Add(new JsonObject
            {
                ["progress"] = job.Progress,
                ["state"] = job.State.ToString(),
                ["error"] = job.ErrorMessage,
                ["threw"] = threw,
            });
        }

        return new JsonObject { ["steps"] = steps };
    }

    private static void ResetUserData()
    {
        foreach (string file in Directory.GetFiles(UserData)) { File.Delete(file); }
        SetInstalledExecutable(Path.Combine(AppDirectory, "FileConverter.exe"));
    }

    // The extension caches the registry "Path" value for the lifetime of its host
    // process, so clear that cache whenever a case changes the value.
    private static void SetInstalledExecutable(string path)
    {
        using (var key = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(@"Software\FileConverter"))
        {
            key.SetValue("Path", path);
            key.DeleteValue("DisplayPresetIcons", false);
        }

        typeof(FileConverterExtension.PathHelpers)
            .GetField("fileConverterPath", BindingFlags.Static | BindingFlags.NonPublic)
            .SetValue(null, null);
    }

    private static string Dump(Settings settings)
    {
        string path = Path.Combine(Path.GetTempPath(), "oracle-dump.xml");
        FileConverter.XmlHelpers.SaveToFile("Settings", path, settings);
        return Convert.ToBase64String(File.ReadAllBytes(path));
    }

    private static string ReadBase64(string path) => File.Exists(path) ? Convert.ToBase64String(File.ReadAllBytes(path)) : null;

    private static JsonNode Load(JsonObject c)
    {
        ResetUserData();
        string user = Path.Combine(UserData, "Settings.user.xml");
        if (c["user_xml"] != null) { File.WriteAllText(user, (string)c["user_xml"]); }
        System.Windows.MessageBox.Response = System.Windows.MessageBoxResult.No;
        System.Windows.MessageBox.Shown.Clear();

        var service = new SettingsService();
        return new JsonObject
        {
            ["loaded"] = service.Settings != null,
            ["dump"] = service.Settings != null ? Dump(service.Settings) : null,
            ["language"] = service.Settings?.ApplicationLanguageName,
            ["user_file_after"] = ReadBase64(user),
            ["prompted"] = System.Windows.MessageBox.Shown.Count > 0,
        };
    }

    private static JsonNode PostInstall(JsonObject c)
    {
        ResetUserData();
        string user = Path.Combine(UserData, "Settings.user.xml");
        if (c["user_xml"] != null) { File.WriteAllText(user, (string)c["user_xml"]); }

        System.Windows.MessageBox.Response = System.Windows.MessageBoxResult.No;
        var service = new SettingsService();
        bool ok = service.PostInstallationInitialization();
        return new JsonObject { ["ok"] = ok, ["user_file_after"] = ReadBase64(user) };
    }

    private static JsonNode MenuTree(System.Windows.Forms.ToolStripItem item, Func<System.Windows.Forms.ToolStripItem, JsonNode> invoke)
    {
        if (item is System.Windows.Forms.ToolStripSeparator) { return new JsonObject { ["separator"] = true }; }
        var menu = (System.Windows.Forms.ToolStripMenuItem)item;
        var result = new JsonObject
        {
            ["text"] = menu.Text.Replace("\u200B", ""),
            ["zero_width"] = menu.Text.Count(ch => ch == '\u200B'),
            ["enabled"] = menu.Enabled,
            ["icon"] = menu.Image != null,
        };
        if (menu.DropDownItems.Count > 0)
        {
            result["children"] = new JsonArray(menu.DropDownItems.Select(child => MenuTree(child, invoke)).ToArray());
        }
        else
        {
            result["invoke"] = invoke(menu);
        }

        return result;
    }

    private static JsonNode Menu(JsonObject c)
    {
        ResetUserData();
        File.WriteAllText(Path.Combine(UserData, "Settings.user.xml"), (string)c["user_xml"]);
        SetInstalledExecutable(Environment.ProcessPath);
        if (c["display_icons"] != null)
        {
            using var key = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(@"Software\FileConverter");
            key.SetValue("DisplayPresetIcons", (string)c["display_icons"]);
        }

        var extension = new FileConverterExtension.FileConverterExtension();
        extension.SelectedItemPaths.AddRange(Strings(c["files"]));
        Type type = extension.GetType();
        bool canShow = (bool)type.GetMethod("CanShowMenu", BindingFlags.Instance | BindingFlags.NonPublic).Invoke(extension, null);
        var result = new JsonObject { ["can_show"] = canShow };
        if (!canShow) { return result; }

        var menu = (System.Windows.Forms.ContextMenuStrip)type.GetMethod("CreateMenu", BindingFlags.Instance | BindingFlags.NonPublic).Invoke(extension, null);
        int launches = (int?)c["invoke"] ?? 0;
        result["items"] = new JsonArray(menu.Items.Select(item => MenuTree(item, leaf =>
        {
            if (launches <= 0 || !leaf.Enabled) { return null; }
            launches--;
            return Launch(leaf);
        })).ToArray());
        return result;
    }

    private static JsonNode Launch(System.Windows.Forms.ToolStripItem leaf)
    {
        string echo = Path.Combine(Path.GetTempPath(), "oracle-echo.json");
        File.Delete(echo);
        Environment.SetEnvironmentVariable(EchoVariable, echo);
        try
        {
            leaf.PerformClick();
            for (int attempt = 0; attempt < 600 && !File.Exists(echo); attempt++) { Thread.Sleep(50); }
            if (!File.Exists(echo)) { return "timeout"; }
            JsonNode seen = JsonNode.Parse(File.ReadAllText(echo));
            string raw = (string)seen["raw"];
            string[] args = Strings(seen["args"]);
            int listIndex = Array.IndexOf(args, "--input-files");
            var result = new JsonObject { ["args"] = Array_(args), ["raw_length"] = raw.Length };
            if (listIndex >= 0)
            {
                string list = args[listIndex + 1];
                result["list_name"] = Path.GetFileName(list);
                result["list_bytes"] = (string)seen["list_bytes"];
                // The next launch must find the name free again.
                for (int attempt = 0; attempt < 600 && File.Exists(list); attempt++) { Thread.Sleep(50); }
                if (File.Exists(list)) { return "list not deleted"; }
                args[listIndex + 1] = "%TEMP%\\" + Path.GetFileName(list);
                result["args"] = Array_(args);
            }

            return result;
        }
        finally
        {
            Environment.SetEnvironmentVariable(EchoVariable, null);
        }
    }

    private static JsonNode VersionCompare(JsonObject c)
    {
        FileConverter.Version Make(JsonNode n) => new FileConverter.Version { Major = (int)n[0], Minor = (int)n[1], Patch = (int)n[2] };
        FileConverter.Version a = Make(c["a"]), b = Make(c["b"]);
        return new JsonObject { ["compare"] = a.CompareTo(b), ["a"] = a.ToString(), ["b"] = b.ToString() };
    }

    private static JsonNode RunJob(JsonObject c)
    {
        SetHardware(c);
        string root = FreshDirectory("run");
        string fixtures = (string)c["fixtures"];
        var created = new DateTime(2001, 2, 3, 4, 5, 6, DateTimeKind.Utc);
        foreach (KeyValuePair<string, JsonNode> file in c["files"].AsObject())
        {
            string target = Path.Combine(root, file.Key);
            Directory.CreateDirectory(Path.GetDirectoryName(target));
            if (file.Value == null) { File.WriteAllText(target, "existing"); }
            else { File.Copy(Path.Combine(fixtures, (string)file.Value), target); }
            File.SetLastWriteTimeUtc(target, created);
        }

        ConversionPreset preset = Preset(c);
        var outputs = new JsonArray();

        // Like ConversionService: every job is prepared before any job runs.
        var jobs = new List<ConversionJob>();
        foreach (string input in Strings(c["run_inputs"]))
        {
            ConversionJob job = ConversionJobFactory.Create(preset, Path.Combine(root, input));
            job.PrepareConversion();
            jobs.Add(job);
        }

        foreach (ConversionJob job in jobs)
        {
            string prepared = job.State.ToString();
            if (job.State == ConversionState.Ready)
            {
                job.StartConversion();
            }

            outputs.Add(new JsonObject
            {
                ["job"] = job.GetType().Name,
                ["prepared"] = prepared,
                ["state"] = job.State.ToString(),
                ["error"] = job.ErrorMessage,
                ["output"] = job.OutputFilePath.Replace(root, "%ROOT%"),
                ["progress"] = job.Progress,
            });
        }

        var files = new JsonObject();
        foreach (string path in Directory.EnumerateFiles(root, "*", SearchOption.AllDirectories).OrderBy(p => p, StringComparer.Ordinal))
        {
            var info = new FileInfo(path);
            files[path.Substring(root.Length + 1)] = new JsonObject
            {
                ["size"] = info.Length,
                ["mtime_copied"] = info.LastWriteTimeUtc == created,
                ["sha256"] = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(path))),
            };
            string keep = (string)c["keep_outputs"];
            if (keep != null)
            {
                string destination = Path.Combine(keep, (string)c["id"], path.Substring(root.Length + 1));
                Directory.CreateDirectory(Path.GetDirectoryName(destination));
                File.Copy(path, destination, true);
            }
        }

        return new JsonObject { ["jobs"] = outputs, ["files"] = files };
    }
}
