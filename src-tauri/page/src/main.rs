#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Shows Microsoft's download page, the only web page Kennel needs. It is a program of its own, so
//! the web view takes no memory for the rest of the time. It writes "ready" and then every link the
//! page wants to download, one per line, and downloads nothing itself. A line on its input brings
//! the window to the front; when the input ends, Kennel has no more use for it and it stops.

use std::io::{BufRead, Write};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{WebContext, WebViewBuilder};

enum Said {
    Front,
    Stop,
}

fn tell(line: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{line}").and_then(|_| out.flush());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let page = if std::env::args().nth(1).as_deref() == Some("arm64") { "windows11arm64" } else { "windows11" };
    let events = EventLoopBuilder::<Said>::with_user_event().build();
    let window = WindowBuilder::new().with_title("Choose your Windows language, then press Download").with_inner_size(LogicalSize::new(1000.0, 780.0)).build(&events)?;
    // Windows would keep the cookies next to the program.
    let mut context = WebContext::new(Some(std::env::temp_dir().join("kennel-page")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(format!("https://www.microsoft.com/software-download/{page}"))
        .with_navigation_handler(|url| url.starts_with("https://") || url == "about:blank")
        .with_download_started_handler(|url, _| {
            tell(&url);
            false
        });
    #[cfg(not(target_os = "linux"))]
    let _view = view.build(&window)?;
    #[cfg(target_os = "linux")]
    let _view = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        view.build_gtk(window.default_vbox().ok_or("the window has no room for the page")?)?
    };
    let kennel = events.create_proxy();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if line.is_err() || kennel.send_event(Said::Front).is_err() {
                break;
            }
        }
        let _ = kennel.send_event(Said::Stop);
    });
    tell("ready");
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Said::Front) => window.set_focus(),
            Event::UserEvent(Said::Stop) | Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    })
}
