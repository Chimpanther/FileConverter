// Times the ORIGINAL conversion code. Usage:
//
//   Bench.exe noop                      start the runtime, do what every run does, exit
//   Bench.exe run spec.json out.json    run one job or one batch, several times
//
// The port's counterpart is tests/bench/port/src/engine.rs; both read the
// same spec and time the same span: from creating the jobs until the last one
// has finished.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using System.Threading;

using CommunityToolkit.Mvvm.DependencyInjection;

using FileConverter;
using FileConverter.ConversionJobs;
using FileConverter.Services;

using Microsoft.Extensions.DependencyInjection;

internal static class Bench
{
    private sealed class FixedSettings : ISettingsService
    {
        public Settings Settings { get; set; } = new Settings();
        public event System.ComponentModel.PropertyChangedEventHandler PropertyChanged { add { } remove { } }
        public bool PostInstallationInitialization() => false;
        public void SaveSettings() { }
        public void RevertSettings() { }
    }

    private static int Main(string[] args)
    {
        var settings = new FixedSettings();
        Ioc.Default.ConfigureServices(new ServiceCollection()
            .AddSingleton<ISettingsService>(settings)
            .BuildServiceProvider());
        if (args[0] == "noop") { return 0; }

        CultureInfo culture = CultureInfo.GetCultureInfo("en-US");
        Thread.CurrentThread.CurrentCulture = culture;
        Thread.CurrentThread.CurrentUICulture = culture;

        JsonObject spec = JsonNode.Parse(File.ReadAllText(args[1])).AsObject();
        bool batch = (string)spec["mode"] == "batch";
        var outputType = Enum.Parse<OutputType>((string)spec["output_type"]);
        string[] sources = spec["inputs"].AsArray().Select(n => (string)n).ToArray();
        int iterations = (int)spec["iterations"];
        settings.Settings.MaximumNumberOfSimultaneousConversions = (int?)spec["concurrency"] ?? 0;

        var runs = new JsonArray();
        for (int iteration = 0; iteration < iterations; iteration++)
        {
            string directory = Path.Combine((string)spec["workdir"], "i" + iteration);
            if (Directory.Exists(directory)) { Directory.Delete(directory, true); }
            Directory.CreateDirectory(directory);
            var inputs = new List<string>();
            foreach (string source in sources)
            {
                string copy = Path.Combine(directory, Path.GetFileName(source));
                File.Copy(source, copy);
                inputs.Add(copy);
            }

            FileConverter.Diagnostics.Debug.Messages.Clear();
            var preset = new ConversionPreset("Bench", outputType, new string[0]);
            var jobs = new List<ConversionJob>();

            var watch = Stopwatch.StartNew();
            if (batch)
            {
                var service = new ConversionService(settings);
                using var done = new ManualResetEventSlim();
                service.ConversionJobsTerminated += (sender, e) => done.Set();
                foreach (string input in inputs)
                {
                    ConversionJob job = ConversionJobFactory.Create(preset, input);
                    jobs.Add(job);
                    service.RegisterConversionJob(job);
                }

                service.ConvertFilesAsync();
                done.Wait();
            }
            else
            {
                ConversionJob job = ConversionJobFactory.Create(preset, inputs[0]);
                jobs.Add(job);
                job.PrepareConversion();
                if (job.State == ConversionState.Ready) { job.StartConversion(); }
            }

            watch.Stop();

            var files = new JsonObject();
            foreach (string path in Directory.GetFiles(directory).OrderBy(p => p, StringComparer.Ordinal))
            {
                if (!inputs.Contains(path)) { files[Path.GetFileName(path)] = new FileInfo(path).Length; }
            }

            runs.Add(new JsonObject
            {
                ["ms"] = watch.Elapsed.TotalMilliseconds,
                ["ok"] = jobs.All(j => j.State == ConversionState.Done),
                ["errors"] = new JsonArray(jobs.Where(j => j.State != ConversionState.Done)
                    .Select(j => (JsonNode)(j.State + ": " + j.ErrorMessage)).ToArray()),
                ["files"] = files,
            });
            Directory.Delete(directory, true);
        }

        File.WriteAllText(args[2], new JsonObject { ["iterations"] = runs }.ToJsonString());
        return 0;
    }
}
