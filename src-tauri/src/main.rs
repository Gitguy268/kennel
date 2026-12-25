#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalogue;
mod disc;
mod download;
mod engine;
mod mac_guest;
mod machine;
mod qemu;
mod qmp;
mod windows;

use machine::{Change, Kennel, Machine, Settings, Shown, Wish};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

/// A result whose error is a sentence for the user.
pub type Res<T> = Result<T, String>;
type K<'a> = State<'a, Arc<Kennel>>;

/// Microsoft's own servers, and nothing that only looks like them.
pub fn is_windows_disc(url: &str) -> bool {
    let Ok(url) = url.parse::<tauri::Url>() else { return false };
    url.scheme() == "https" && url.host_str().is_some_and(|h| h.ends_with(".microsoft.com")) && url.path().to_lowercase().ends_with(".iso")
}

/// What the window needs once: this computer and the list of systems.
#[tauri::command]
async fn about(k: K<'_>) -> Res<Value> {
    let (cpus, memory) = machine::host_size();
    Ok(json!({
        "os": std::env::consts::OS, "arch": qemu::ARCH, "cpus": cpus, "memory": memory, "version": env!("CARGO_PKG_VERSION"),
        "systems": catalogue::list(&k.data), "folder": k.settings().folder,
    }))
}

#[tauri::command]
async fn machines(k: K<'_>) -> Res<Vec<Shown>> {
    Ok(k.list())
}

fn prepare_in_background(k: &Arc<Kennel>, id: String) {
    let k = k.clone();
    std::thread::spawn(move || k.prepare(&id));
}

#[tauri::command]
async fn create(k: K<'_>, wish: Wish) -> Res<Machine> {
    let m = k.create(wish)?;
    prepare_in_background(&k, m.id.clone());
    Ok(m)
}

#[tauri::command]
async fn resume(k: K<'_>, id: String) -> Res<()> {
    k.get(&id)?;
    prepare_in_background(&k, id);
    Ok(())
}

#[tauri::command]
async fn cancel(k: K<'_>, id: String) -> Res<()> {
    k.cancel(&id);
    Ok(())
}

#[tauri::command]
async fn start(k: K<'_>, id: String) -> Res<()> {
    k.start(&id)
}

#[tauri::command]
async fn power(k: K<'_>, id: String, what: String) -> Res<()> {
    k.power(&id, &what)
}

#[tauri::command]
async fn preview(k: K<'_>, id: String) -> Res<tauri::ipc::Response> {
    k.preview(&id).map(tauri::ipc::Response::new)
}

#[tauri::command]
async fn change(k: K<'_>, id: String, change: Change) -> Res<()> {
    k.change(&id, change)
}

#[tauri::command]
async fn delete(k: K<'_>, id: String) -> Res<()> {
    k.delete(&id)
}

#[tauri::command]
async fn snapshot(k: K<'_>, id: String, action: String, name: String) -> Res<Value> {
    k.snapshot(&id, &action, &name)
}

#[tauri::command]
async fn inspect(file: PathBuf) -> Res<disc::Contents> {
    disc::inspect(&file)
}

#[tauri::command]
async fn leftovers(k: K<'_>) -> Res<u64> {
    Ok(k.leftovers().1)
}

#[tauri::command]
async fn clear_downloads(k: K<'_>) -> Res<()> {
    k.clear_downloads()
}

#[tauri::command]
async fn set_folder(k: K<'_>, folder: PathBuf) -> Res<()> {
    k.idle()?;
    let test = folder.join(".kennel-test");
    std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&test, "")).map_err(|e| format!("Kennel can't write to that folder: {e}"))?;
    let _ = std::fs::remove_file(test);
    k.save_settings(&Settings { folder })
}

