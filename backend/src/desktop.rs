//! Native Windows desktop shell (`tao` + `wry` WebView2 + `tray-icon`).
//! Keeps the Axum HTTP/SSE backend running in the background while presenting ClipFlow
//! as a true standalone desktop application with smart close-to-tray and external link routing.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopCommand {
    Focus,
    Shutdown,
}

/// Returns `true` for external `http://`/`https://` URLs that must open in the user's
/// default system browser (e.g. Google OAuth, ChatGPT, Gemini, GitHub) rather than inside WebView2.
pub fn should_open_externally(url: &str, local_port: u16) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return false;
    }
    let local_prefixes = [
        format!("http://127.0.0.1:{local_port}"),
        format!("http://localhost:{local_port}"),
    ];
    for prefix in &local_prefixes {
        if let Some(rest) = lower.strip_prefix(prefix.as_str())
            && (rest.is_empty()
                || rest.starts_with('/')
                || rest.starts_with('?')
                || rest.starts_with('#'))
        {
            return false;
        }
    }
    true
}

#[cfg(windows)]
fn is_embedded_youtube_player(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://www.youtube-nocookie.com/embed/")
        || lower.starts_with("https://www.youtube.com/embed/")
}

#[cfg(windows)]
const CLIPFLOW_ICO: &[u8] = include_bytes!("../assets/clipflow.ico");

#[cfg(windows)]
fn decode_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory_with_format(CLIPFLOW_ICO, image::ImageFormat::Ico).ok()?;
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

#[cfg(windows)]
pub fn open_fallback_browser(url: &str) {
    let edge_candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ];
    for browser in edge_candidates {
        if std::path::Path::new(browser).is_file()
            && std::process::Command::new(browser)
                .arg(format!("--app={url}"))
                .arg("--window-size=1360,880")
                .spawn()
                .is_ok()
        {
            return;
        }
    }
    let _ = open::that(url);
}

#[cfg(not(windows))]
pub fn open_fallback_browser(url: &str) {
    let _ = open::that(url);
}

#[cfg(windows)]
pub fn run_desktop_shell(
    url: String,
    port: u16,
    data_root: std::path::PathBuf,
    pipeline: crate::services::worker_pool::PipelineService,
    rt: tokio::runtime::Runtime,
    server_task: tokio::task::JoinHandle<()>,
    mut event_loop: tao::event_loop::EventLoop<DesktopCommand>,
) {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::ControlFlow;
    use tao::platform::run_return::EventLoopExtRunReturn;
    use tao::window::WindowBuilder;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use wry::{NewWindowResponse, WebContext, WebViewBuilder};

    let icon_rgba = decode_icon_rgba();
    let window_icon = icon_rgba
        .as_ref()
        .and_then(|(rgba, w, h)| tao::window::Icon::from_rgba(rgba.clone(), *w, *h).ok());

    let mut win_builder = WindowBuilder::new()
        .with_title("ClipFlow Studio")
        .with_inner_size(LogicalSize::new(1360.0_f64, 880.0_f64))
        .with_min_inner_size(LogicalSize::new(1024.0_f64, 680.0_f64));
    if let Some(icon) = window_icon {
        win_builder = win_builder.with_window_icon(Some(icon));
    }
    let window = match win_builder.build(&event_loop) {
        Ok(w) => w,
        Err(err) => {
            tracing::error!("Native window creation failed ({err}); falling back to browser");
            drop(event_loop);
            open_fallback_browser(&url);
            let _ = rt.block_on(server_task);
            return;
        }
    };

    let webview_dir = data_root.join("webview2");
    let _ = std::fs::create_dir_all(&webview_dir);
    let mut web_context = WebContext::new(Some(webview_dir));

    let webview_result = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&url)
        .with_navigation_handler(move |nav_url| {
            if is_embedded_youtube_player(&nav_url) {
                return true;
            }
            if should_open_externally(&nav_url, port) {
                let _ = open::that(&nav_url);
                return false;
            }
            true
        })
        .with_new_window_req_handler(move |req_url, _features| {
            if should_open_externally(&req_url, port) {
                let _ = open::that(&req_url);
            }
            NewWindowResponse::Deny
        })
        .build(&window);

    let _webview = match webview_result {
        Ok(wv) => wv,
        Err(err) => {
            tracing::error!(
                "WebView2 initialization failed ({err}); falling back to system browser"
            );
            drop(window);
            drop(event_loop);
            open_fallback_browser(&url);
            let _ = rt.block_on(server_task);
            return;
        }
    };

    // System tray menu ("فتح ClipFlow" / "إغلاق نهائياً")
    let tray_menu = Menu::new();
    let open_item = MenuItem::new("فتح ClipFlow", true, None);
    let quit_item = MenuItem::new("إغلاق نهائياً", true, None);
    let open_id = open_item.id().clone();
    let quit_id = quit_item.id().clone();
    let _ = tray_menu.append(&open_item);
    let _ = tray_menu.append(&quit_item);

    let mut tray_builder = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("ClipFlow Studio");
    if let Some((rgba, w, h)) = icon_rgba
        && let Ok(tray_ico) = tray_icon::Icon::from_rgba(rgba, w, h)
    {
        tray_builder = tray_builder.with_icon(tray_ico);
    }
    let mut tray_icon = tray_builder.build().ok();

    let proxy_menu = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if event.id == open_id {
            let _ = proxy_menu.send_event(DesktopCommand::Focus);
        } else if event.id == quit_id {
            let _ = proxy_menu.send_event(DesktopCommand::Shutdown);
        }
    })));

    let proxy_tray = event_loop.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            }
        ) {
            let _ = proxy_tray.send_event(DesktopCommand::Focus);
        }
    }));

    let mut should_graceful_shutdown = false;

    event_loop.run_return(|event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if pipeline.has_active_work() {
                    tracing::info!("Active jobs in progress — minimizing ClipFlow to system tray");
                    window.set_visible(false);
                } else {
                    should_graceful_shutdown = true;
                    tray_icon.take();
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(DesktopCommand::Focus) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(DesktopCommand::Shutdown) => {
                should_graceful_shutdown = true;
                tray_icon.take();
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });

    tray_icon.take();
    if should_graceful_shutdown {
        let _ = pipeline.begin_shutdown();
        rt.block_on(async {
            let _ =
                tokio::time::timeout(std::time::Duration::from_secs(5), pipeline.await_shutdown())
                    .await;
        });
    }
    server_task.abort();
    rt.shutdown_timeout(std::time::Duration::from_secs(2));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_url_redirect_allows_local_and_blocks_external() {
        assert!(!should_open_externally("http://127.0.0.1:3845/", 3845));
        assert!(!should_open_externally(
            "http://localhost:3845/api/health",
            3845
        ));
        assert!(!should_open_externally("about:blank", 3845));
        assert!(should_open_externally("http://127.0.0.1:38450/", 3845));
        assert!(should_open_externally("https://chatgpt.com/", 3845));
        assert!(should_open_externally(
            "https://accounts.google.com/o/oauth2/v2/auth",
            3845
        ));
        assert!(should_open_externally(
            "https://github.com/amrpyt/clipflow/releases",
            3845
        ));
    }
}
