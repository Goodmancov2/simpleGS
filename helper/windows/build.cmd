@echo off
rem Makes Splat-Helper-Setup.exe from what pack.py put together. Needs nothing but Windows 10 or 11.
cd /d "%~dp0"
set F=%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319
"%F%\csc.exe" /nologo /codepage:65001 /target:winexe /platform:x64 /optimize+ /out:Splat-Helper-Setup.exe /win32icon:icon.ico /win32manifest:app.manifest /resource:payload.zip,payload.zip /resource:look.xaml,look.xaml /resource:setup.xaml,setup.xaml /resource:main.xaml,main.xaml /resource:row.xaml,row.xaml /resource:icon.ico,icon.ico /lib:"%F%\WPF" /r:PresentationFramework.dll /r:PresentationCore.dll /r:WindowsBase.dll /r:System.Xaml.dll /r:System.Web.Extensions.dll /r:System.Windows.Forms.dll /r:System.IO.Compression.dll /r:System.IO.Compression.FileSystem.dll SplatHelper.cs About.cs