/// Shows Microsoft's download page. When the user presses its download button, Kennel takes over the
/// link, so the download can be resumed. The page itself can't call anything in Kennel.
#[tauri::command]
async fn windows_page(app: AppHandle, arch: String) -> Res<()> {
    if let Some(open) = app.get_webview_window("microsoft") {
        return open.set_focus().map_err(|e| e.to_string());
    }
    let url = if arch == "arm64" { "https://www.microsoft.com/software-download/windows11arm64" } else { "https://www.microsoft.com/software-download/windows11" };
    let handle = app.clone();
    WebviewWindowBuilder::new(&app, "microsoft", WebviewUrl::External(url.parse().unwrap()))
        .title("Choose your Windows language, then press Download")
        .inner_size(1000.0, 780.0)
        .on_navigation(|url| url.scheme() == "https" || url.as_str() == "about:blank")
        .on_download(move |window, event| {
            if let tauri::webview::DownloadEvent::Requested { url, .. } = event
                && is_windows_disc(url.as_str())
            {
                let _ = handle.emit_to("main", "windows-disc", url.as_str());
                let _ = window.window().close();
            }
            false
        })
        .build()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Its link would come to nothing once the user left the page that waits for it.
#[tauri::command]
async fn close_windows_page(app: AppHandle) -> Res<()> {
    app.get_webview_window("microsoft").map_or(Ok(()), |w| w.close()).map_err(|e| e.to_string())
}

/// Turns on the part of Windows that runs machines at full speed. Windows asks for permission itself.
#[tauri::command]
async fn enable_whpx() -> Res<()> {
    let script = "$ErrorActionPreference = 'Stop'; $p = Start-Process dism.exe -Verb RunAs -Wait -PassThru -ArgumentList '/online','/enable-feature','/featurename:HypervisorPlatform','/all','/norestart'; exit $p.ExitCode";
    let done = download::quiet("powershell").args(["-NoProfile", "-Command", script]).output().map_err(|e| e.to_string())?;
    // 3010 says that it worked and the computer has to restart.
    match done.status.code() {
        Some(0 | 3010) => Ok(()),
        code => Err(format!("Windows did not turn it on (code {}). You need an administrator account for this. You can also do it yourself: search for \"Turn Windows features on or off\" and choose Windows Hypervisor Platform.", code.unwrap_or(-1))),
    }
}

/// Web links open in the browser. Anything else, such as a program or a file, is refused.
#[tauri::command]
fn open_link(app: AppHandle, url: String) -> Res<()> {
    use tauri_plugin_opener::OpenerExt;
    if !url.starts_with("https://") {
        return Err("Only web links can be opened.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Runs a test script inside the real window and writes down what it returns.
#[cfg(feature = "e2e")]
#[tauri::command]
fn e2e_done(app: AppHandle, result: String) {
    std::fs::write(std::env::var("KENNEL_E2E_OUT").unwrap(), result).unwrap();
    app.exit(0);
}

/// Types and clicks in a machine for the test.
#[cfg(feature = "e2e")]
#[tauri::command]
async fn e2e_qmp(k: K<'_>, id: String, command: String, args: Value) -> Res<Value> {
    qmp::ask(&k.socket(&id), &command, args)
}

/// How often the machine of the test called home. The page itself may not open connections.
#[cfg(feature = "e2e")]
#[tauri::command]
async fn e2e_heard(port: u16) -> Res<String> {
    let out = download::quiet("curl").args(["-s", &format!("http://127.0.0.1:{port}/heard")]).output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).into())
}

fn main() {
    let app = tauri::Builder::default();
    // Two Kennels would work on the same machines without knowing it. This plugin has to be first.
    #[cfg(not(feature = "e2e"))]
    let app = app.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }));
    let app = app
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let mut kennel = Kennel::new(app.path().app_local_data_dir()?, &app.path().home_dir()?);
            kennel.sharp = cfg!(target_os = "macos") && app.primary_monitor()?.is_some_and(|m| m.scale_factor() > 1.5);
            let data = kennel.data.clone();
            app.manage(Arc::new(kennel));
            std::thread::spawn(move || catalogue::refresh(&data));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            about,
            machines,
            create,
            resume,
            cancel,
            start,
            power,
            preview,
            change,
            delete,
            snapshot,
            inspect,
            leftovers,
            clear_downloads,
            set_folder,
            windows_page,
            close_windows_page,
            enable_whpx,
            open_link,
            #[cfg(feature = "e2e")]
            e2e_done,
            #[cfg(feature = "e2e")]
            e2e_qmp,
            #[cfg(feature = "e2e")]
            e2e_heard,
        ]);
    #[cfg(feature = "e2e")]
    let app = app.on_page_load(|view, load| {
        let script = if view.label() == "main" { "KENNEL_E2E_SCRIPT" } else { "KENNEL_E2E_PAGE" };
        if load.event() == tauri::webview::PageLoadEvent::Finished
            && let Ok(script) = std::env::var(script)
        {
            view.eval(std::fs::read_to_string(script).unwrap()).unwrap();
        }
    });
    // Machines are programs of their own: they stay on when Kennel closes.
    app.run(tauri::generate_context!()).expect("the window could not be made");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_microsoft_gives_windows() {
        assert!(is_windows_disc("https://software.download.prss.microsoft.com/dbazure/Win11_25H2_Dutch_Arm64.iso?t=1&P1=2"));
        for bad in ["http://a.microsoft.com/x.iso", "https://evilmicrosoft.com/x.iso", "https://microsoft.com.evil.nl/x.iso", "https://a.microsoft.com/x.exe", "x.iso"] {
            assert!(!is_windows_disc(bad), "{bad}");
        }
    }
}
