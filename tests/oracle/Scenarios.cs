// Records what the original ConversionService and jobs do with cancellation,
// several jobs at once and colliding file names (see scenarios.py).
//
//   Oracle.exe scenarios <spec.json> <out.json> <disc directory (another drive)>
//
// Every scenario runs in a process of its own, so that one that ends the way an
// unhandled exception would end the application takes nothing else with it, and
// the files are looked at once that process is gone.

using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using System.Threading;

using FileConverter;
using FileConverter.ConversionJobs;
using FileConverter.Services;

internal static partial class Program
{
    private static readonly DateTime InputTime = new DateTime(2001, 2, 3, 4, 5, 6, DateTimeKind.Utc);

    private const int CrashExitCode = 70;

    private static readonly JsonSerializerOptions Readable = new JsonSerializerOptions
    {
        WriteIndented = true,
        TypeInfoResolver = new System.Text.Json.Serialization.Metadata.DefaultJsonTypeInfoResolver(),
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    private sealed class Folders
    {
        public string Root;
        public string Temp;
        public string Disc;

        public string Input(string name) => name.StartsWith("disc/", StringComparison.Ordinal)
            ? Path.Combine(this.Disc, name.Substring(5))
            : Path.Combine(this.Root, name);

        public string Normalise(string text) => text
            .Replace(this.Root, "%ROOT%")
            .Replace(this.Temp + "\\", "%TEMP%\\")
            .Replace(this.Temp, "%TEMP%")
            .Replace(this.Disc, "%DISC%");

        public IEnumerable<(string Name, string Path)> Files() =>
            new[] { (this.Root, string.Empty), (this.Temp, "%TEMP%\\"), (this.Disc, "%DISC%\\") }
                .Where(folder => Directory.Exists(folder.Item1))
                .SelectMany(folder => Directory.EnumerateFiles(folder.Item1, "*", SearchOption.AllDirectories)
                    .Select(path => (folder.Item2 + path.Substring(folder.Item1.Length + 1), path)));

        // Waits until nothing in the folders has changed for a while: failed
        // jobs, and processes left behind, delete and write after the queue has
        // reported that it is finished.
        public void Settle(int quiet)
        {
            string previous = null;
            var unchanged = Stopwatch.StartNew();
            var total = Stopwatch.StartNew();
            while (unchanged.ElapsedMilliseconds < quiet)
            {
                string now;
                try
                {
                    now = string.Join("|", this.Files()
                        .Select(f => f.Name + " " + new FileInfo(f.Path).Length)
                        .OrderBy(s => s, StringComparer.Ordinal));
                }
                catch (IOException)
                {
                    now = null;
                }

                if (now == null || now != previous)
                {
                    previous = now;
                    unchanged.Restart();
                }

                if (total.ElapsedMilliseconds > 90000) { throw new TimeoutException("the folders never settle"); }
                Thread.Sleep(100);
            }
        }
    }

    // FNV-1a: enough to tell files apart, and short to write on both sides.
    private static string Hash(string path)
    {
        ulong hash = 14695981039346656037;
        foreach (byte value in File.ReadAllBytes(path)) { hash = unchecked((hash ^ value) * 1099511628211); }
        return hash.ToString("x16");
    }

    private static string Describe(string path, IReadOnlyDictionary<string, string> inputs)
    {
        byte[] data = File.ReadAllBytes(path);
        string hash = Hash(path);
        foreach (KeyValuePair<string, string> input in inputs)
        {
            if (input.Value == hash) { return "input " + input.Key; }
        }

        if (data.Length == 0) { return "empty"; }
        if (data.Length > 24 && data[1] == 'P' && data[2] == 'N' && data[3] == 'G')
        {
            return $"png {BinaryPrimitives.ReadInt32BigEndian(data.AsSpan(16))}x{BinaryPrimitives.ReadInt32BigEndian(data.AsSpan(20))}";
        }

        if (data.Length > 10 && data[0] == 'G' && data[1] == 'I' && data[2] == 'F')
        {
            return $"gif {BinaryPrimitives.ReadUInt16LittleEndian(data.AsSpan(6))}x{BinaryPrimitives.ReadUInt16LittleEndian(data.AsSpan(8))}";
        }

        // Two ImageMagick builds do not write the same bytes.
        if (data.Length > 30 && System.Text.Encoding.ASCII.GetString(data, 8, 8) == "WEBPVP8 ")
        {
            return $"webp {BinaryPrimitives.ReadUInt16LittleEndian(data.AsSpan(26)) & 0x3fff}x{BinaryPrimitives.ReadUInt16LittleEndian(data.AsSpan(28)) & 0x3fff}";
        }

        return "fnv " + hash;
    }

    private static int RecordScenarios(string[] args)
    {
        string spec = args[1];
        JsonArray cases = JsonNode.Parse(File.ReadAllText(spec)).AsArray();
        var results = new JsonObject();
        foreach (JsonNode node in cases)
        {
            JsonObject scenario = node.AsObject();
            string id = (string)scenario["id"];
            if (args.Length > 4 && !id.Contains(args[4])) { continue; }

            var outcomes = new JsonArray();
            for (int run = 0; run < (int)scenario["repeat"]; run++)
            {
                Console.WriteLine($"{id} #{run + 1}");
                outcomes.Add(RecordScenario(spec, scenario, Path.GetFullPath(args[3])));
            }

            results[id] = outcomes;
        }

        File.WriteAllText(args[2], results.ToJsonString(Readable));
        return 0;
    }

    private static JsonNode RecordScenario(string spec, JsonObject scenario, string discBase)
    {
        string id = (string)scenario["id"];
        string name = id.Replace('/', '-');
        string work = Path.Combine(Path.GetTempPath(), "scenarios", name);
        var folders = new Folders
        {
            Root = Path.Combine(work, "root"),
            Temp = Path.Combine(work, "temp"),
            Disc = Path.Combine(discBase, name),
        };
        foreach (string folder in new[] { work, folders.Disc })
        {
            if (Directory.Exists(folder)) { Directory.Delete(folder, true); }
        }

        Directory.CreateDirectory(folders.Root);
        Directory.CreateDirectory(folders.Temp);
        Directory.CreateDirectory(folders.Disc);

        string report = Path.Combine(work, "report.json");
        var start = new ProcessStartInfo(Path.Combine(AppDirectory, "Oracle.exe")) { UseShellExecute = false };
        foreach (string argument in new[] { "scenario", spec, id, folders.Root, folders.Temp, folders.Disc, report })
        {
            start.ArgumentList.Add(argument);
        }

        // Path.GetTempPath() of the jobs, and the pretend CD drive.
        start.Environment["TMP"] = folders.Temp;
        start.Environment["TEMP"] = folders.Temp;
        start.Environment["ORACLE_CD_DRIVES"] = folders.Disc.Substring(0, 1).ToUpperInvariant();
        IntPtr job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
        using (Process child = Process.Start(start))
        {
            if (!AssignProcessToJobObject(job, child.Handle)) { throw new Exception($"{id}: no job object"); }

            if (!child.WaitForExit(120000))
            {
                child.Kill();
                throw new TimeoutException(id);
            }

            if (child.ExitCode != 0 && child.ExitCode != CrashExitCode) { throw new Exception($"{id}: exit code {child.ExitCode}"); }
        }

        // A process that died may have left others running.
        folders.Settle(File.ReadAllText(report).Contains("\"crashed\"") ? 3000 : 300);

        JsonObject outcome = JsonNode.Parse(File.ReadAllText(report)).AsObject();
        JsonObject inputs = outcome["inputs"].AsObject();
        var hashes = inputs.ToDictionary(p => p.Key, p => (string)p.Value["hash"]);
        var times = inputs.ToDictionary(p => DateTime.Parse((string)p.Value["mtime"]).ToUniversalTime(), p => p.Key);
        outcome.Remove("inputs");

        var files = new JsonObject();
        foreach ((string Name, string Path) file in folders.Files().OrderBy(f => f.Name, StringComparer.Ordinal))
        {
            DateTime written = File.GetLastWriteTimeUtc(file.Path);
            files[file.Name] = new JsonObject
            {
                ["content"] = Describe(file.Path, hashes),
                // Whose write time the file carries, if an input's.
                ["mtime_of"] = times.TryGetValue(written, out string source) ? source : null,
            };
        }

        // What a process that died leaves behind depends on the processes it
        // leaves behind: recorded apart, and not part of the outcome.
        if (outcome["crashed"] != null)
        {
            Console.WriteLine($"  files after the crash: {files.ToJsonString()}");
        }
        else
        {
            outcome["files"] = files;
        }

        // Stops what the scenario left running, and nothing else.
        TerminateJobObject(job, 0);
        CloseHandle(job);
        Thread.Sleep(200);
        Directory.Delete(work, true);
        Directory.Delete(folders.Disc, true);
        return outcome;
    }

    // A job object holds a scenario's process and whatever it starts. The one
    // that ends as the application would crash leaves its FFmpeg waiting for
    // ever on a pipe nobody reads.
    [DllImport("kernel32.dll")]
    private static extern IntPtr CreateJobObjectW(IntPtr attributes, IntPtr name);

    [DllImport("kernel32.dll")]
    private static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);

