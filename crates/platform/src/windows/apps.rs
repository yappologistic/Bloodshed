//! Start Menu shortcuts, store apps, and opening things.

use super::icons;
use super::util::{Com, Wide, failed, folder, modified, take, text};
use crate::{Failure, Record, Result};
use ::windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_ASSOCIATION, PROPERTYKEY};
use ::windows::Win32::Storage::FileSystem::GetShortPathNameW;
use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoAllowSetForegroundWindow, CoCreateInstance, IBindCtx, IPersistFile,
    STGM_READ,
};
use ::windows::Win32::UI::Shell::Common::ITEMIDLIST;
use ::windows::Win32::UI::Shell::{
    AO_NONE, ApplicationActivationManager, BHID_EnumItems, FOLDERID_CommonPrograms, FOLDERID_Programs,
    IApplicationActivationManager, IEnumShellItems, ILFree, IShellItem, IShellItem2, IShellLinkW, SEE_MASK_FLAG_NO_UI,
    SEE_MASK_NOASYNC, SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems, SHParseDisplayName,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SLGP_RAWPATH, ShellExecuteExW, ShellLink,
};
use ::windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use ::windows::core::{GUID, IUnknown, Interface, PCWSTR, w};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const APPS_FOLDER: &str = r"shell:AppsFolder\";
/// Where a store app is installed. Not in the published headers, but every AppsFolder item has it.
const INSTALL_PATH: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 15 };

/// What a shortcut points at.
#[derive(Default, Debug, PartialEq)]
struct Link {
    target: String,
    args: String,
    comment: String,
}

pub fn list(cache: &Path) -> Result<Vec<Record>> {
    let _com = Com::enter();
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for root in [&FOLDERID_Programs, &FOLDERID_CommonPrograms].into_iter().filter_map(folder) {
        shortcuts(&root, cache, &mut seen, &mut apps);
    }
    store(cache, &mut seen, &mut apps);
    if apps.is_empty() {
        return Err(Failure::Failed("The Start Menu could not be read.".into()));
    }
    Ok(apps)
}

fn walk(dir: &Path, depth: u8, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => folders.push(path),
            Ok(_) if matches!(extension(&path).as_str(), "lnk" | "url") => found.push(path),
            _ => {}
        }
    }
    // Shallow entries first, so a duplicate deep in a vendor folder is the one that is dropped.
    found.sort_by_cached_key(|p| (p.components().count(), p.clone()));
    if depth > 0 {
        for f in folders {
            walk(&f, depth - 1, found);
        }
    }
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

fn shortcuts(root: &Path, cache: &Path, seen: &mut HashSet<String>, out: &mut Vec<Record>) {
    let mut files = Vec::new();
    walk(root, 6, &mut files);
    for file in files {
        // The key has to come back unchanged, so a name that is not valid Unicode is left out.
        let Some(key) = file.to_str() else { continue };
        let title = display_name(key).unwrap_or_default();
        let title = if title.is_empty() { stem(key).to_owned() } else { title };
        let link = if extension(&file) == "url" {
            match internet_shortcut(&std::fs::read(&file).unwrap_or_default()) {
                Some(target) => Link { target, ..Link::default() },
                None => continue,
            }
        } else {
            resolve(&file).unwrap_or_default()
        };
        if is_noise(&title, &link.target, &link.args) {
            continue;
        }
        let same = if link.target.is_empty() { key } else { &link.target };
        if !seen.insert(format!("{}\0{}\0{}", title.to_lowercase(), same.to_lowercase(), link.args)) {
            continue;
        }
        let group = file.parent().filter(|p| *p != root).and_then(|p| p.file_name()).and_then(|n| n.to_str());
        let stamp = modified(&file);
        let mut words = vec![stem(&link.target)];
        words.extend(group);
        words.retain(|w| !w.is_empty() && !w.eq_ignore_ascii_case(&title) && !w.contains("://"));
        out.push(Record {
            key: key.to_owned(),
            subtitle: link.comment.clone(),
            keywords: words.join(" "),
            icon: icons::icon(cache, key, stamp),
            stamp,
            flags: 0,
            title,
        });
    }
}

