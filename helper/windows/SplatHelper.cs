// Splat Helper for Windows: installs itself for one person without asking for administrator rights, runs helper.py, shows
// how the splats are going, and takes everything away again. Built with the compiler that every Windows has (build.cmd),
// so this keeps to C# 5.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Microsoft.Win32;

[assembly: AssemblyTitle("Splat Helper")]
[assembly: AssemblyProduct("Splat Helper")]
[assembly: AssemblyVersion(About.Version + ".0.0")]

static class Program
{
    const string Key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\SplatHelper";
    public const string Name = "Splat Helper";
    public static readonly string Me = Assembly.GetExecutingAssembly().Location;
    static Mutex only;

    [STAThread]
    static int Main(string[] words)
    {
        var app = new Application { ShutdownMode = ShutdownMode.OnMainWindowClose };
        app.DispatcherUnhandledException += (s, e) => { MessageBox.Show("Something went wrong: " + e.Exception.GetBaseException().Message, Name, MessageBoxButton.OK, MessageBoxImage.Error); e.Handled = true; };
        if (words.Length == 2 && words[0] == "--remove") return Remove(words[1]);
        bool first;
        only = new Mutex(true, "simpleGS Splat Helper", out first);
        if (!first)
        {
            if (words.Contains("--uninstall")) { MessageBox.Show("Splat Helper is open. Close it, then remove it again.", Name, MessageBoxButton.OK, MessageBoxImage.Information); return 1; }
            IntPtr w = FindWindow(null, Name);
            if (w != IntPtr.Zero) { ShowWindow(w, 9); SetForegroundWindow(w); }
            return 0;
        }
        if (words.Contains("--uninstall")) { if (AskToRemove()) StartRemoving(); return 0; }
        string here = Path.GetDirectoryName(Me);
        bool ready = Same(here, Place()) && File.Exists(Path.Combine(here, @"files\ready"));
        try { app.Run(ready ? (Window)new MainWindow(here) : new SetupWindow()); return 0; }
        catch (Exception e) { MessageBox.Show("Splat Helper couldn't open: " + e.GetBaseException().Message, Name, MessageBoxButton.OK, MessageBoxImage.Error); return 1; }
    }