    [DllImport("kernel32.dll")]
    private static extern bool TerminateJobObject(IntPtr job, uint exitCode);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);

    private static int RunScenario(string[] args)
    {
        JsonObject scenario = JsonNode.Parse(File.ReadAllText(args[1])).AsArray()
            .Select(n => n.AsObject())
            .Single(n => (string)n["id"] == args[2]);
        var folders = new Folders { Root = args[3], Temp = args[4], Disc = args[5] };
        string report = args[6];

        var inputs = new JsonObject();
        int index = 0;
        foreach (KeyValuePair<string, JsonNode> file in scenario["files"].AsObject())
        {
            string target = folders.Input(file.Key);
            CreateInput(file.Value, target, args[1]);
            DateTime time = InputTime.AddHours(index++);
            File.SetLastWriteTimeUtc(target, time);
            inputs[file.Key] = new JsonObject { ["hash"] = Hash(target), ["mtime"] = time.ToString("o") };
        }

        SettingsStub.Settings.MaximumNumberOfSimultaneousConversions = (int)scenario["concurrency"];
        SettingsStub.Settings.CopyFilesInClipboardAfterConversion = true;

        // Preset(c) takes the preset's input types from "inputs"; none here.
        ConversionPreset preset = Preset(scenario);
        var service = new ConversionService(SettingsStub);
        var events = new List<string>();
        var jobs = new List<ConversionJob>();
        foreach (string input in Strings(scenario["order"]))
        {
            ConversionJob job = ConversionJobFactory.Create(preset, folders.Input(input));
            int number = jobs.Count;
            job.PropertyChanged += (sender, e) =>
            {
                if (e.PropertyName != "State") { return; }

                string verb = job.State switch
                {
                    ConversionState.InProgress => "start",
                    ConversionState.Done => "done",
                    ConversionState.Failed => "failed",
                    _ => null,
                };
                if (verb == null) { return; }

                lock (events) { events.Add($"{verb} {number}"); }
            };
            jobs.Add(job);
            service.RegisterConversionJob(job);
        }

        bool? allSucceeded = null;
        using var finished = new ManualResetEventSlim();
        service.ConversionJobsTerminated += (sender, e) =>
        {
            allSucceeded = e.AllConversionsSucceed;
            finished.Set();
        };

        var cancels = new JsonArray();
        var pending = scenario["cancel"].AsArray().Select(n => n.AsObject()).ToList();
        var deadline = Stopwatch.StartNew();
        service.ConvertFilesAsync();
        while (!finished.Wait(1) || pending.Count > 0)
        {
            foreach (JsonObject request in pending.ToList())
            {
                ConversionJob job = jobs[(int)request["job"]];
                if (!Reached((string)request["when"], job, jobs)) { continue; }

                pending.Remove(request);
                // The button is shown for running jobs only; this is what it
                // does, and what a call on any other job would do.
                bool could = job.CancelCommand.CanExecute(null);
                var seen = new JsonObject { ["job"] = (int)request["job"], ["button"] = could };
                cancels.Add(seen);
                try
                {
                    job.CancelCommand.Execute(null);
                }
                catch (Exception exception)
                {
                    // Raised on the thread of the user interface, which has no
                    // handler: the application ends here.
                    seen["threw"] = exception.GetType().Name;
                    var crash = new JsonObject
                    {
                        ["inputs"] = inputs,
                        ["crashed"] = exception.GetType().Name,
                        ["cancel"] = cancels,
                        ["state_at_crash"] = job.State.ToString(),
                        ["error_at_crash"] = job.ErrorMessage,
                    };
                    File.WriteAllText(report, crash.ToJsonString(Readable));
                    Environment.Exit(CrashExitCode);
                }

                seen["state_after"] = job.State.ToString();
            }

            if (deadline.ElapsedMilliseconds > 60000) { throw new TimeoutException("the scenario does not end"); }
            if (finished.IsSet && pending.Count > 0) { throw new Exception("never reached the point to cancel"); }
        }

        folders.Settle(1500);

        var results = new JsonArray();
        foreach (ConversionJob job in jobs)
        {
            results.Add(new JsonObject
            {
                ["job"] = job.GetType().Name,
                ["state"] = job.State.ToString(),
                ["status"] = job.UserState,
                ["error"] = NormaliseError(folders, job.ErrorMessage),
                ["output"] = folders.Normalise(job.OutputFilePath),
            });
        }

        var clipboard = new JsonArray();
        var log = new List<string>();
        lock (FileConverter.Diagnostics.Debug.Messages) { log.AddRange(FileConverter.Diagnostics.Debug.Messages); }
        int header = log.IndexOf("Output files copied to the clipboard:");
        for (int line = header + 1; header >= 0 && line < log.Count && log[line].StartsWith("  ", StringComparison.Ordinal); line++)
        {
            clipboard.Add(folders.Normalise(log[line].Substring(2)));
        }

        var outcome = new JsonObject
        {
            ["inputs"] = inputs,
            ["jobs"] = results,
            ["events"] = Array_(events),
            ["cancel"] = cancels,
            ["all_succeeded"] = allSucceeded,
            ["clipboard"] = clipboard,
            // A job that failed could not delete an output, as another process
            // still had it open.
            ["delete_refused"] = log.Any(line => line.StartsWith("Can't delete file", StringComparison.Ordinal)),
        };
        // The default limit depends on the machine.
        if ((int)scenario["concurrency"] <= 0) { outcome["processors"] = Environment.ProcessorCount; }

        File.WriteAllText(report, outcome.ToJsonString(Readable));
        return 0;
    }

    private static string NormaliseError(Folders folders, string error) =>
        Regex.Replace(folders.Normalise(error), " @ [0-9a-fA-F]{8,16}\\]", " @ X]");

    private static void CreateInput(JsonNode recipe, string target, string spec)
    {
        if (recipe is JsonValue)
        {
            string fixture = ((string)recipe).Substring("fixture:".Length);
            File.Copy(Path.Combine(Path.GetDirectoryName(spec), "fixtures", fixture), target);
            return;
        }

        var start = new ProcessStartInfo(Path.Combine(AppDirectory, "ffmpeg.exe")) { UseShellExecute = false };
        start.ArgumentList.Add("-loglevel");
        start.ArgumentList.Add("error");
        foreach (string argument in Strings(recipe)) { start.ArgumentList.Add(argument); }
        start.ArgumentList.Add(target);
        using Process ffmpeg = Process.Start(start);
        ffmpeg.WaitForExit();
        if (ffmpeg.ExitCode != 0) { throw new Exception("can't make " + target); }
    }

    // When to cancel: a point of the conversion, never a time.
    private static bool Reached(string when, ConversionJob job, List<ConversionJob> jobs)
    {
        if (when == "queued")
        {
            return job.State == ConversionState.Ready &&
                   jobs.Any(other => other.State == ConversionState.InProgress && other.Progress > 0f);
        }

        if (job.State != ConversionState.InProgress) { return false; }

        switch (when)
        {
            case "converting":
                return job.Progress > 0f && File.Exists(job.OutputFilePath);
            case "second-page":
                string output = job.OutputFilePath;
                string second = " (2)" + Path.GetExtension(output);
                return output.EndsWith(second, StringComparison.Ordinal) &&
                       File.Exists(output.Substring(0, output.Length - second.Length) + Path.GetExtension(output));
            case "reading-image":
                return job.UserState == FileConverter.Properties.Resources.ConversionStateReadIntputImage &&
                       job.Progress > 0f;
            case "indexing":
                return job.UserState == "Indexing colors";
            default:
                throw new ArgumentException("unknown point " + when);
        }
    }
}
