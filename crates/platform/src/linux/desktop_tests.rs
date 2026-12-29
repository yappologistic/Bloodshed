use super::*;

/// Shapes the four distributions ship, written out by hand and cut to what matters.
const SNAP_FIREFOX: &str = r#"
[Desktop Entry]
X-SnapInstanceName=firefox
Version=1.0
Name=Firefox Web Browser
Name[de]=Firefox-Webbrowser
Comment=Browse the World Wide Web
GenericName=Web Browser
Keywords=Internet;WWW;Browser;Web;Explorer
Keywords[de]=Internet;Netz
Exec=env BAMF_DESKTOP_FILE_HINT=/var/lib/snapd/desktop/applications/firefox_firefox.desktop /snap/bin/firefox %u
Terminal=false
Type=Application
Icon=/snap/firefox/4173/default256.png
Actions=new-window;new-private-window;

[Desktop Action new-window]
Name=Open a New Window
Exec=env BAMF_DESKTOP_FILE_HINT=/var/lib/snapd/desktop/applications/firefox_firefox.desktop /snap/bin/firefox -new-window

[Desktop Action new-private-window]
Name=Open a New Private Window
Name[de]=Neues privates Fenster
Exec=/snap/bin/firefox -private-window
"#;

const FLATPAK_EDITOR: &str = r#"[Desktop Entry]
Name=Text Editor
Exec=/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=gnome-text-editor --file-forwarding org.gnome.TextEditor @@u %U @@
Icon=org.gnome.TextEditor
Terminal=false
Type=Application
DBusActivatable=true
X-Flatpak=org.gnome.TextEditor
"#;

const DEBIAN_UXTERM: &str = "[Desktop Entry]\nName=UXTerm\nComment=standard terminal emulator for the X window system\nExec=uxterm\nTerminal=false\nType=Application\nIcon=mini.xterm\nCategories=System;TerminalEmulator;\nKeywords=shell;prompt;command;commandline;cmd;\n";
const ARCH_HTOP: &str = "[Desktop Entry]\nType=Application\nVersion=1.0\nName=Htop\nGenericName=Process Viewer\nIcon=htop\nExec=htop\nTerminal=true\nCategories=System;Monitor;ConsoleOnly;\n";
const FEDORA_SETTINGS_PANEL: &str = "[Desktop Entry]\nName=Wi-Fi\nExec=gnome-control-center wifi\nIcon=org.gnome.Settings-wifi-symbolic\nTerminal=false\nType=Application\nNoDisplay=true\nOnlyShowIn=GNOME;Unity;\n";
const FEDORA_KEYS: &str =
    "[Desktop Entry]\nName=Passwords and Keys\nTryExec=/nowhere/seahorse\nExec=seahorse\nType=Application\n";
const KDE_ONLY: &str =
    "[Desktop Entry]\nName=System Settings\nExec=systemsettings\nType=Application\nOnlyShowIn=KDE;\n";

struct Disk {
    root: tempfile::TempDir,
}
impl Disk {
    fn new(files: &[(&str, &str)]) -> Self {
        let disk = Self { root: tempfile::tempdir().unwrap() };
        for (path, text) in files {
            disk.write(path, text);
        }
        disk
    }
    fn write(&self, path: &str, text: &str) {
        let path = self.root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fn env(&self, extra: &[(&str, &str)]) -> Env {
        let at = |p: &str| self.root.path().join(p).into_os_string();
        Env::from(|name| match name {
            "HOME" => Some(at("home")),
            "XDG_DATA_DIRS" => Some(std::env::join_paths([at("usr/share"), at("snapd")]).unwrap()),
            "PATH" => Some(at("bin")),
            _ => extra.iter().find(|(k, _)| *k == name).map(|(_, v)| v.into()),
        })
    }
}

fn mine(env: &Env) -> Vec<Record> {
    apps(env).into_iter().map(|a| a.record).collect()
}
fn find<'a>(all: &'a [Record], key: &str) -> &'a Record {
    all.iter().find(|r| r.key == key).unwrap_or_else(|| panic!("no {key} in {all:#?}"))
}
fn command(env: &Env, key: &str) -> Vec<String> {
    match start(env, key) {
        Some(Start::Command { args, .. }) => args,
        other => panic!("{key}: {other:?}"),
    }
}