    /// Where it is installed, or nothing.
    public static string Place()
    {
        using (var k = Registry.CurrentUser.OpenSubKey(Key)) return k == null ? null : k.GetValue("InstallLocation") as string;
    }
    public static bool Same(string a, string b)
    {
        return a != null && b != null && string.Equals(Path.GetFullPath(a).TrimEnd('\\'), Path.GetFullPath(b).TrimEnd('\\'), StringComparison.OrdinalIgnoreCase);
    }
    static string Shortcut { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), Name + ".lnk"); } }

    /// Puts it in Windows' own list of apps, so that it can always be removed there.
    public static void Register(string folder)
    {
        string exe = Path.Combine(folder, Name + ".exe");
        using (var k = Registry.CurrentUser.CreateSubKey(Key))
        {
            k.SetValue("DisplayName", Name); k.SetValue("DisplayVersion", About.Version); k.SetValue("DisplayIcon", exe); k.SetValue("Publisher", "simpleGS");
            k.SetValue("InstallLocation", folder); k.SetValue("UninstallString", "\"" + exe + "\" --uninstall"); k.SetValue("URLInfoAbout", About.Page);
            k.SetValue("NoModify", 1); k.SetValue("NoRepair", 1);
        }
    }
    public static void InStartMenu(string folder)
    {
        var link = (IShellLink)new ShellLink();
        link.SetPath(Path.Combine(folder, Name + ".exe")); link.SetWorkingDirectory(folder); link.SetDescription("Makes splats on this computer for Splat Viewer");
        ((IPersistFile)link).Save(Shortcut, true);
    }

    public static bool AskToRemove()
    {
        return MessageBox.Show("Remove Splat Helper from this computer?\n\nThis deletes the tools it downloaded and any splat that hasn't been collected yet. Splats in Splat Viewer are kept.", Name, MessageBoxButton.OKCancel, MessageBoxImage.Question) == MessageBoxResult.OK;
    }
    /// A program can't delete itself, so a copy in the temporary folder does.
    public static void StartRemoving()
    {
        string copy = Path.Combine(Path.GetTempPath(), "Remove Splat Helper.exe"), folder = Place();
        if (folder == null) return;
        File.Copy(Me, copy, true);
        Process.Start(new ProcessStartInfo(copy, "--remove \"" + folder.TrimEnd('\\') + "\"") { UseShellExecute = false, WorkingDirectory = Path.GetTempPath() });
    }
    static int Remove(string folder)
    {
        // only the folder that was installed to, and in it only what was put there
        if (!Same(folder, Place()) || Path.GetFileName(folder.TrimEnd('\\')) != Name) return 1;
        string files = Path.Combine(folder, "files"), exe = Path.Combine(folder, Name + ".exe");
        for (int n = 0; n < 40 && (Directory.Exists(files) || File.Exists(exe)); n++)
        {
            try { if (Directory.Exists(files)) Directory.Delete(files, true); if (File.Exists(exe)) File.Delete(exe); }
            catch (IOException) { Thread.Sleep(500); }
            catch (UnauthorizedAccessException) { Unlock(files); Thread.Sleep(500); }
        }
        if (Directory.Exists(files) || File.Exists(exe)) { MessageBox.Show("Some files are still in use. Restart the computer, then remove Splat Helper again.", Name, MessageBoxButton.OK, MessageBoxImage.Warning); return 1; }
        if (Directory.Exists(folder) && !Directory.EnumerateFileSystemEntries(folder).Any()) try { Directory.Delete(folder); } catch (IOException) { }
        if (File.Exists(Shortcut)) File.Delete(Shortcut);
        Registry.CurrentUser.DeleteSubKeyTree(Key, false);
        MessageBox.Show("Splat Helper was removed.", Name, MessageBoxButton.OK, MessageBoxImage.Information);
        return 0;
    }
    static void Unlock(string folder)
    {
        if (!Directory.Exists(folder)) return;
        foreach (string f in Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories)) try { if ((File.GetAttributes(f) & FileAttributes.ReadOnly) != 0) File.SetAttributes(f, FileAttributes.Normal); } catch (Exception) { }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string title);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr w);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr w, int how);
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class ShellLink { }
    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
    interface IShellLink
    {
        void GetPath(IntPtr a, int b, IntPtr c, int d); void GetIDList(out IntPtr a); void SetIDList(IntPtr a); void GetDescription(IntPtr a, int b);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string a); void GetWorkingDirectory(IntPtr a, int b); void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string a);
        void GetArguments(IntPtr a, int b); void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a); void GetHotkey(out short a); void SetHotkey(short a); void GetShowCmd(out int a); void SetShowCmd(int a);
        void GetIconLocation(IntPtr a, int b, out int c); void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string a, int b); void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string a, int b);
        void Resolve(IntPtr a, int b); void SetPath([MarshalAs(UnmanagedType.LPWStr)] string a);
    }
    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("0000010b-0000-0000-C000-000000000046")]
    interface IPersistFile
    {
        void GetClassID(out Guid a); [PreserveSig] int IsDirty(); void Load([MarshalAs(UnmanagedType.LPWStr)] string a, uint b);
        void Save([MarshalAs(UnmanagedType.LPWStr)] string a, [MarshalAs(UnmanagedType.Bool)] bool b); void SaveCompleted([MarshalAs(UnmanagedType.LPWStr)] string a); void GetCurFile(out IntPtr a);
    }
}

