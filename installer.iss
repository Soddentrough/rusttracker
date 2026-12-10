#ifndef MyAppVersion
  #define MyAppVersion "0.10.0"
#endif

[Setup]
AppName=RustTracker
AppVersion={#MyAppVersion}
DefaultDirName={autopf}\RustTracker
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DefaultGroupName=RustTracker
OutputBaseFilename=RustTracker-Setup
Compression=lzma2
SolidCompression=yes
OutputDir=setup
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\rusttracker.exe
ChangesAssociations=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "assoc_tracker"; Description: "Associate Tracker Modules (.mod, .xm, .s3m, .it, .mptm, .stm, .669, .mtm, .med, .okt, .psm)"; GroupDescription: "File Associations:"; Flags: checkedonce
Name: "assoc_audio"; Description: "Associate Audio Files (.flac, .mp3, .wav, .ogg, .opus, .aac, .m4a, .mka, .mid, .midi, .aif, .aiff, .wma, .ac3, .eac3, .dts, .dtshd, .thd, .truehd, .mlp, .iamf)"; GroupDescription: "File Associations:"; Flags: unchecked
Name: "assoc_video"; Description: "Associate Video & Disc Images (.mp4, .m4v, .mkv, .webm, .avi, .mov, .ts, .m2ts, .mts, .flv, .wmv, .mpg, .mpeg, .ogv, .3gp, .vob, .aob, .iso)"; GroupDescription: "File Associations:"; Flags: unchecked
Name: "assoc_playlist"; Description: "Associate Playlists (.pls, .m3u, .m3u8)"; GroupDescription: "File Associations:"; Flags: unchecked
Name: "contextmenu"; Description: "Add 'Play with RustTracker' to Explorer context menu"; GroupDescription: "Explorer Integration:"; Flags: checkedonce

[Files]
Source: "release\*"; DestDir: "{app}"; Excludes: "LICENSE,THIRD_PARTY_NOTICES.txt"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "icon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\RustTracker"; Filename: "{app}\rusttracker.exe"; IconFilename: "{app}\icon.ico"; AppUserModelID: "Soddentrough.RustTracker"
Name: "{group}\Uninstall RustTracker"; Filename: "{uninstallexe}"; IconFilename: "{app}\icon.ico"
Name: "{autodesktop}\RustTracker"; Filename: "{app}\rusttracker.exe"; IconFilename: "{app}\icon.ico"; Tasks: desktopicon; AppUserModelID: "Soddentrough.RustTracker"

[Registry]
; Application Capabilities and Open With / SupportedTypes Registration
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\shell\open"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey

; App Paths Registration (used by Windows 11 Open With / AssocQueryString to resolve rusttracker.exe)
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\rusttracker.exe"; ValueType: string; ValueName: ""; ValueData: "{app}\rusttracker.exe"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\rusttracker.exe"; ValueType: string; ValueName: "Path"; ValueData: "{app}"; Flags: uninsdeletekey

; SupportedTypes entries
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mod"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".xm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".s3m"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".it"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mptm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".stm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".669"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mtm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".med"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".okt"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".psm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".far"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".ult"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".amf"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".dsm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".umx"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mo3"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".ptm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mdl"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".ams"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".dbm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".digi"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".dmf"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".dtm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".gdm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".imf"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".j2b"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".m15"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".nst"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".plm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".sfx"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".stk"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".wow"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".flac"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".wav"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mp3"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".ogg"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".opus"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".aac"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".m4a"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mka"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mid"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".midi"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".aif"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".aiff"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".wma"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".ac3"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".eac3"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".dts"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".dtshd"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".thd"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".truehd"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mlp"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".iamf"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mp4"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".m4v"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mkv"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".webm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".avi"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mov"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".ts"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".m2ts"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mts"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".flv"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".wmv"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mpg"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".mpeg"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".ogv"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".3gp"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".vob"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".aob"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".iso"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".pls"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".m3u"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\rusttracker.exe\SupportedTypes"; ValueType: string; ValueName: ".m3u8"; ValueData: ""; Flags: uninsdeletevalue

; ProgIDs Definitions
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule"; ValueType: string; ValueName: ""; ValueData: "Tracker Module"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule\Application"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule\shell\open"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.TrackerModule\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey

Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile"; ValueType: string; ValueName: ""; ValueData: "Audio File"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile\Application"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile\shell\open"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.AudioFile\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey

Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile"; ValueType: string; ValueName: ""; ValueData: "Video File"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile\Application"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile\shell\open"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.VideoFile\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey

Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile"; ValueType: string; ValueName: ""; ValueData: "Playlist File"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile\Application"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "RustTracker"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile\shell\open"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\RustTracker.PlaylistFile\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey

; File Association Mappings - Tracker Modules
Root: HKA; Subkey: "Software\Classes\.mod\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mod"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.xm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.s3m\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.s3m"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.it\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.it"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.mptm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mptm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.stm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.stm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.669\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.669"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.mtm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mtm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.med\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.med"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.okt\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.okt"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.psm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.psm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.far\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.far"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.ult\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ult"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.amf\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.amf"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.dsm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.dsm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.umx\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.umx"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.mo3\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mo3"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.ptm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ptm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.mdl\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mdl"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.ams\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ams"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.dbm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.dbm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.digi\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.digi"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.dmf\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.dmf"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.dtm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.dtm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.gdm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.gdm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.imf\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.imf"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.j2b\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.j2b"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.m15\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.m15"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.nst\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.nst"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.plm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.plm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.sfx\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.sfx"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.stk\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.stk"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker
Root: HKA; Subkey: "Software\Classes\.wow\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.TrackerModule"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.wow"; ValueType: string; ValueName: ""; ValueData: "RustTracker.TrackerModule"; Flags: uninsdeletevalue; Tasks: assoc_tracker

; File Association Mappings - Audio Files
Root: HKA; Subkey: "Software\Classes\.flac\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.flac"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.wav\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.wav"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.mp3\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mp3"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.ogg\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ogg"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.opus\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.opus"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.aac\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.aac"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.m4a\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.m4a"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.mid\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mid"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.midi\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.midi"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.aif\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.aif"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.aiff\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.aiff"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.wma\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.wma"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.mka\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mka"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.ac3\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ac3"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.eac3\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.eac3"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.dts\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.dts"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.dtshd\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.dtshd"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.thd\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.thd"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.truehd\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.truehd"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.mlp\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mlp"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio
Root: HKA; Subkey: "Software\Classes\.iamf\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.AudioFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.iamf"; ValueType: string; ValueName: ""; ValueData: "RustTracker.AudioFile"; Flags: uninsdeletevalue; Tasks: assoc_audio

; File Association Mappings - Video Files
Root: HKA; Subkey: "Software\Classes\.mp4\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mp4"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.m4v\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.m4v"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.mkv\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mkv"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.webm\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.webm"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.avi\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.avi"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.mov\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mov"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.ts\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ts"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.m2ts\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.m2ts"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.mts\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mts"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.flv\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.flv"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.wmv\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.wmv"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.mpg\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mpg"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.mpeg\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mpeg"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.ogv\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ogv"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.3gp\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.3gp"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.vob\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.vob"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.aob\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.aob"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video
Root: HKA; Subkey: "Software\Classes\.iso\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.VideoFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.iso"; ValueType: string; ValueName: ""; ValueData: "RustTracker.VideoFile"; Flags: uninsdeletevalue; Tasks: assoc_video

; File Association Mappings - Playlists
Root: HKA; Subkey: "Software\Classes\.pls\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.PlaylistFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.pls"; ValueType: string; ValueName: ""; ValueData: "RustTracker.PlaylistFile"; Flags: uninsdeletevalue; Tasks: assoc_playlist
Root: HKA; Subkey: "Software\Classes\.m3u\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.PlaylistFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.m3u"; ValueType: string; ValueName: ""; ValueData: "RustTracker.PlaylistFile"; Flags: uninsdeletevalue; Tasks: assoc_playlist
Root: HKA; Subkey: "Software\Classes\.m3u8\OpenWithProgids"; ValueType: string; ValueName: "RustTracker.PlaylistFile"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.m3u8"; ValueType: string; ValueName: ""; ValueData: "RustTracker.PlaylistFile"; Flags: uninsdeletevalue; Tasks: assoc_playlist

; Context Menu Integration ("Play with RustTracker")
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\audio\shell\RustTracker"; ValueType: string; ValueName: ""; ValueData: "Play with RustTracker"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\audio\shell\RustTracker"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\audio\shell\RustTracker\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey; Tasks: contextmenu

Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\video\shell\RustTracker"; ValueType: string; ValueName: ""; ValueData: "Play with RustTracker"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\video\shell\RustTracker"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\video\shell\RustTracker\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey; Tasks: contextmenu

Root: HKA; Subkey: "Software\Classes\Directory\shell\RustTracker"; ValueType: string; ValueName: ""; ValueData: "Play with RustTracker"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\RustTracker"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rusttracker.exe"",0"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\RustTracker\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rusttracker.exe"" ""%1"""; Flags: uninsdeletekey; Tasks: contextmenu