#[test]
fn what_each_distribution_ships_is_listed() {
    let disk = Disk::new(&[
        ("snapd/applications/firefox_firefox.desktop", SNAP_FIREFOX),
        ("home/.local/share/flatpak/exports/share/applications/org.gnome.TextEditor.desktop", FLATPAK_EDITOR),
        ("usr/share/applications/debian-uxterm.desktop", DEBIAN_UXTERM),
        ("usr/share/applications/htop.desktop", ARCH_HTOP),
        ("usr/share/applications/gnome-wifi-panel.desktop", FEDORA_SETTINGS_PANEL),
        ("usr/share/applications/org.gnome.seahorse.Application.desktop", FEDORA_KEYS),
        ("usr/share/applications/systemsettings.desktop", KDE_ONLY),
    ]);
    let env = disk.env(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]);
    let all = mine(&env);
    let firefox = find(&all, "firefox_firefox.desktop");
    assert_eq!((firefox.title.as_str(), firefox.subtitle.as_str()), ("Firefox Web Browser", "Web Browser"));
    assert_eq!(firefox.icon, "/snap/firefox/4173/default256.png");
    assert!(firefox.keywords.contains("WWW") && firefox.keywords.ends_with("firefox"), "{}", firefox.keywords);
    assert!(firefox.stamp > 1_600_000_000);
    assert_eq!(find(&all, "org.gnome.TextEditor.desktop").keywords, "gnome-text-editor");
    find(&all, "debian-uxterm.desktop");
    find(&all, "htop.desktop");
    for hidden in ["gnome-wifi-panel", "org.gnome.seahorse.Application", "systemsettings"] {
        assert!(!all.iter().any(|r| r.key.starts_with(hidden)), "{hidden} should not be listed");
    }
    let kde = mine(&disk.env(&[("XDG_CURRENT_DESKTOP", "KDE")]));
    find(&kde, "systemsettings.desktop");
}

#[test]
fn names_follow_the_language() {
    let disk = Disk::new(&[("snapd/applications/firefox_firefox.desktop", SNAP_FIREFOX)]);
    let all = mine(&disk.env(&[("LANG", "de_AT.UTF-8")]));
    let firefox = find(&all, "firefox_firefox.desktop");
    assert_eq!(firefox.title, "Firefox-Webbrowser");
    assert!(firefox.keywords.contains("Firefox Web Browser") && firefox.keywords.contains("Netz"));
    let action = find(&all, "firefox_firefox.desktop#new-private-window");
    assert_eq!((action.title.as_str(), action.subtitle.as_str()), ("Neues privates Fenster", "Firefox-Webbrowser"));
    assert_eq!((action.flags, action.icon.as_str()), (flag::ACTION, "/snap/firefox/4173/default256.png"));
}