/// A window in the colours that Windows is set to, with what is in one of the .xaml files.
class Styled : Window
{
    protected readonly bool Light;
    protected FrameworkElement Page;
    protected Styled(string page)
    {
        using (var k = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")) Light = k != null && Equals(k.GetValue("AppsUseLightTheme"), 1);
        Resources = (ResourceDictionary)Read("look");
        foreach (string n in new[] { "Back", "Card", "Line", "Text", "Soft", "Button", "Over", "Track", "Accent", "On" }) Resources[n] = Resources[n + (Light ? "Light" : "Dark")];
        Title = Program.Name; FontFamily = new FontFamily("Segoe UI Variable Text, Segoe UI"); FontSize = 14; UseLayoutRounding = true;
        TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);
        SetResourceReference(BackgroundProperty, "Back"); SetResourceReference(ForegroundProperty, "Text");
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        Page = (FrameworkElement)Read(page); Content = Page;
        SourceInitialized += (o, e) => { int dark = Light ? 0 : 1; DwmSetWindowAttribute(new WindowInteropHelper(this).Handle, 20, ref dark, 4); };
    }
    public static object Read(string name) { using (var s = Assembly.GetExecutingAssembly().GetManifestResourceStream(name + ".xaml")) return XamlReader.Load(s); }
    protected T Get<T>(string name) where T : class { return LogicalTreeHelper.FindLogicalNode(Page, name) as T; }
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr w, int what, ref int value, int size);
}

/// The first time: where to put it, and how installing is going.
class SetupWindow : Styled
{
    readonly TextBlock place, say, more, trouble, note; readonly Button change, go, stop; readonly ProgressBar bar; readonly StackPanel progress;
    string folder; Process running; bool stopped; double most;

