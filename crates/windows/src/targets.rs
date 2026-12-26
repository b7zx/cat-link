//! Which programs can be shared, and which are too dangerous for that.

use crate::native::{self, Window, high, wide};
use std::{env, process};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumChildWindows, EnumWindows, GW_OWNER, GetWindow, IsWindowVisible},
    },
    core::BOOL,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    Careful(&'static str),
    Blocked(&'static str),
}

#[derive(Clone, Debug)]
pub struct Target {
    pub window: Window,
    pub process: u32,
    pub title: String,
    pub program: String,
    pub file: String,
    pub verdict: Verdict,
    pub whole: bool,
}

const TERMINALS: &str = "cmd conhost openconsole windowsterminal wt powershell pwsh powershell_ise wsl wslhost bash mintty git-bash putty kitty alacritty wezterm wezterm-gui hyper tabby conemu conemu64 cmder mobaxterm securecrt termius winscp warp";
const FILES: &str =
    "explorer totalcmd totalcmd64 doublecmd freecommander dopus xplorer2_64 onecommander files everything winrar 7zfm winzip64";
const SYSTEM: &str = "regedit mmc taskmgr procexp procexp64 processhacker systeminformer systemsettings control msconfig perfmon resmon eventvwr services gpedit devmgmt diskpart autoruns autoruns64 consent logonui lockapp taskschd rundll32 mshta wscript cscript msiexec setup installer";
const REMOTE: &str = "mstsc msrdc anydesk teamviewer rustdesk parsec parsecd vncviewer tvnviewer nomachine nxplayer splashtop dwagent chrome-remote-desktop quickassist virtualbox virtualboxvm vmware vmplayer vmconnect";
const SECRETS: &str = "1password bitwarden keepass keepassxc dashlane lastpass nordpass protonpass enpass roboform authy exodus electrum ledger trezor atomicwallet bitcoin-qt wasabi sparrow";
const AGENTS: &str = "claude mingent codex cursor windsurf chatgpt copilot";
const BROWSERS: &str = "chrome msedge firefox brave opera opera_gx vivaldi arc zen librewolf waterfox thorium chromium tor duckduckgo iexplore mullvadbrowser floorp palemoon seamonkey";
const EDITORS: &str = "code code-insiders devenv idea64 pycharm64 webstorm64 rider64 clion64 goland64 studio64 sublime_text atom zed notepad++ eclipse arduino";
const PAPERS: &str = "winword excel powerpnt onenote msaccess visio winproj mspub soffice swriter scalc simpress libreoffice wps et wpp acrobat acrord32 foxitpdfreader foxitphantompdf sumatrapdf notepad wordpad obsidian notion evernote onenoteim logseq typora joplin";
const MAKERS: &str = "obs64 obs32 streamlabs photoshop illustrator afterfx premiere lightroom gimp blender krita inkscape unity unityhub unrealeditor ue4editor godot robloxstudiobeta rstudio matlab spyder jupyterlab audacity resolve vlc mpc-hc64 mpv qbittorrent utorrent transmission-qt filezilla winmerge onedrive dropbox googledrivefs";
const SOCIAL: &str = "steam steamwebhelper epicgameslauncher battle.net origin eadesktop galaxyclient ubisoftconnect upc playnite discord telegram whatsapp signal slack teams ms-teams outlook olk thunderbird skype zoom messenger winstore.app wechat viber line element-desktop zalo threema gmail proton-mail";
const CONSOLES: &[&str] = &["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "PseudoConsoleWindow", "mintty"];

/// The file name of a program, without folder and ending.
fn stem(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    name.strip_suffix(".exe").map(str::to_owned).unwrap_or(name)
}

pub fn judge(path: &str, class: &str) -> Verdict {
    let name = stem(path);
    let among = |list: &str| list.split(' ').any(|n| n == name);
    if name.is_empty() {
        Verdict::Blocked("Windows won’t say which program this is")
    } else if among(TERMINALS) || CONSOLES.contains(&class) {
        Verdict::Blocked("A terminal can run anything on your PC")
    } else if among(FILES) {
        Verdict::Blocked("It opens every file on your PC")
    } else if among(SYSTEM) {
        Verdict::Blocked("It can change Windows itself")
    } else if among(REMOTE) {
        Verdict::Blocked("It controls another PC")
    } else if among(SECRETS) {
        Verdict::Blocked("It holds passwords or money")
    } else if among(AGENTS) {
        Verdict::Blocked("An AI agent can run anything on your PC")
    } else if among(BROWSERS) {
        Verdict::Careful("They could use every account you’re signed in to")
    } else if among(EDITORS) {
        Verdict::Careful("They could open files and run code from it")
    } else if among(PAPERS) || among(MAKERS) {
        Verdict::Careful("They could open your files with it")
    } else if among(SOCIAL) {
        Verdict::Careful("They could message and buy as you")
    } else {
        Verdict::Fine
    }
}

/// Collects windows into the list whose address comes with every call.
unsafe extern "system" fn collect(w: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `windows` passes its own list, and nobody else uses it meanwhile.
    unsafe { &mut *(list.0 as *mut Vec<HWND>) }.push(w);
    true.into()
}

fn windows(inside: Option<HWND>) -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    let to = LPARAM(&raw mut list as isize);
    // SAFETY: `collect` only runs during these calls.
    unsafe {
        match inside {
            Some(w) => drop(EnumChildWindows(Some(w), Some(collect), to)),
            None => drop(EnumWindows(Some(collect), to)),
        }
    }
    list
}

/// The windows that are open, topmost first, and then the whole PC.
pub fn list() -> Vec<Target> {
    let mut all: Vec<Target> = windows(None).into_iter().filter_map(read).collect();
    all.push(Target {
        // Any window does: it only says which screen.
        window: Window::foreground(),
        process: process::id(),
        title: "They see this screen and can use everything on it".into(),
        program: "This whole PC".into(),
        file: "whole PC".into(),
        verdict: Verdict::Careful("They can use everything on this PC"),
        whole: true,
    });
    all
}

fn read(raw: HWND) -> Option<Target> {
    const TOOL: isize = 0x80;
    const IN_TASKBAR: isize = 0x40000;
    let window = Window::from(raw);
    // SAFETY: only questions about a window, which may be gone already.
    let owned = unsafe { !IsWindowVisible(raw).as_bool() || GetWindow(raw, GW_OWNER).is_ok_and(|w| !w.is_invalid()) };
    let style = window.more_style();
    if owned || (style & TOOL != 0 && style & IN_TASKBAR == 0) || window.cloaked() {
        return None;
    }
    let (title, process, class) = (window.title(), window.process(), window.class());
    if title.is_empty() || process == 0 || process == process::id() || ["Progman", "WorkerW", "Shell_TrayWnd"].contains(&class.as_str()) {
        return None;
    }
    let frame = window.frame();
    if !window.minimized() && (wide(&frame) < 160 || high(&frame) < 120) {
        return None;
    }
    let mut path = native::path_of(process);
    if class == "ApplicationFrameWindow" {
        // Store apps sit in a window of Windows itself.
        let inner = windows(Some(raw)).into_iter().map(Window::from);
        path = native::path_of(inner.filter(|w| w.process() != process).find(|w| w.class() == "Windows.UI.Core.CoreWindow")?.process());
    }
    let mut verdict = judge(&path, &class);
    if !matches!(verdict, Verdict::Blocked(_)) && native::out_of_reach(process) {
        verdict = Verdict::Blocked("It runs as administrator, so Windows won’t pass keys to it");
    }
    let program = native::description(&path).unwrap_or_else(|| if title.chars().count() <= 32 { title.clone() } else { stem(&path) });
    Some(Target { window, process, title, program, file: path.rsplit('\\').next().unwrap_or("").to_owned(), verdict, whole: false })
}

/// Whether Windows is new enough to capture one window: version 1903 or later.
pub fn too_old() -> bool {
    windows::Foundation::Metadata::ApiInformation::IsApiContractPresentByMajor(&"Windows.Foundation.UniversalApiContract".into(), 8)
        .map(|new| !new)
        .unwrap_or(env::var_os("CATLINK_ANY_WINDOWS").is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_programs_are_blocked() {
        assert!(matches!(judge(r"C:\Windows\System32\cmd.exe", ""), Verdict::Blocked(_)));
        assert!(matches!(judge(r"C:\x\KeePass.EXE", ""), Verdict::Blocked(_)));
        assert!(matches!(judge(r"C:\games\game.exe", "ConsoleWindowClass"), Verdict::Blocked(_)));
        assert!(matches!(judge("", ""), Verdict::Blocked(_)));
        assert!(matches!(judge(r"C:\x\battle.net.exe", ""), Verdict::Careful(_)));
        assert_eq!(judge(r"C:\games\commander.exe", "UnityWndClass"), Verdict::Fine);
    }

    #[test]
    fn the_list_ends_with_the_whole_pc() {
        let all = list();
        assert!(all.last().unwrap().whole && all.iter().filter(|t| t.whole).count() == 1);
    }
}