fn stem(path: &str) -> &str {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn display_name(path: &str) -> Option<String> {
    let name = Wide::new(path).ok()?;
    // SAFETY: the name outlives the call; `take` frees the result.
    let shown = unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(name.ptr(), None::<&IBindCtx>).ok()?;
        take(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)
    };
    let shown = shown.to_string_lossy();
    let bare = shown.strip_suffix(".lnk").or_else(|| shown.strip_suffix(".url")).unwrap_or(&shown);
    Some(bare.to_owned())
}

fn resolve(file: &Path) -> Option<Link> {
    let name = Wide::new(file).ok()?;
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: every buffer is a live slice whose length the binding passes along.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None::<&IUnknown>, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(name.ptr(), STGM_READ).ok()?;
        let mut read = |get: &dyn Fn(&mut [u16]) -> ::windows::core::Result<()>| {
            buffer[0] = 0;
            get(&mut buffer).map(|()| text(&buffer)).unwrap_or_default()
        };
        let target = read(&|b| link.GetPath(b, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32));
        let args = read(&|b| link.GetArguments(b));
        let comment = read(&|b| link.GetDescription(&mut b[..1024]));
        // Store and installer links keep a resource reference here instead of words.
        let comment = if comment.starts_with('@') { String::new() } else { comment };
        Some(Link { target: expand(&target), args, comment: comment.trim().to_owned() })
    }
}

/// Fills in `%NAME%` from the environment and leaves unknown names alone.
fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(value) if !name.is_empty() => out.push_str(&value),
            _ => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out + rest
}

/// The address in a `.url` file, unless it is a web page. Games and some apps register themselves
/// this way with a scheme of their own.
fn internet_shortcut(bytes: &[u8]) -> Option<String> {
    let body = String::from_utf8_lossy(bytes);
    let url = body.lines().find_map(|l| l.trim().strip_prefix("URL="))?.trim();
    let scheme = url.split_once(':')?.0.to_ascii_lowercase();
    (!matches!(scheme.as_str(), "http" | "https" | "file" | "")).then(|| url.to_owned())
}

/// Uninstallers, manuals and web links that installers leave beside the app itself.
fn is_noise(title: &str, target: &str, args: &str) -> bool {
    let (title, target, args) = (title.to_lowercase(), target.to_lowercase(), args.to_lowercase());
    let file = target.rsplit(['\\', '/']).next().unwrap_or_default();
    let kind = file.rsplit_once('.').map_or("", |(_, e)| e);
    if file.starts_with("unins") || file.starts_with("uninst") {
        return true;
    }
    if file == "msiexec.exe" && ["/x", "/uninstall", "-x"].iter().any(|f| args.contains(f)) {
        return true;
    }
    if matches!(kind, "chm" | "hlp" | "htm" | "html" | "txt" | "pdf" | "rtf" | "url" | "md" | "xps") {
        return true;
    }
    let words: Vec<&str> = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.first().is_some_and(|w| matches!(*w, "uninstall" | "uninstaller" | "remove")) {
        return true;
    }
    if words.last().is_some_and(|w| matches!(*w, "uninstall" | "uninstaller")) {
        return true;
    }
    // Words alone are weak evidence, so they count only for shortcuts that carry an app's name too.
    words.len() > 1
        && words
            .last()
            .is_some_and(|w| matches!(*w, "help" | "readme" | "manual" | "documentation" | "faq" | "website"))
}