    public SetupWindow() : base("setup")
    {
        Width = 560; Height = 560; ResizeMode = ResizeMode.CanMinimize;
        place = Get<TextBlock>("Place"); say = Get<TextBlock>("Say"); more = Get<TextBlock>("More"); trouble = Get<TextBlock>("Trouble"); note = Get<TextBlock>("Note");
        change = Get<Button>("Change"); go = Get<Button>("Go"); stop = Get<Button>("Stop"); bar = Get<ProgressBar>("Bar"); progress = Get<StackPanel>("Progress");
        Get<Image>("Icon").Source = Pictures.Icon();
        folder = Program.Place() ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Programs\" + Program.Name);
        if (File.Exists(Path.Combine(folder, @"files\ready"))) go.Content = "Update";
        Show(folder);
        change.Click += (o, e) => Choose();
        go.Click += (o, e) => Install();
        stop.Click += (o, e) => { stopped = true; Kill(); };
        Closing += (o, e) =>
        {
            if (running == null) return;
            if (MessageBox.Show("Splat Helper isn't installed yet. Stop installing it?", Title, MessageBoxButton.YesNo, MessageBoxImage.Question) == MessageBoxResult.Yes) { stopped = true; Kill(); } else e.Cancel = true;
        };
    }
    void Show(string f)
    {
        folder = f; place.Text = f;
        try { note.Text = string.Format("{0:0} GB free on this disk. It needs 15 GB with an NVIDIA card, 3 GB without.", new DriveInfo(Path.GetPathRoot(f)).AvailableFreeSpace / 1e9); } catch (Exception) { note.Text = ""; }
    }
    void Choose()
    {
        using (var d = new System.Windows.Forms.FolderBrowserDialog { Description = "Choose where to install Splat Helper. It makes its own folder there." })
            if (d.ShowDialog() == System.Windows.Forms.DialogResult.OK) Show(Path.GetFileName(d.SelectedPath) == Program.Name ? d.SelectedPath : Path.Combine(d.SelectedPath, Program.Name));
    }
    void Kill()
    {
        var p = running;
        if (p != null && !p.HasExited) Process.Start(new ProcessStartInfo("taskkill", "/F /T /PID " + p.Id) { CreateNoWindow = true, UseShellExecute = false }).WaitForExit();
    }
    async void Install()
    {
        stopped = false; trouble.Visibility = Visibility.Collapsed; progress.Visibility = Visibility.Visible; go.Visibility = Visibility.Collapsed; change.IsEnabled = false;
        bar.Value = 0; say.Text = "Copying"; more.Text = ""; most = 0.05;
        string at = folder, wrong = null;
        try { wrong = await Task.Run(() => Put(at)); } catch (Exception e) { wrong = e.Message; }
        running = null;
        if (wrong == null && !stopped)
        {
            Program.InStartMenu(at);
            // the installed one takes over; it waits for nobody else to be open
            Process.Start(new ProcessStartInfo("cmd.exe", "/c timeout /t 1 /nobreak >nul & start \"\" \"" + Path.Combine(at, Program.Name + ".exe") + "\"") { CreateNoWindow = true, UseShellExecute = false });
            Close(); return;
        }
        progress.Visibility = Visibility.Collapsed; go.Visibility = Visibility.Visible; go.Content = "Try Again"; change.IsEnabled = true;
        trouble.Text = stopped ? "Stopped. It goes on from here when you try again." : wrong; trouble.Visibility = Visibility.Visible;
    }
    /// Copies the program and its scripts, then lets setup.ps1 fetch the tools. Gives back what went wrong.
    string Put(string at)
    {
        string files = Path.Combine(at, "files"), exe = Path.Combine(at, Program.Name + ".exe");
        Directory.CreateDirectory(files);
        if (!Program.Same(Path.GetDirectoryName(Program.Me), at)) File.Copy(Program.Me, exe, true);
        using (var s = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip"))
        using (var z = new ZipArchive(s))
            foreach (var e in z.Entries)
            {
                string to = Path.Combine(files, e.FullName.Replace('/', '\\'));
                Directory.CreateDirectory(Path.GetDirectoryName(to)); e.ExtractToFile(to, true);
            }
        Program.Register(at);
        string wrong = null; var disk = new DriveInfo(Path.GetPathRoot(at)); long before = disk.AvailableFreeSpace;
        using (var log = new StreamWriter(Path.Combine(files, "setup.txt"), false, new UTF8Encoding(false)))
        {
            var p = new Process { StartInfo = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"), "-NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"" + Path.Combine(files, "setup.ps1") + "\"") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = files } };
            DataReceivedEventHandler hear = (o, e) =>
            {
                if (e.Data == null) return;
                lock (log) { log.WriteLine(e.Data); log.Flush(); }
                double part; int gap = e.Data.IndexOf(' ');
                if (e.Data.StartsWith("@") && gap > 0 && double.TryParse(e.Data.Substring(1, gap - 1), NumberStyles.Float, CultureInfo.InvariantCulture, out part)) Dispatcher.BeginInvoke((Action)(() => { bar.Value = part; say.Text = e.Data.Substring(gap + 1); }));
                else if (e.Data.StartsWith("! ")) wrong = e.Data.Substring(2);
            };
            p.OutputDataReceived += hear; p.ErrorDataReceived += hear;
            p.Start(); running = p; p.BeginOutputReadLine(); p.BeginErrorReadLine();
            // The downloads are big, so what they take up shows that they are still coming. Looking into the folder itself would get in their way.
            while (!p.WaitForExit(2000)) { double gb = (before - disk.AvailableFreeSpace) / 1e9; Dispatcher.BeginInvoke((Action)(() => { if (gb > most) { most = gb; more.Text = gb.ToString("0.0") + " GB so far"; } })); }
            p.WaitForExit();
            if (p.ExitCode == 0) return null;
        }
        return wrong ?? "Installing stopped. What happened is in " + Path.Combine(files, "setup.txt");
    }
}

/// How to reach this computer, what it is making, and what it has made.
class MainWindow : Styled
{
    readonly string here; readonly Dictionary<string, Row> rows = new Dictionary<string, Row>();
    readonly StackPanel now, past; readonly TextBlock address, code, runs, empty, trouble; readonly FrameworkElement collected; readonly JavaScriptSerializer json = new JavaScriptSerializer();
    Process helper; string working; bool ending; string pastSeen;

