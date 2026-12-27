// Minimal stand-ins for UI, shell, CD and Office types so that the original
// sources compile headless. None of these add behaviour of their own beyond what
// the real type does for the calls the original code makes.

using System;
using System.Collections.Generic;

namespace FileConverter
{
    public class Dispatcher
    {
        public void Invoke(Action action) => action();
        public void BeginInvoke(Delegate action) => action.DynamicInvoke();
    }

    public class Application
    {
        public static Application Current { get; } = new Application();
        public Dispatcher Dispatcher { get; } = new Dispatcher();
        public static bool IsInAdmininstratorPrivileges => false;
    }
}

namespace FileConverter.Diagnostics
{
    public static class Debug
    {
        public static readonly List<string> Messages = new List<string>();
        public static int FirstErrorCode { get; set; }

        public static void Log(string message)
        {
            lock (Messages) { Messages.Add(message); }
        }

        public static void LogError(string message) => Log("Error: " + message);

        public static void LogError(int errorCode, string message)
        {
            if (FirstErrorCode == 0) { FirstErrorCode = errorCode; }
            LogError($"{message} (code 0x{errorCode:X})");
        }

        public static void Assert(bool condition) { if (!condition) { LogError("Assertion failed"); } }
        public static void Assert(bool condition, string message) { if (!condition) { LogError(message); } }
    }
}

namespace Ripper
{
    public class CDDrive
    {
        public static char[] GetCDDriveLetters() =>
            (Environment.GetEnvironmentVariable("ORACLE_CD_DRIVES") ?? string.Empty).ToCharArray();
    }
}

namespace FileConverter.ConversionJobs
{
    public class ConversionJob_ExtractCDA : ConversionJob
    {
        public ConversionJob_ExtractCDA(ConversionPreset preset, string input) : base(preset, input) { }
    }

    public class ConversionJob_Word : ConversionJob_Office
    {
        public ConversionJob_Word(ConversionPreset preset, string input) : base(preset, input) { }
        protected override ApplicationName Application => ApplicationName.Word;
        protected override void InitializeOfficeApplicationInstanceIfNecessary() { }
        protected override void ReleaseOfficeApplicationInstanceIfNeeded() { }
    }

    public class ConversionJob_Excel : ConversionJob_Office
    {
        public ConversionJob_Excel(ConversionPreset preset, string input) : base(preset, input) { }
        protected override ApplicationName Application => ApplicationName.Excel;
        protected override void InitializeOfficeApplicationInstanceIfNecessary() { }
        protected override void ReleaseOfficeApplicationInstanceIfNeeded() { }
    }

    public class ConversionJob_PowerPoint : ConversionJob_Office
    {
        public ConversionJob_PowerPoint(ConversionPreset preset, string input) : base(preset, input) { }
        protected override ApplicationName Application => ApplicationName.PowerPoint;
        protected override void InitializeOfficeApplicationInstanceIfNecessary() { }
        protected override void ReleaseOfficeApplicationInstanceIfNeeded() { }
    }
}

namespace SharpShell.Helpers
{
    public class RegAsm
    {
        public string StandardOutput => string.Empty;
        public string StandardError => string.Empty;
        public bool Register64(string path, bool codebase) => false;
        public bool Unregister64(string path) => false;
    }
}

namespace SharpShell.Attributes
{
    public enum AssociationType { AllFiles }

    [AttributeUsage(AttributeTargets.Class)]
    public sealed class COMServerAssociationAttribute : Attribute
    {
        public COMServerAssociationAttribute(AssociationType type) { }
    }
}

namespace SharpShell.SharpContextMenu
{
    public abstract class SharpContextMenu
    {
        public List<string> SelectedItemPaths { get; } = new List<string>();
        protected abstract bool CanShowMenu();
        protected abstract System.Windows.Forms.ContextMenuStrip CreateMenu();
    }
}

namespace System.Drawing
{
    public class Image { }
    public class Bitmap : Image { }

    public class Icon
    {
        public Icon(object source, System.Drawing.Size size) { this.Source = source; }
        public object Source { get; }
        public Bitmap ToBitmap() => new Bitmap();
    }
}

namespace FileConverterExtension.Properties
{
    public static class Resources
    {
        public static object ApplicationIcon => "ApplicationIcon";
        public static object FolderIcon => "FolderIcon";
        public static object PresetIcon => "PresetIcon";
        public static object SettingsIcon => "SettingsIcon";
    }
}

namespace System.Windows.Forms
{
    public static class SystemInformation
    {
        public static System.Drawing.Size SmallIconSize => new System.Drawing.Size(16, 16);
    }

    public class ToolStripItem
    {
        public string Name { get; set; } = string.Empty;
        public string Text { get; set; }
        public bool Enabled { get; set; } = true;
        public System.Drawing.Image Image { get; set; }
        public event EventHandler Click;
        public void PerformClick() => this.Click?.Invoke(this, EventArgs.Empty);
    }

    public class ToolStripSeparator : ToolStripItem { }

    public class ToolStripMenuItem : ToolStripItem
    {
        public ToolStripItemCollection DropDownItems { get; } = new ToolStripItemCollection();
    }

    public class ToolStripItemCollection : List<ToolStripItem>
    {
        // Matches System.Windows.Forms: empty key throws, names compare
        // case-insensitively with the invariant culture.
        public ToolStripItem[] Find(string key, bool searchAllChildren)
        {
            if (string.IsNullOrEmpty(key)) { throw new ArgumentNullException(nameof(key)); }
            return this.FindAll(item => string.Compare(item.Name, key, StringComparison.InvariantCultureIgnoreCase) == 0).ToArray();
        }
    }

    public class ContextMenuStrip
    {
        public ToolStripItemCollection Items { get; } = new ToolStripItemCollection();
    }

    public static class MessageBox
    {
        public static void Show(string message) => FileConverter.Diagnostics.Debug.Log("MessageBox: " + message);
    }

    public static class Clipboard
    {
        public static void SetFileDropList(System.Collections.Specialized.StringCollection files) { }
    }
}

namespace System.Windows
{
    public enum MessageBoxResult { None = 0, OK = 1, Cancel = 2, Yes = 6, No = 7 }
    public enum MessageBoxButton { OK = 0, YesNo = 4 }
    public enum MessageBoxImage { Error = 16, Exclamation = 48 }

    public static class MessageBox
    {
        public static MessageBoxResult Response = MessageBoxResult.No;
        public static readonly List<string> Shown = new List<string>();

        public static MessageBoxResult Show(string message, string caption, MessageBoxButton button, MessageBoxImage icon)
        {
            Shown.Add(message);
            return Response;
        }
    }
}