fn store(cache: &Path, seen: &mut HashSet<String>, out: &mut Vec<Record>) {
    // SAFETY: interfaces are used on the thread that made them; `take` frees each string.
    unsafe {
        let Ok(apps) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None::<&IBindCtx>)
        else {
            return;
        };
        let Ok(items) = apps.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems) else { return };
        loop {
            let mut next = [None];
            let mut got = 0;
            if items.Next(&mut next, Some(&mut got)).is_err() || got == 0 {
                return;
            }
            let Some(item) = next[0].take() else { return };
            let Ok(id) = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else { continue };
            // Desktop programs are here too, but the shortcuts above already cover them.
            let Some(id) = take(id).to_str().filter(|id| is_store_id(id)).map(str::to_owned) else { continue };
            let title = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(|n| take(n).to_string_lossy().into_owned());
            let Ok(title) = title else { continue };
            // No `is_noise` here: Windows has an app that is called "Get Help".
            if title.is_empty() || title.starts_with("ms-resource:") {
                continue;
            }
            if !seen.insert(id.to_lowercase()) {
                continue;
            }
            let installed = item
                .cast::<IShellItem2>()
                .and_then(|i| i.GetString(&INSTALL_PATH))
                .map(|p| modified(Path::new(&take(p))))
                .unwrap_or(0);
            let key = format!("{APPS_FOLDER}{id}");
            out.push(Record {
                icon: icons::icon(cache, &key, installed),
                keywords: id.split(['_', '!']).next().unwrap_or_default().replace('.', " "),
                stamp: installed,
                title,
                key,
                ..Record::default()
            });
        }
    }
}

/// `Family_hash!App`, as opposed to the free-form ids of desktop programs.
fn is_store_id(id: &str) -> bool {
    id.split_once('!').is_some_and(|(family, app)| {
        !app.is_empty() && !family.contains('\\') && family.rsplit_once('_').is_some_and(|(_, hash)| hash.len() == 13)
    })
}

pub fn launch(key: &str) -> Result<()> {
    let _com = Com::enter();
    let Some(id) = key.strip_prefix(APPS_FOLDER) else {
        if !Path::new(key).is_absolute() {
            return Err(Failure::Failed("That app is not known.".into()));
        }
        return execute(key, "");
    };
    let id = Wide::new(id)?;
    // SAFETY: the id outlives the call.
    let started = unsafe {
        CoCreateInstance::<_, IApplicationActivationManager>(
            &ApplicationActivationManager,
            None::<&IUnknown>,
            CLSCTX_LOCAL_SERVER,
        )
        .and_then(|manager| {
            _ = CoAllowSetForegroundWindow(&manager, None);
            manager.ActivateApplication(id.ptr(), PCWSTR::null(), AO_NONE)
        })
    };
    started.map(drop).map_err(|e| failed("The app did not start", &e))
}

pub fn open_path(path: &str) -> Result<()> {
    if let Err(e) = std::fs::symlink_metadata(path) {
        return Err(match e.kind() {
            std::io::ErrorKind::PermissionDenied => Failure::Permission(format!("Windows denied access to {path}.")),
            _ => Failure::Failed(format!("{path} is not there any more.")),
        });
    }
    let _com = Com::enter();
    // As from Explorer: scripts and portable apps look for their files beside themselves.
    execute(&short(path), &Path::new(path).parent().map_or(String::new(), |p| short(&p.to_string_lossy())))
}

pub fn open_url(url: &str) -> Result<()> {
    // One letter before the colon is a drive, and a drive path could name a program. So could a link
    // to a file, and `url:` in front of a link is passed over.
    let scheme = url.split_once(':').map_or("", |(s, _)| s);
    let valid = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && !["shell", "file", "url"].iter().any(|no| scheme.eq_ignore_ascii_case(no));
    if !valid {
        return Err(Failure::Failed("That is not a link.".into()));
    }
    let _com = Com::enter();
    execute(url, "")
}