    public MainWindow(string folder) : base("main")
    {
        here = folder; Width = 600; Height = 720; MinWidth = 480; MinHeight = 420; json.MaxJsonLength = 1 << 26;
        now = Get<StackPanel>("Now"); past = Get<StackPanel>("Past"); address = Get<TextBlock>("Address"); code = Get<TextBlock>("Code"); runs = Get<TextBlock>("Runs"); empty = Get<TextBlock>("Empty"); trouble = Get<TextBlock>("Trouble"); collected = Get<FrameworkElement>("Collected");
        Get<Button>("CopyAddress").Click += (o, e) => Copy(address.Text); Get<Button>("CopyCode").Click += (o, e) => Copy(code.Text);
        Get<Button>("NewCode").Click += (o, e) => { if (MessageBox.Show("Make a new code? Macs that were connected with the old one have to connect again.", Title, MessageBoxButton.OKCancel, MessageBoxImage.Question) == MessageBoxResult.OK) Ask(new Dictionary<string, object> { { "new code", true } }); };
        Get<Button>("Clear").Click += (o, e) => Ask(new Dictionary<string, object> { { "clear", true } });
        Get<Button>("Remove").Click += (o, e) => { if (Program.AskToRemove()) { Stop(); Program.StartRemoving(); Close(); } };
        Get<Button>("Guide").Click += (o, e) => Process.Start(About.Page + "#another-computer");
        Closing += (o, e) =>
        {
            if (!ending && working != null && MessageBox.Show("“" + working + "” isn't finished. If you close Splat Helper now, it goes on the next time you open it.\n\nClose it?", Title, MessageBoxButton.YesNo, MessageBoxImage.Question) != MessageBoxResult.Yes) { e.Cancel = true; return; }
            Stop();
        };
        Loaded += (o, e) => Start();
    }
    static void Copy(string s) { try { Clipboard.SetText(s); } catch (COMException) { } }