#[test]
fn a_users_copy_hides_or_replaces_the_systems() {
    let disk = Disk::new(&[
        ("usr/share/applications/htop.desktop", ARCH_HTOP),
        ("usr/share/applications/debian-uxterm.desktop", DEBIAN_UXTERM),
        ("home/.local/share/applications/htop.desktop", "[Desktop Entry]\nHidden=true\n"),
        (
            "home/.local/share/applications/debian-uxterm.desktop",
            "[Desktop Entry]\nType=Application\nName=Mine\nExec=mine\n",
        ),
    ]);
    let all = mine(&disk.env(&[]));
    assert_eq!(all.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Mine"]);
}

#[test]
fn folders_become_part_of_the_id() {
    let disk = Disk::new(&[(
        "usr/share/applications/kde/org.kde.okular.desktop",
        "[Desktop Entry]\nType=Application\nName=Okular\nExec=okular %U\n",
    )]);
    let env = disk.env(&[]);
    find(&mine(&env), "kde-org.kde.okular.desktop");
    assert_eq!(command(&env, "kde-org.kde.okular.desktop"), ["okular"]);
}

#[test]
fn commands_run_as_written() {
    let disk = Disk::new(&[
        ("snapd/applications/firefox_firefox.desktop", SNAP_FIREFOX),
        ("usr/share/applications/ed.desktop", FLATPAK_EDITOR),
        ("usr/share/applications/htop.desktop", ARCH_HTOP),
    ]);
    let env = disk.env(&[]);
    assert_eq!(
        command(&env, "firefox_firefox.desktop"),
        [
            "env",
            "BAMF_DESKTOP_FILE_HINT=/var/lib/snapd/desktop/applications/firefox_firefox.desktop",
            "/snap/bin/firefox"
        ]
    );
    assert_eq!(command(&env, "firefox_firefox.desktop#new-private-window"), ["/snap/bin/firefox", "-private-window"]);
    assert_eq!(command(&env, "ed.desktop").last().unwrap(), "@@");
    assert!(matches!(start(&env, "htop.desktop"), Some(Start::Command { terminal: true, .. })));
    assert_eq!(start(&env, "gone.desktop"), None);
}

#[test]
fn exec_is_split_without_a_shell() {
    let split = |exec: &str| arguments(&unescape(exec), Some("ico"), "My App", Path::new("/a/b.desktop"));
    let ok = |exec: &str| split(exec).unwrap();
    assert_eq!(ok("app %f %F %u %U"), ["app"]);
    assert_eq!(ok(r#""/opt/My App/run" --flag "two words""#), ["/opt/My App/run", "--flag", "two words"]);
    assert_eq!(ok(r#"sh -c "echo \\$HOME; \\"hi\\"""#), ["sh", "-c", "echo $HOME; \"hi\""]);
    assert_eq!(
        ok("app --name=%c %i --from=%k 100%%"),
        ["app", "--name=My App", "--icon", "ico", "--from=/a/b.desktop", "100%"]
    );
    assert_eq!(ok("app --url=%u %d%m"), ["app", "--url="]);
    assert_eq!(ok(r#"app "" x"#), ["app", "", "x"]);
    assert_eq!(ok("app $(reboot) ; `x`"), ["app", "$(reboot)", ";", "`x`"]);
    assert_eq!(split(r#"app "unclosed"#), None);
}

/// Not in the specification, but every desktop starts entries written like a shell line.
#[test]
fn single_quotes_hold_an_argument_together() {
    let split = |exec: &str| arguments(&unescape(exec), None, "My App", Path::new("/a/b.desktop"));
    assert_eq!(split("sh -c 'cd /opt/app && exec ./run'").unwrap(), ["sh", "-c", "cd /opt/app && exec ./run"]);
    assert_eq!(split(r#"app 'say "hi"' "it's" x'y z'"#).unwrap(), ["app", r#"say "hi""#, "it's", "xy z"]);
    assert_eq!(split(r"env WINEPREFIX='/home/a/.wine' wine 'C:\\a b'").unwrap()[3], r"C:\a b");
    assert_eq!(split("app ''").unwrap(), ["app", ""]);
    assert_eq!(split("app 'unclosed"), None);
}

/// An editor that is given the code itself opens a new file called `%F`.
#[test]
fn codes_in_quotes_never_reach_the_app() {
    let ok = |exec: &str| arguments(&unescape(exec), None, "My App", Path::new("/a/b.desktop")).unwrap();
    assert_eq!(ok(r#""/opt/ide/bin/ide" "%F""#), ["/opt/ide/bin/ide"]);
    assert_eq!(ok("app '%u' --title='%c'"), ["app", "--title=My App"]);
    assert_eq!(ok(r#"sh -c "exec app %U""#), ["sh", "-c", "exec app "]);
    assert_eq!(ok(r#"app "100%%" "" %f"#), ["app", "100%", ""]);
    assert_eq!(ok("sh -c 'date +%H'"), ["sh", "-c", "date +%H"]);
}

#[test]
fn apps_without_a_command_start_over_dbus() {
    let text = "[Desktop Entry]\nType=Application\nName=Clocks\nDBusActivatable=true\nActions=new;\n[Desktop Action new]\nName=New Alarm\n";
    let disk = Disk::new(&[("usr/share/applications/org.gnome.clocks.desktop", text)]);
    let env = disk.env(&[]);
    assert_eq!(mine(&env).len(), 2);
    assert_eq!(
        start(&env, "org.gnome.clocks.desktop#new"),
        Some(Start::Bus { id: "org.gnome.clocks".into(), action: "new".into() })
    );
}

#[test]
fn lists_and_escapes_are_read_as_specified() {
    assert_eq!(split_list(r"one;two\;half; three ;"), ["one", "two;half", "three"]);
    assert_eq!(unescape(r"a\sb\\c\n"), "a b\\c\n");
}

/// Reads whatever is installed on this machine: no entry may break the reader.
#[test]
fn this_machines_apps_can_all_be_read() {
    let env = Env::read();
    let began = std::time::Instant::now();
    let all = mine(&env);
    for app in &all {
        assert!(!app.title.is_empty());
        assert!(start(&env, &app.key).is_some(), "{} is listed but cannot start", app.key);
    }
    eprintln!("{} entries in {:?}", all.len(), began.elapsed());
}