/// Programs still limited to 260 characters get the 8.3 name of a longer path, where the volume has one.
fn short(path: &str) -> String {
    if path.encode_utf16().count() < 260 {
        return path.to_owned();
    }
    let verbatim = if path.starts_with(r"\\") { path.to_owned() } else { format!(r"\\?\{path}") };
    let Ok(name) = Wide::new(&verbatim) else { return path.to_owned() };
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: the buffer's length is passed by the binding.
    let len = unsafe { GetShortPathNameW(name.ptr(), Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return path.to_owned();
    }
    text(&buffer).trim_start_matches(r"\\?\").to_owned()
}

/// `folder` is where a program starts; an empty one leaves that to the shell.
fn execute(file: &str, folder: &str) -> Result<()> {
    let (name, folder_name) = (Wide::new(file)?, Wide::new(folder)?);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // The calling thread may end right after this, so the shell must finish before returning.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: name.ptr(),
        lpDirectory: if folder.is_empty() { PCWSTR::null() } else { folder_name.ptr() },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is fully initialised and both names outlive the call. Granting the foreground
    // only lets the new app come to the front, and fails harmlessly when it is not ours to give.
    let result = unsafe {
        _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteExW(&mut info)
    };
    result.map_err(|e| {
        if e.code() == ERROR_NO_ASSOCIATION.to_hresult() {
            Failure::Failed("No app is set to open this. Choose one in Windows Settings, under Default apps.".into())
        } else if e.code() == ERROR_CANCELLED.to_hresult() {
            Failure::Permission("The administrator prompt was declined.".into())
        } else {
            failed("It did not open", &e)
        }
    })
}

pub fn reveal(path: &str) -> Result<()> {
    let _com = Com::enter();
    let name = Wide::new(path)?;
    let mut item: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: the shell allocates the id list, which is freed here on every path.
    unsafe {
        SHParseDisplayName(name.ptr(), None::<&IBindCtx>, &mut item, 0, None)
            .map_err(|_| Failure::Failed(format!("{path} is not there any more.")))?;
        // With no children named, the shell opens the parent and selects the item itself.
        let shown = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        shown.map_err(|e| failed("The folder did not open", &e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstallers_and_manuals_are_noise() {
        for (title, target, args) in [
            ("Uninstall Foo", r"C:\Foo\foo.exe", ""),
            ("Foo", r"C:\Foo\unins000.exe", ""),
            ("Foo entfernen", r"C:\Windows\System32\msiexec.exe", "/x {1234}"),
            ("Foo Uninstaller", r"C:\Foo\setup.exe", ""),
            ("Foo Help", r"C:\Foo\hh.exe", ""),
            ("Foo Manual", r"C:\Foo\manual.pdf", ""),
            ("Release notes", r"C:\Foo\notes.html", ""),
            ("Foo on the web", r"C:\Foo\foo.url", ""),
        ] {
            assert!(is_noise(title, target, args), "{title}");
        }
        for (title, target) in [
            ("Helpdesk", r"C:\H\helpdesk.exe"),
            ("Help", r"C:\H\help.exe"),
            ("Universal Editor", r"C:\U\unity.exe"),
            ("Remote Desktop", r"C:\Windows\System32\mstsc.exe"),
            ("Website Builder", r"C:\W\builder.exe"),
            ("Run", ""),
        ] {
            assert!(!is_noise(title, target, ""), "{title}");
        }
    }

    #[test]
    fn game_links_stay_and_web_links_go() {
        let file = b"[InternetShortcut]\r\nIconIndex=0\r\nURL=steam://rungameid/220\r\n";
        assert_eq!(internet_shortcut(file).as_deref(), Some("steam://rungameid/220"));
        assert_eq!(internet_shortcut(b"[InternetShortcut]\r\nURL=HTTPS://example.com\r\n"), None);
        assert_eq!(internet_shortcut(b""), None);
    }

    #[test]
    fn store_ids_are_told_from_desktop_ids() {
        assert!(is_store_id("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!is_store_id("Microsoft.Windows.Explorer"));
        assert!(!is_store_id(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Foo\foo!.exe"));
    }

    #[test]
    fn environment_names_expand() {
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand(r"%SystemRoot%\notepad.exe"), format!(r"{root}\notepad.exe"));
        assert_eq!(expand("100% sure"), "100% sure");
        assert_eq!(expand("%no such name%x"), "%no such name%x");
    }

    #[test]
    fn drives_and_programs_are_not_links() {
        let paths = [r"C:\Windows\notepad.exe", "notepad.exe", "", "://x", "shell:Startup", "1a:b"];
        // Harmless names, should one of them ever start.
        let files =
            ["file:///C:/Windows/System32/whoami.exe", "FILE://host/a.exe", "file:whoami.exe", "url:file:///C:/a.exe"];
        for bad in paths.into_iter().chain(files) {
            assert_eq!(open_url(bad), Err(Failure::Failed("That is not a link.".into())), "{bad}");
        }
    }

    #[test]
    fn stems() {
        assert_eq!(stem(r"C:\a.b\Foo Bar.exe"), "Foo Bar");
        assert_eq!(stem("plain"), "plain");
        assert_eq!(stem(""), "");
    }
}