    void Start()
    {
        string files = Path.Combine(here, "files");
        var s = new ProcessStartInfo(Path.Combine(files, @"env\Scripts\python.exe"), "-B \"" + Path.Combine(files, @"maker\helper.py") + "\" --folder \"" + Path.Combine(files, "data") + "\" --with-parent") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, StandardOutputEncoding = Encoding.UTF8, WorkingDirectory = files };
        s.EnvironmentVariables["SPLAT_TOOLS"] = Path.Combine(files, "tools"); s.EnvironmentVariables["PYTHONUTF8"] = "1";
        helper = Process.Start(s);
        var reader = new Thread(() =>
        {
            string line;
            while ((line = helper.StandardOutput.ReadLine()) != null) { string l = line; Dispatcher.BeginInvoke((Action)(() => Hear(l))); }
            Dispatcher.BeginInvoke((Action)(() => { if (!ending && trouble.Visibility != Visibility.Visible) Wrong("Splat Helper stopped. Close this window and open it again."); }));
        }) { IsBackground = true };
        reader.Start();
    }
    void Stop()
    {
        ending = true;
        try { helper.StandardInput.Close(); if (!helper.WaitForExit(5000)) helper.Kill(); } catch (Exception) { }
    }
    void Ask(Dictionary<string, object> what) { try { helper.StandardInput.WriteLine(json.Serialize(what)); helper.StandardInput.Flush(); } catch (IOException) { } }
    void Wrong(string s) { trouble.Text = s; trouble.Visibility = Visibility.Visible; runs.Text = ""; }

    void Hear(string line)
    {
        Dictionary<string, object> w;
        try { w = json.Deserialize<Dictionary<string, object>>(line); } catch (ArgumentException) { return; }
        if (w.ContainsKey("trouble")) { Wrong((string)w["trouble"]); return; }
        if (!w.ContainsKey("jobs")) return;
        string a = (string)w["address"], c = (string)w["card"];
        address.Text = a == "" ? "No network" : a; code.Text = (string)w["code"];
        runs.Text = (bool)w["own"] ? "Trains on the " + c : c != "" ? "Trains with Brush on the " + c : "Trains with Brush";
        var jobs = ((ArrayList)w["jobs"]).Cast<Dictionary<string, object>>().ToList();
        working = jobs.Where(j => (string)j["state"] == "working").Select(j => (string)j["name"]).FirstOrDefault();
        foreach (string gone in rows.Keys.Except(jobs.Select(j => (string)j["id"])).ToList()) { now.Children.Remove(rows[gone].Whole); rows.Remove(gone); }
        for (int i = 0; i < jobs.Count; i++)
        {
            string id = (string)jobs[i]["id"]; Row r;
            if (!rows.TryGetValue(id, out r)) { r = new Row(this, () => Ask(new Dictionary<string, object> { { "drop", id } })); rows[id] = r; now.Children.Insert(Math.Min(i, now.Children.Count), r.Whole); }
            r.Show(jobs[i]);
        }
        empty.Visibility = jobs.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        var made = ((ArrayList)w["past"]).Cast<Dictionary<string, object>>().ToList(); string seen = json.Serialize(made);
        if (seen == pastSeen) return;
        pastSeen = seen; past.Children.Clear(); collected.Visibility = made.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        foreach (var p in made)
        {
            var g = new Grid { Margin = new Thickness(0, 7, 0, 7) }; g.ColumnDefinitions.Add(new ColumnDefinition()); g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var left = new StackPanel(); left.Children.Add(Words((string)p["name"], "Text")); left.Children.Add(Words(Facts(p), "Soft", 12)); g.Children.Add(left);
            if (p.ContainsKey("ended")) { var t = Words(new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc).AddSeconds(Convert.ToDouble(p["ended"])).ToLocalTime().ToString("g"), "Soft", 12); Grid.SetColumn(t, 1); g.Children.Add(t); }
            past.Children.Add(g);
        }
    }

    public TextBlock Words(string s, string colour, double size = 14)
    {
        var t = new TextBlock { Text = s, FontSize = size, TextWrapping = TextWrapping.Wrap }; t.SetResourceReference(TextBlock.ForegroundProperty, colour); return t;
    }
    static object At(Dictionary<string, object> j, string k) { object v; return j.TryGetValue(k, out v) ? v : null; }
    public static string Number(object n) { return Convert.ToDouble(n).ToString("N0"); }
    public static string Capital(string s) { return s.Substring(0, 1).ToUpper() + s.Substring(1); }
    public static string Facts(Dictionary<string, object> j)
    {
        var f = new List<string> { Capital((string)j["quality"]) };
        if (At(j, "photos") != null) f.Add(j["photos"] + " photos");
        if (At(j, "splats") != null) f.Add(Number(j["splats"]) + " splats");
        if (At(j, "size") != null) f.Add((Convert.ToDouble(j["size"]) / 1e6).ToString("0") + " MB");
        if (At(j, "took") != null) { var t = TimeSpan.FromSeconds(Convert.ToDouble(j["took"])); f.Add("took " + (t.TotalHours >= 1 ? (int)t.TotalHours + " hr " + t.Minutes + " min" : t.TotalMinutes >= 1 ? t.Minutes + " min " + t.Seconds + " sec" : t.Seconds + " sec")); }
        return string.Join(", ", f);
    }

    /// One splat: its first photo, how far it is, and what is known about it.
    class Row
    {
        public readonly FrameworkElement Whole;
        readonly Image picture; readonly TextBlock name, say, percent, left; readonly Button stop; readonly ProgressBar bar; readonly StackPanel more; readonly WrapPanel details; readonly MainWindow window;
        public Row(MainWindow w, Action drop)
        {
            window = w; Whole = (FrameworkElement)Read("row");
            Func<string, object> get = n => LogicalTreeHelper.FindLogicalNode(Whole, n);
            picture = (Image)get("Picture"); name = (TextBlock)get("Name"); say = (TextBlock)get("Say"); percent = (TextBlock)get("Percent"); left = (TextBlock)get("Left"); stop = (Button)get("Stop"); bar = (ProgressBar)get("Bar"); more = (StackPanel)get("More"); details = (WrapPanel)get("Details");
            foreach (var t in new[] { say, percent, left }) t.SetResourceReference(TextBlock.ForegroundProperty, "Soft");
            ((Border)Whole).SetResourceReference(Border.BorderBrushProperty, "Line"); ((Border)get("Frame")).SetResourceReference(Border.BackgroundProperty, "Track");
            stop.Style = (Style)w.Resources["Plain"]; bar.Style = (Style)w.Resources["Bar"]; stop.Click += (o, e) => drop();
        }
        public void Show(Dictionary<string, object> j)
        {
            string state = (string)j["state"]; bool on = state == "working";
            name.Text = (string)j["name"]; stop.Content = on ? "Stop" : "Remove";
            say.Text = state == "done" ? "Waiting for Splat Viewer to collect it. " + Facts(j) : state == "photos" ? "Receiving photos: " + (At(j, "photos") ?? 0) + " so far" : (string)j["say"];
            more.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
            if (picture.Source == null) picture.Source = Pictures.Photo((string)j["photo"]);
            if (!on) return;
            double part = Convert.ToDouble(j["part"]); bar.Value = part; percent.Text = (int)(part * 100) + "%"; left.Text = At(j, "left") == null ? "" : Time(Convert.ToInt32(j["left"]));
            var d = new List<string[]> { new[] { "Quality", Capital((string)j["quality"]) } };
            if (At(j, "photos") != null) d.Add(new[] { "Photos", At(j, "placed") == null ? "" + j["photos"] : j["placed"] + " of " + j["photos"] + " used" });
            if (At(j, "step") != null) d.Add(new[] { "Step", Number(j["step"]) + " of " + Number(j["steps"]) });
            if (At(j, "splats") != null) d.Add(new[] { "Splats", Number(j["splats"]) });
            while (details.Children.Count < d.Count) { var s = new StackPanel { Margin = new Thickness(0, 0, 28, 0) }; s.Children.Add(window.Words("", "Soft", 12)); s.Children.Add(window.Words("", "Text")); details.Children.Add(s); }
            for (int i = 0; i < d.Count; i++) { var s = (StackPanel)details.Children[i]; ((TextBlock)s.Children[0]).Text = d[i][0]; ((TextBlock)s.Children[1]).Text = d[i][1]; }
        }
        static string Time(int s)
        {
            if (s < 60) return "Less than a minute left";
            int m = (s + 30) / 60, h = m / 60; m %= 60;
            string hours = h == 0 ? "" : h == 1 ? "1 hour" : h + " hours", minutes = m == 0 ? "" : m == 1 ? "1 minute" : m + " minutes";
            return "About " + (hours + " " + minutes).Trim() + " left";
        }
    }
}

static class Pictures
{
    public static BitmapSource Icon()
    {
        using (var s = Assembly.GetExecutingAssembly().GetManifestResourceStream("icon.ico"))
            return BitmapDecoder.Create(s, BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames.OrderByDescending(f => f.PixelWidth).First();
    }
    public static BitmapSource Photo(string file)
    {
        try
        {
            if (!File.Exists(file)) return null;
            var b = new BitmapImage(); b.BeginInit(); b.CacheOption = BitmapCacheOption.OnLoad; b.DecodePixelWidth = 220; b.UriSource = new Uri(file); b.EndInit(); b.Freeze(); return b;
        }
        catch (Exception) { return null; }
    }
}
