mod cookie_importer;
mod importer;
mod shields;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{
    webview::{DownloadEvent, PageLoadEvent, WebviewBuilder},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalSize, State, WebviewUrl,
    Window, WindowEvent,
};
use url::Url;

const TOOLBAR_HEIGHT: f64 = 84.0;
const BOOKMARKS_BAR_HEIGHT: f64 = 28.0;
const SCRATCHPAD_WIDTH: f64 = 360.0;
const GEMINI_PANEL_WIDTH: f64 = 360.0;
const GEMINI_PANEL_MIN_WIDTH: f64 = 260.0;
const GEMINI_PANEL_LABEL: &str = "gemini-panel";
const GEMINI_RESIZER_LABEL: &str = "gemini-resizer";
const GEMINI_CONTROLS_LABEL: &str = "gemini-controls";
const GEMINI_RESIZER_WIDTH: f64 = 14.0;
const GEMINI_CONTROLS_WIDTH: f64 = 82.0;
const GEMINI_CONTROLS_HEIGHT: f64 = 88.0;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SerializableCookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    secure: bool,
    http_only: bool,
    same_site: String,
    expires: Option<i64>,
}

#[derive(Default)]
struct BrowserState {
    active_tab: Mutex<Option<String>>,
    internal_tab: Mutex<Option<String>>,
    private_mode: Mutex<bool>,
    scratchpad_open: Mutex<bool>,
    gemini_panel_open: Mutex<bool>,
    gemini_panel_width: Mutex<f64>,
    right_panel_open: Mutex<bool>,
    bookmarks_bar_open: Mutex<bool>,
    gemini_live_tracking: Mutex<bool>,
    devtools_open: Mutex<bool>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiPageContext {
    title: String,
    url: String,
    selection: String,
    text: String,
}

fn parse_gemini_page_context_result(
    result: &str,
    page_url: &Url,
) -> Result<GeminiPageContext, String> {
    let value = serde_json::from_str::<serde_json::Value>(result)
        .map_err(|error| format!("Active page context could not be parsed: {error}"))?;
    let value = match value {
        serde_json::Value::String(json) => serde_json::from_str(&json)
            .map_err(|error| format!("Active page context could not be parsed: {error}"))?,
        value => value,
    };
    let mut context = serde_json::from_value::<GeminiPageContext>(value)
        .map_err(|error| format!("Active page context could not be parsed: {error}"))?;

    context.url = parse_web_url(page_url.as_str())?.to_string();
    if context.title.trim().is_empty()
        && context.selection.trim().is_empty()
        && context.text.trim().is_empty()
    {
        return Err("Active page returned no title, selection, or text.".into());
    }

    Ok(context)
}

#[cfg(windows)]
struct SendableIStream(usize);

#[cfg(windows)]
// WebView2 completes and releases this callback on its UI thread.
unsafe impl Send for SendableIStream {}

#[cfg(windows)]
impl SendableIStream {
    fn from_stream(stream: windows::Win32::System::Com::IStream) -> Self {
        use windows::core::Interface;

        Self(stream.into_raw() as usize)
    }

    fn take(mut self) -> windows::Win32::System::Com::IStream {
        use windows::core::Interface;

        let pointer = self.0 as *mut std::ffi::c_void;
        self.0 = 0;
        unsafe { windows::Win32::System::Com::IStream::from_raw(pointer) }
    }
}

#[cfg(windows)]
impl Drop for SendableIStream {
    fn drop(&mut self) {
        if self.0 != 0 {
            use windows::core::Interface;

            unsafe {
                drop(windows::Win32::System::Com::IStream::from_raw(
                    self.0 as *mut std::ffi::c_void,
                ));
            }
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TabTitleUpdated {
    tab_id: String,
    title: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TabNavigation {
    tab_id: String,
    url: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserShortcutEvent {
    tab_id: String,
    shortcut: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserLinkEvent {
    url: String,
    mode: String,
}

fn tab_label(tab_id: &str) -> Result<String, String> {
    if tab_id.is_empty()
        || !tab_id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err("Geçersiz sekme kimliği.".into());
    }
    Ok(format!("tab-{tab_id}"))
}

fn parse_web_url(value: &str) -> Result<Url, String> {
    let url = Url::parse(value).map_err(|error| format!("Geçersiz adres: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Yalnızca HTTP ve HTTPS adresleri desteklenir.".into());
    }
    Ok(url)
}

fn ddm_download_link(url: &Url) -> String {
    let encoded_url =
        url::form_urlencoded::byte_serialize(url.as_str().as_bytes()).collect::<String>();
    format!("ddm://download?url={encoded_url}")
}

fn is_internal_url(value: &str) -> bool {
    matches!(
        value
            .trim()
            .trim_end_matches('/')
            .to_ascii_lowercase()
            .as_str(),
        "droothe://newtab"
            | "droothe://settings"
            | "droothe://downloads"
            | "droothe://history"
            | "droothe://bookmarks"
            | "droothe://help"
            | "droothe://task-manager"
            | "droothe://profile"
            | "droothe://file"
    )
}

fn logical_window_dimensions(window: &Window) -> Result<(f64, f64), String> {
    let scale_factor = window
        .scale_factor()
        .map_err(|error| format!("Pencere ölçeği okunamadı: {error}"))?;
    let physical_size = window
        .inner_size()
        .map_err(|error| format!("Pencere boyutu okunamadı: {error}"))?;
    let width = f64::from(physical_size.width) / scale_factor;
    let height = f64::from(physical_size.height) / scale_factor;
    Ok((width, height))
}

fn toolbar_height(state: &BrowserState) -> f64 {
    let bookmarks_bar_open = state
        .bookmarks_bar_open
        .lock()
        .map(|open| *open)
        .unwrap_or(false);
    TOOLBAR_HEIGHT
        + if bookmarks_bar_open {
            BOOKMARKS_BAR_HEIGHT
        } else {
            0.0
        }
}

fn clamped_gemini_panel_width(width: f64, window_width: f64) -> f64 {
    let maximum = (window_width / 2.0).max(1.0);
    let minimum = GEMINI_PANEL_MIN_WIDTH.min(maximum);
    width.clamp(minimum, maximum)
}

fn current_gemini_panel_width(state: &BrowserState, window_width: f64) -> f64 {
    let width = state
        .gemini_panel_width
        .lock()
        .map(|width| *width)
        .unwrap_or(GEMINI_PANEL_WIDTH);
    let requested = if width > 0.0 {
        width
    } else {
        GEMINI_PANEL_WIDTH
    };
    clamped_gemini_panel_width(requested, window_width)
}

fn set_active_tab(state: &BrowserState, tab_id: String, is_internal: bool) -> Result<(), String> {
    *state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())? = Some(tab_id.clone());
    *state
        .internal_tab
        .lock()
        .map_err(|_| "Dahili sekme durumu kullanılamıyor.".to_string())? =
        if is_internal { Some(tab_id) } else { None };
    Ok(())
}

fn active_webview_layout(state: &BrowserState) -> (Option<String>, bool, bool, bool, bool) {
    let active_tab = state
        .active_tab
        .lock()
        .map(|tab| tab.clone())
        .unwrap_or(None);
    let internal_tab = state
        .internal_tab
        .lock()
        .map(|tab| tab.clone())
        .unwrap_or(None);
    let gemini_panel_open = state
        .gemini_panel_open
        .lock()
        .map(|open| *open)
        .unwrap_or(false);
    let right_panel_open = state
        .right_panel_open
        .lock()
        .map(|open| *open)
        .unwrap_or(false);
    let scratchpad_open = state
        .scratchpad_open
        .lock()
        .map(|open| *open)
        .unwrap_or(false);
    let is_internal = active_tab.is_some() && active_tab == internal_tab;
    (
        active_tab,
        is_internal,
        scratchpad_open,
        gemini_panel_open,
        right_panel_open,
    )
}

fn child_webview_dimensions(
    state: &BrowserState,
    window: &Window,
) -> Result<(f64, f64, f64), String> {
    let (window_width, window_height) = logical_window_dimensions(window)?;
    let gemini_panel_open = *state
        .gemini_panel_open
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())?;
    let right_panel_open = *state
        .right_panel_open
        .lock()
        .map_err(|_| "Right panel state is unavailable.".to_string())?;
    let scratchpad_open = *state
        .scratchpad_open
        .lock()
        .map_err(|_| "Scratchpad durumu kullanılamıyor.".to_string())?;
    let x = if gemini_panel_open {
        current_gemini_panel_width(state, window_width)
    } else {
        0.0
    };
    let scratchpad_offset = if scratchpad_open {
        SCRATCHPAD_WIDTH
    } else {
        0.0
    };
    let right_panel_offset = if right_panel_open {
        GEMINI_PANEL_WIDTH
    } else {
        0.0
    };
    let width = (window_width - x - scratchpad_offset - right_panel_offset).max(200.0);
    let height = (window_height - toolbar_height(state)).max(1.0);
    Ok((x, width, height))
}

fn shell_webview_height(state: &BrowserState, window: &Window) -> Result<f64, String> {
    let (_, window_height) = logical_window_dimensions(window)?;
    let scratchpad_open = *state
        .scratchpad_open
        .lock()
        .map_err(|_| "Scratchpad durumu kullanılamıyor.".to_string())?;
    let gemini_panel_open = *state
        .gemini_panel_open
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())?;
    let right_panel_open = *state
        .right_panel_open
        .lock()
        .map_err(|_| "Right panel state is unavailable.".to_string())?;
    Ok(
        if scratchpad_open || gemini_panel_open || right_panel_open {
            window_height
        } else {
            toolbar_height(state)
        },
    )
}

fn sync_main_webview_geometry(
    app: &AppHandle,
    is_internal: bool,
    scratchpad_open: bool,
    gemini_panel_open: bool,
    right_panel_open: bool,
    toolbar_height: f64,
    window_width: f64,
    window_height: f64,
) -> Result<(), String> {
    let Some(main_webview) = app.get_webview("main") else {
        return Ok(());
    };
    let main_height = if is_internal || scratchpad_open || gemini_panel_open || right_panel_open {
        window_height
    } else {
        toolbar_height
    };

    main_webview
        .set_position(LogicalPosition::new(0.0, 0.0))
        .and_then(|_| main_webview.set_size(LogicalSize::new(window_width, main_height)))
        .and_then(|_| main_webview.show())
        .map_err(|error| format!("Ana arayüz bounds güncellenemedi: {error}"))
}

fn sync_gemini_panel_webview(
    app: &AppHandle,
    window: &Window,
    state: &BrowserState,
    open: bool,
    focus: bool,
) -> Result<(), String> {
    let (window_width, window_height) = logical_window_dimensions(window)?;
    let panel_width = current_gemini_panel_width(state, window_width);
    let toolbar_height = toolbar_height(state);
    let position = LogicalPosition::new(0.0, toolbar_height);
    let size = LogicalSize::new(panel_width, (window_height - toolbar_height).max(1.0));

    if let Some(webview) = app.get_webview(GEMINI_PANEL_LABEL) {
        if open
            && webview
                .url()
                .map_err(|error| format!("Gemini side panel URL could not be read: {error}"))?
                .as_str()
                == "about:blank"
        {
            let url = Url::parse("https://gemini.google.com/")
                .map_err(|error| format!("Invalid Gemini URL: {error}"))?;
            webview
                .navigate(url)
                .map_err(|error| format!("Gemini side panel navigation failed: {error}"))?;
        }
        update_gemini_panel_bounds(app, state, open, window_width, window_height)?;
        sync_gemini_resizer_webview(app, window, state, open)?;
        if focus {
            webview
                .set_focus()
                .map_err(|error| format!("Gemini side panel could not be focused: {error}"))?;
        }
        return Ok(());
    }

    if !open {
        return sync_gemini_resizer_webview(app, window, state, false);
    }

    let url = Url::parse("https://gemini.google.com/")
        .map_err(|error| format!("Invalid Gemini URL: {error}"))?;
    let page_load_app = app.clone();
    let shortcut_script = r#"document.addEventListener("keydown", (event) => {
  let shortcut;
  if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && event.key.toLowerCase() === "g") {
    shortcut = "toggle-gemini-panel";
  } else if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key === ",") {
    shortcut = "settings";
  }
  if (!shortcut) return;
  event.preventDefault();
  event.stopPropagation();
  const invoke = window.__TAURI_INTERNALS__?.invoke;
  if (typeof invoke === "function") {
    void invoke("dispatch_browser_shortcut", { tabId: "", shortcut })
      .catch((error) => console.error("Browser panel shortcut failed:", error));
  }
}, true);"#;
    let sharing_script = gemini_sharing_initialization_script();
    let private_mode = *state
        .private_mode
        .lock()
        .map_err(|_| "Private browsing state is unavailable.".to_string())?;
    window
        .add_child(
            WebviewBuilder::new(GEMINI_PANEL_LABEL, WebviewUrl::External(url))
                .incognito(private_mode)
                .initialization_script(shortcut_script)
                .initialization_script(sharing_script)
                .on_page_load(move |_, payload| {
                    if !matches!(payload.event(), PageLoadEvent::Finished) {
                        return;
                    }
                    let state = page_load_app.state::<BrowserState>();
                    let enabled = state
                        .gemini_live_tracking
                        .lock()
                        .map(|enabled| *enabled)
                        .unwrap_or(false);
                    if let Some(gemini) = page_load_app.get_webview(GEMINI_PANEL_LABEL) {
                        if let Err(error) = gemini.eval(sharing_script) {
                            eprintln!("Gemini page integration could not be installed: {error}");
                        } else if let Err(error) = gemini.eval(format!(
                            "window.__DROOTHE_SET_TRACKING__?.({enabled});"
                        )) {
                            eprintln!("Gemini tracking state could not be restored: {error}");
                        }
                    }
                    if enabled {
                        if let Err(error) = refresh_gemini_live_context(page_load_app.clone()) {
                            eprintln!("Gemini context could not be refreshed after panel navigation: {error}");
                        }
                    }
                }),
            position,
            size,
        )
        .map_err(|error| format!("Gemini side panel could not be created: {error}"))?;

    sync_gemini_resizer_webview(app, window, state, true)?;

    if focus {
        app.get_webview(GEMINI_PANEL_LABEL)
            .ok_or_else(|| "Gemini side panel webview was not created.".to_string())?
            .set_focus()
            .map_err(|error| format!("Gemini side panel could not be focused: {error}"))?;
    }
    Ok(())
}

fn sync_gemini_resizer_webview(
    app: &AppHandle,
    window: &Window,
    state: &BrowserState,
    open: bool,
) -> Result<(), String> {
    let (window_width, window_height) = logical_window_dimensions(window)?;
    if open {
        let panel_width = current_gemini_panel_width(state, window_width);
        let toolbar_height = toolbar_height(state);
        let position = LogicalPosition::new(
            (panel_width - GEMINI_RESIZER_WIDTH).max(0.0),
            toolbar_height,
        );
        let size = LogicalSize::new(
            GEMINI_RESIZER_WIDTH,
            (window_height - toolbar_height).max(1.0),
        );
        let initialization_script =
            format!("window.__DROOTHE_GEMINI_PANEL_WIDTH__ = {panel_width};");
        if let Some(resizer) = app.get_webview(GEMINI_RESIZER_LABEL) {
            resizer
                .set_position(position)
                .and_then(|_| resizer.set_size(size))
                .and_then(|_| resizer.show())
                .and_then(|_| resizer.eval(&initialization_script))
                .map_err(|error| {
                    format!("Gemini resize handle bounds could not be updated: {error}")
                })?;
        } else {
            window
                .add_child(
                    WebviewBuilder::new(
                        GEMINI_RESIZER_LABEL,
                        WebviewUrl::App("gemini-resizer.html".into()),
                    )
                    .transparent(true)
                    .initialization_script(&initialization_script),
                    position,
                    size,
                )
                .map_err(|error| format!("Gemini resize handle could not be created: {error}"))?;
        }
    } else if let Some(resizer) = app.get_webview(GEMINI_RESIZER_LABEL) {
        resizer
            .hide()
            .map_err(|error| format!("Gemini resize handle could not be hidden: {error}"))?;
    }

    sync_gemini_controls_webview(app, window, state, open)
}

fn sync_gemini_controls_webview(
    app: &AppHandle,
    window: &Window,
    state: &BrowserState,
    open: bool,
) -> Result<(), String> {
    let Some(controls) = app.get_webview(GEMINI_CONTROLS_LABEL) else {
        if !open {
            return Ok(());
        }

        let (window_width, _) = logical_window_dimensions(window)?;
        let panel_width = current_gemini_panel_width(state, window_width);
        let toolbar_height = toolbar_height(state);
        let position = LogicalPosition::new(
            (panel_width - GEMINI_CONTROLS_WIDTH - GEMINI_RESIZER_WIDTH).max(0.0),
            toolbar_height + 54.0,
        );
        let size = LogicalSize::new(GEMINI_CONTROLS_WIDTH, GEMINI_CONTROLS_HEIGHT);
        let live_tracking = *state
            .gemini_live_tracking
            .lock()
            .map_err(|_| "Gemini live tracking state is unavailable.".to_string())?;
        let initialization_script =
            format!("window.__DROOTHE_LIVE_TRACKING_ENABLED__ = {live_tracking};");
        window
            .add_child(
                WebviewBuilder::new(
                    GEMINI_CONTROLS_LABEL,
                    WebviewUrl::App("gemini-controls.html".into()),
                )
                .transparent(true)
                .initialization_script(&initialization_script),
                position,
                size,
            )
            .map_err(|error| format!("Gemini controls could not be created: {error}"))?;
        return Ok(());
    };

    if !open {
        return controls
            .hide()
            .map_err(|error| format!("Gemini controls could not be hidden: {error}"));
    }

    let (window_width, _) = logical_window_dimensions(window)?;
    let panel_width = current_gemini_panel_width(state, window_width);
    let toolbar_height = toolbar_height(state);
    let size = LogicalSize::new(GEMINI_CONTROLS_WIDTH, GEMINI_CONTROLS_HEIGHT);
    let live_tracking = *state
        .gemini_live_tracking
        .lock()
        .map_err(|_| "Gemini live tracking state is unavailable.".to_string())?;
    let position = LogicalPosition::new(
        (panel_width - GEMINI_CONTROLS_WIDTH - GEMINI_RESIZER_WIDTH).max(0.0),
        toolbar_height + 54.0,
    );
    controls
        .set_position(position)
        .and_then(|_| controls.set_size(size))
        .and_then(|_| controls.show())
        .and_then(|_| {
            controls.eval(format!(
                "window.__DROOTHE_SET_TRACKING_UI__?.({live_tracking});"
            ))
        })
        .map_err(|error| format!("Gemini controls bounds could not be updated: {error}"))
}

fn set_gemini_tracking_ui(app: &AppHandle, enabled: bool) -> Result<(), String> {
    if let Some(controls) = app.get_webview(GEMINI_CONTROLS_LABEL) {
        controls
            .eval(format!("window.__DROOTHE_SET_TRACKING_UI__?.({enabled});"))
            .map_err(|error| format!("Gemini tracking control could not be updated: {error}"))?;
    }
    Ok(())
}

fn set_gemini_share_status(app: &AppHandle, message: &str) {
    let payload = match serde_json::to_string(message) {
        Ok(payload) => payload,
        Err(error) => {
            eprintln!("Gemini share status could not be serialized: {error}");
            return;
        }
    };
    if let Some(controls) = app.get_webview(GEMINI_CONTROLS_LABEL) {
        if let Err(error) = controls.eval(format!("window.__DROOTHE_SET_STATUS__?.({payload});")) {
            eprintln!("Gemini share status could not be shown: {error}");
        }
    }
}

fn gemini_sharing_initialization_script() -> &'static str {
    r#"(() => {
  const install = () => {
    if (!document.body || window.__DROOTHE_GEMINI_SHARING_INSTALLED__) return;
    window.__DROOTHE_GEMINI_SHARING_INSTALLED__ = true;
    const setStatus = (message) => { window.__DROOTHE_GEMINI_SHARE_STATUS__ = message; };
    const setTrackingUi = (enabled) => {
      window.__DROOTHE_LIVE_TRACKING__ = enabled;
      try {
        sessionStorage.setItem("__DROOTHE_LIVE_TRACKING_ENABLED__", String(enabled));
      } catch {}
    };
    window.__DROOTHE_SET_TRACKING__ = setTrackingUi;
    window.__DROOTHE_SET_CONTEXT__ = (context) => {
      window.__DROOTHE_ACTIVE_PAGE_CONTEXT__ = context;
      window.__DROOTHE_SET_STATUS__?.(context?.unavailable || "");
    };
    window.__DROOTHE_SET_STATUS__ = setStatus;
    window.__DROOTHE_ATTACH_SCREENSHOT__ = async (base64) => {
      try {
        const binary = atob(base64);
        const bytes = Uint8Array.from(binary, (character) => character.charCodeAt(0));
        const file = new File([new Blob([bytes], {type:"image/png"})], "screenshot.png", {type:"image/png"});
        const editor = findEditor(document.activeElement) || findEditor(null);
        if (!editor) throw new Error("Gemini mesaj kutusu bulunamadı.");
        editor.focus();
        const transfer = new DataTransfer();
        transfer.items.add(file);
        const pasted = editor.dispatchEvent(new ClipboardEvent("paste", {
          bubbles:true, cancelable:true, composed:true, clipboardData:transfer
        }));
        const fileInput = findFileInput();
        if (fileInput) {
          const files = new DataTransfer();
          files.items.add(file);
          fileInput.files = files.files;
          fileInput.dispatchEvent(new Event("input", {bubbles:true, composed:true}));
          fileInput.dispatchEvent(new Event("change", {bubbles:true, composed:true}));
        } else if (!pasted) {
          throw new Error("Ekran görüntüsü Gemini girişine eklenemedi.");
        }
        editor.focus();
        setStatus("Ekran görüntüsü eklendi");
        setTimeout(() => setStatus(""), 2500);
      } catch (error) {
        setStatus(String(error?.message || error));
      }
    };
    const findDeep = (selector, root = document) => {
      const found = root.querySelector?.(selector);
      if (found) return found;
      for (const element of root.querySelectorAll?.("*") || []) {
        if (element.shadowRoot) {
          const nested = findDeep(selector, element.shadowRoot);
          if (nested) return nested;
        }
      }
      return null;
    };
    const findAllDeep = (selector, root = document, matches = []) => {
      matches.push(...(root.querySelectorAll?.(selector) || []));
      for (const element of root.querySelectorAll?.("*") || []) {
        if (element.shadowRoot) findAllDeep(selector, element.shadowRoot, matches);
      }
      return matches;
    };
    const editorText = (editor) => String(
      ("value" in editor ? editor.value : editor.innerText || editor.textContent) || ""
    );
    const findEditor = (target, event) => {
      const selector = '[contenteditable="true"],textarea,[role="textbox"]';
      for (const element of event?.composedPath?.() || []) {
        if (element instanceof Element && element.matches(selector)) return element;
      }
      if (target instanceof Element) {
        const closest = target.closest(selector);
        if (closest) return closest;
      }
      let active = document.activeElement;
      while (active?.shadowRoot?.activeElement) active = active.shadowRoot.activeElement;
      if (active instanceof Element) {
        const closest = active.closest(selector);
        if (closest) return closest;
        if (active.matches(selector)) return active;
      }
      const editors = findAllDeep(selector);
      const visibleEditors = editors.filter((editor) =>
        editor.isConnected && editor.getClientRects().length > 0 &&
        !editor.closest('[hidden],[aria-hidden="true"]')
      );
      return visibleEditors.find((editor) => editorText(editor).trim()) ||
        visibleEditors[0] || editors[0] || null;
    };
    const findFileInput = () => findDeep('input[type="file"]');
    const findSendButton = () => {
      for (const button of document.querySelectorAll("button")) {
        const label = [button.getAttribute("aria-label"), button.getAttribute("title"), button.textContent]
          .filter(Boolean).join(" ");
        if (/send|submit|gönder/i.test(label)) return button;
      }
      const icon = findDeep('[data-mat-icon-name="send"],[data-icon="send"]');
      return icon?.closest("button") || null;
    };
    const contextBlock = (context = window.__DROOTHE_ACTIVE_PAGE_CONTEXT__) => {
      if (!context || context.unavailable || !context.url ||
          (!context.title && !context.selection && !context.text)) return "";
      return `[Aktif Sekme Bağlamı]\nBaşlık: ${context.title || ""}\nURL: ${context.url || ""}\nSeçili metin: ${context.selection || ""}\nSayfa metni: ${(context.text || "").slice(0,8000)}\n\n`;
    };
    const prependContext = (editor, context) => {
      const prefix = contextBlock(context);
      if (!prefix) return false;
      const current = editorText(editor);
      const clean = current.replace(/^\[Aktif Sekme Bağlamı\][\s\S]*?\n\n/, "");
      const combined = prefix + clean;
      editor.focus();
      if ("value" in editor) {
        const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(editor), "value")?.set;
        if (!setter) return false;
        setter.call(editor, combined);
      } else {
        const range = document.createRange();
        range.selectNodeContents(editor);
        const selection = window.getSelection();
        selection?.removeAllRanges();
        selection?.addRange(range);
        if (!document.execCommand("insertText", false, combined)) return false;
      }
      editor.dispatchEvent(new InputEvent("input", {
        bubbles:true, composed:true, inputType:"insertText", data:combined
      }));
      return combined;
    };
    let bypassSend = false;
    let sending = false;
    const submitWithContext = (event, editor) => {
      if (!window.__DROOTHE_LIVE_TRACKING__ || sending) return;
      const context = window.__DROOTHE_ACTIVE_PAGE_CONTEXT__;
      const expectedPrompt = context && prependContext(editor, context);
      if (!expectedPrompt) {
        event.preventDefault();
        event.stopImmediatePropagation();
        setStatus("Etkin sekme bağlamı alınamadı.");
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      sending = true;
      const send = () => {
        const normalize = (text) => String(text || "").replace(/\s+/g, " ").trim();
        if (normalize(editorText(editor)) !== normalize(expectedPrompt)) {
          setStatus("Bağlam ve mesaj editöre aktarılamadı; gönderim iptal edildi.");
          sending = false;
          return;
        }
        const button = findSendButton();
        if (button) {
          bypassSend = true;
          button.click();
          setTimeout(() => { bypassSend = false; sending = false; }, 0);
        } else {
          editor.dispatchEvent(new KeyboardEvent("keydown", {
            key:"Enter", code:"Enter", bubbles:true, composed:true, cancelable:true
          }));
          sending = false;
        }
      };
      requestAnimationFrame(() => requestAnimationFrame(send));
    };
    document.addEventListener("keydown", (event) => {
      const scratchpadShortcut =
        (event.key === '"' && !event.altKey && !event.ctrlKey && !event.metaKey) ||
        (event.code === "Backquote" && !event.shiftKey && !event.altKey &&
          !event.ctrlKey && !event.metaKey);
      const isTypingTarget = event.composedPath().some((target) =>
        target instanceof Element &&
        target.matches('input, textarea, select, [contenteditable="true"]')
      );
      if (!scratchpadShortcut || isTypingTarget) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      const invoke = window.__TAURI_INTERNALS__?.invoke;
      if (typeof invoke === "function") {
        void invoke("dispatch_browser_shortcut", {
          tabId: "", shortcut: "toggle-scratchpad"
        }).catch((error) => console.error("Scratchpad shortcut failed:", error));
      }
    }, true);
    document.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" || event.shiftKey || !window.__DROOTHE_LIVE_TRACKING__) return;
      const editor = findEditor(event.target, event);
      if (editor) submitWithContext(event, editor);
    }, true);
    document.addEventListener("click", (event) => {
      if (bypassSend || !window.__DROOTHE_LIVE_TRACKING__) return;
      const target = event.target instanceof Element ? event.target : null;
      const button = event.composedPath().find((element) => element instanceof HTMLButtonElement)
        || target?.closest("button");
      if (!button) return;
      const label = [button.getAttribute("aria-label"), button.getAttribute("title"), button.textContent]
        .filter(Boolean).join(" ");
      const send = /send|submit|gönder/i.test(label) || button.querySelector('[data-mat-icon-name="send"],[data-icon="send"]');
      if (!send) return;
      const editor = findEditor(null, event);
      if (editor) submitWithContext(event, editor);
    }, true);
    const savedTracking = sessionStorage.getItem("__DROOTHE_LIVE_TRACKING_ENABLED__") === "true";
    setTrackingUi(window.__DROOTHE_LIVE_TRACKING_ENABLED__ ?? savedTracking);
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", install, {once:true});
  } else {
    install();
  }
})();"#
}

fn refresh_gemini_live_context(app: AppHandle) -> Result<(), String> {
    let state = app.state::<BrowserState>();
    let enabled = *state
        .gemini_live_tracking
        .lock()
        .map_err(|_| "Gemini live tracking state is unavailable.".to_string())?;
    if !enabled {
        return Ok(());
    }

    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone()
        .ok_or_else(|| "No active tab is available for Gemini context.".to_string())?;
    let gemini = app
        .get_webview(GEMINI_PANEL_LABEL)
        .ok_or_else(|| "Open the Gemini panel before enabling live context.".to_string())?;
    if is_internal_active(&state, &active_tab)? {
        *state
            .gemini_live_tracking
            .lock()
            .map_err(|_| "Gemini live tracking state is unavailable.".to_string())? = false;
        set_gemini_tracking_ui(&app, false)?;
        gemini
            .eval("window.__DROOTHE_SET_TRACKING__?.(false); window.__DROOTHE_SET_CONTEXT__?.({unavailable:'Canlı Takip dahili tarayıcı sayfalarında kullanılamaz.'});")
            .map_err(|error| format!("Gemini could not be notified about the internal page: {error}"))?;
        return Ok(());
    }

    let page = app
        .get_webview(&tab_label(&active_tab)?)
        .ok_or_else(|| "The active page webview could not be found.".to_string())?;
    let page_url = page
        .url()
        .map_err(|error| format!("Active page URL could not be read: {error}"))?;
    let script = r#"(() => ({
  title: String(document.title || document.querySelector("title")?.textContent || ""),
  url: String(location.href || document.URL || ""),
  selection: String(window.getSelection()?.toString() || ""),
  text: String(document.body?.innerText || document.documentElement?.innerText || document.body?.textContent || "").slice(0, 8000)
}))()"#;
    let app_handle = app.clone();
    let expected_tab_id = active_tab.clone();
    page.eval_with_callback(script, move |result| {
        let state = app_handle.state::<BrowserState>();
        let still_active = state
            .active_tab
            .lock()
            .map(|active| active.as_deref() == Some(expected_tab_id.as_str()))
            .unwrap_or(false);
        let still_enabled = state
            .gemini_live_tracking
            .lock()
            .map(|enabled| *enabled)
            .unwrap_or(false);
        if !still_active || !still_enabled {
            return;
        }
        let gemini = match app_handle.get_webview(GEMINI_PANEL_LABEL) {
            Some(webview) => webview,
            None => {
                eprintln!("Gemini context update skipped because its panel is closed.");
                return;
            }
        };
        let context = match parse_gemini_page_context_result(&result, &page_url) {
            Ok(context) => context,
            Err(error) => {
                eprintln!("Gemini page context could not be parsed: {error}");
                let message = "Etkin sekme bağlamı alınamadı.";
                match serde_json::to_string(message) {
                    Ok(payload) => {
                        if let Err(error) = gemini.eval(format!(
                            "window.__DROOTHE_SET_CONTEXT__?.({{unavailable:{payload}}});"
                        )) {
                            eprintln!("Gemini context error could not be delivered: {error}");
                        }
                    }
                    Err(error) => {
                        eprintln!("Gemini context error could not be serialized: {error}")
                    }
                }
                set_gemini_share_status(&app_handle, message);
                return;
            }
        };
        let payload = match serde_json::to_string(&context) {
            Ok(payload) => payload,
            Err(error) => {
                eprintln!("Gemini page context could not be serialized: {error}");
                return;
            }
        };
        if let Err(error) = gemini.eval(format!("window.__DROOTHE_SET_CONTEXT__?.({payload});")) {
            eprintln!("Gemini page context could not be delivered: {error}");
        }
    })
    .map_err(|error| format!("Active page context could not be read: {error}"))
}

async fn read_gemini_page_context(
    app: &AppHandle,
    active_tab: &str,
) -> Result<GeminiPageContext, String> {
    let page = app
        .get_webview(&tab_label(active_tab)?)
        .ok_or_else(|| "The active page webview could not be found.".to_string())?;
    let page_url = page
        .url()
        .map_err(|error| format!("Active page URL could not be read: {error}"))?;
    let script = r#"(() => ({
  title: String(document.title || document.querySelector("title")?.textContent || ""),
  url: String(location.href || document.URL || ""),
  selection: String(window.getSelection()?.toString() || ""),
  text: String(document.body?.innerText || document.documentElement?.innerText || document.body?.textContent || "").slice(0, 8000)
}))()"#;
    let (sender, receiver) = std::sync::mpsc::channel();
    page.eval_with_callback(script, move |result| {
        let _ = sender.send(result);
    })
    .map_err(|error| format!("Active page context could not be read: {error}"))?;

    let result = tauri::async_runtime::spawn_blocking(move || {
        receiver.recv_timeout(std::time::Duration::from_secs(5))
    })
    .await
    .map_err(|error| format!("Active page context request failed: {error}"))?
    .map_err(|error| format!("Active page context request timed out: {error}"))?;
    let context = parse_gemini_page_context_result(&result, &page_url)?;

    let state = app.state::<BrowserState>();
    let still_active = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .as_deref()
        == Some(active_tab);
    let still_enabled = *state
        .gemini_live_tracking
        .lock()
        .map_err(|_| "Gemini live tracking state is unavailable.".to_string())?;
    if !still_active || !still_enabled {
        return Err("The active tab changed before its context could be shared.".into());
    }

    Ok(context)
}

#[tauri::command]
async fn sync_gemini_live_context(
    app: AppHandle,
    enabled: bool,
) -> Result<Option<GeminiPageContext>, String> {
    let state = app.state::<BrowserState>();
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone()
        .ok_or_else(|| "No active tab is available for Gemini context.".to_string())?;
    if enabled && is_internal_active(&state, &active_tab)? {
        return Err("Canlı Takip dahili tarayıcı sayfalarında kullanılamaz.".into());
    }
    let gemini = app
        .get_webview(GEMINI_PANEL_LABEL)
        .ok_or_else(|| "Canlı Takip için önce Gemini panelini açın.".to_string())?;
    gemini
        .eval(gemini_sharing_initialization_script())
        .map_err(|error| format!("Gemini page integration could not be installed: {error}"))?;
    let update_state = |value| -> Result<(), String> {
        *state
            .gemini_live_tracking
            .lock()
            .map_err(|_| "Gemini live tracking state is unavailable.".to_string())? = value;
        Ok(())
    };
    update_state(enabled)?;
    set_gemini_tracking_ui(&app, enabled)?;
    if let Err(error) = gemini.eval(format!("window.__DROOTHE_SET_TRACKING__?.({enabled});")) {
        update_state(false)?;
        set_gemini_tracking_ui(&app, false)?;
        return Err(format!(
            "Gemini tracking toggle could not be updated: {error}"
        ));
    }
    let context = if enabled {
        match read_gemini_page_context(&app, &active_tab).await {
            Ok(context) => Some(context),
            Err(error) => {
                update_state(false)?;
                set_gemini_tracking_ui(&app, false)?;
                if let Err(disable_error) = gemini.eval("window.__DROOTHE_SET_TRACKING__?.(false);")
                {
                    eprintln!("Gemini tracking could not be rolled back: {disable_error}");
                }
                return Err(error);
            }
        }
    } else {
        None
    };
    if let Some(context) = &context {
        let payload = serde_json::to_string(context)
            .map_err(|error| format!("Active page context could not be serialized: {error}"))?;
        gemini
            .eval(format!("window.__DROOTHE_SET_CONTEXT__?.({payload});"))
            .map_err(|error| format!("Gemini context could not be updated: {error}"))?;
    }
    Ok(context)
}

#[tauri::command]
fn capture_active_tab_to_gemini(
    app: AppHandle,
    state: State<'_, BrowserState>,
) -> Result<(), String> {
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone()
        .ok_or_else(|| "Ekran görüntüsü için etkin sekme bulunamadı.".to_string())?;
    if is_internal_active(&state, &active_tab)? {
        return Err("Dahili tarayıcı sayfalarının ekran görüntüsü Gemini'ye gönderilemez.".into());
    }
    let tab = app
        .get_webview(&tab_label(&active_tab)?)
        .ok_or_else(|| "Etkin sekme webview'ı bulunamadı.".to_string())?;
    if app.get_webview(GEMINI_PANEL_LABEL).is_none() {
        return Err("Ekran görüntüsü göndermek için önce Gemini panelini açın.".into());
    }

    #[cfg(windows)]
    {
        use base64::Engine;
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
        use windows::{
            core::{Error as WindowsError, HRESULT},
            Win32::{
                Foundation::HGLOBAL,
                System::Com::{
                    StructuredStorage::CreateStreamOnHGlobal, STATFLAG_NONAME, STREAM_SEEK_SET,
                },
            },
        };

        let app_handle = app.clone();
        tab.with_webview(move |platform| unsafe {
            let result = (|| -> windows::core::Result<()> {
                let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
                let controller = platform.controller();
                let core = controller.CoreWebView2()?;
                let callback_stream = SendableIStream::from_stream(stream.clone());
                let callback_app = app_handle.clone();
                let callback = webview2_com::CapturePreviewCompletedHandler::create(Box::new(
                    move |capture_result| {
                        let outcome = (|| -> windows::core::Result<()> {
                            capture_result?;
                            let callback_stream = callback_stream.take();
                            let mut stat = windows::Win32::System::Com::STATSTG::default();
                            callback_stream.Stat(&mut stat, STATFLAG_NONAME)?;
                            if stat.cbSize == 0 || stat.cbSize > 30 * 1024 * 1024 {
                                return Err(WindowsError::new(
                                    HRESULT(0x8007000D_u32 as i32),
                                    "Screenshot is empty or exceeds the 30 MB limit.",
                                ));
                            }
                            callback_stream.Seek(0, STREAM_SEEK_SET, None)?;
                            let mut bytes = vec![0_u8; stat.cbSize as usize];
                            let mut bytes_read = 0_u32;
                            callback_stream
                                .Read(
                                    bytes.as_mut_ptr().cast(),
                                    bytes.len() as u32,
                                    Some(&mut bytes_read),
                                )
                                .ok()?;
                            bytes.truncate(bytes_read as usize);
                            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
                            let payload = serde_json::to_string(&encoded).map_err(|error| {
                                WindowsError::new(HRESULT(0x80004005_u32 as i32), error.to_string())
                            })?;
                            let gemini =
                                callback_app
                                    .get_webview(GEMINI_PANEL_LABEL)
                                    .ok_or_else(|| {
                                        WindowsError::new(
                                            HRESULT(0x80004005_u32 as i32),
                                            "Gemini panel closed before capture finished.",
                                        )
                                    })?;
                            gemini
                                .eval(gemini_sharing_initialization_script())
                                .map_err(|error| {
                                    WindowsError::new(
                                        HRESULT(0x80004005_u32 as i32),
                                        error.to_string(),
                                    )
                                })?;
                            gemini
                                .eval(format!(
                                    "window.__DROOTHE_ATTACH_SCREENSHOT__?.({payload});"
                                ))
                                .map_err(|error| {
                                    WindowsError::new(
                                        HRESULT(0x80004005_u32 as i32),
                                        error.to_string(),
                                    )
                                })?;
                            set_gemini_share_status(
                                &callback_app,
                                "Ekran görüntüsü Gemini'ye eklendi.",
                            );
                            Ok(())
                        })();
                        if let Err(error) = outcome {
                            let message = error.to_string();
                            eprintln!("Active tab screenshot capture failed: {message}");
                            set_gemini_share_status(&callback_app, &message);
                            return Err(error);
                        }
                        Ok(())
                    },
                ));
                core.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &callback,
                )
            })();
            if let Err(error) = result {
                let message = error.to_string();
                eprintln!("Active tab screenshot capture failed: {message}");
                set_gemini_share_status(&app_handle, &message);
            }
        })
        .map_err(|error| format!("WebView2 screenshot could not be scheduled: {error}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (app, tab);
        Err("Active tab screenshots are currently supported on Windows only.".into())
    }
}

fn update_gemini_panel_bounds(
    app: &AppHandle,
    state: &BrowserState,
    open: bool,
    window_width: f64,
    window_height: f64,
) -> Result<(), String> {
    let Some(webview) = app.get_webview(GEMINI_PANEL_LABEL) else {
        return Ok(());
    };
    if !open {
        return webview
            .hide()
            .map_err(|error| format!("Gemini side panel could not be hidden: {error}"));
    }

    let panel_width = current_gemini_panel_width(state, window_width);
    webview
        .set_position(LogicalPosition::new(0.0, toolbar_height(state)))
        .and_then(|_| {
            webview.set_size(LogicalSize::new(
                panel_width,
                (window_height - toolbar_height(state)).max(1.0),
            ))
        })
        .and_then(|_| webview.show())
        .map_err(|error| format!("Gemini side panel bounds could not be updated: {error}"))
}

fn raise_webview(app: &AppHandle, label: &str) -> Result<(), String> {
    if let Some(webview) = app.get_webview(label) {
        webview
            .show()
            .and_then(|_| webview.set_focus())
            .map_err(|error| format!("{label} WebView gösterilemedi veya odaklanamadı: {error}"))?;
    }
    Ok(())
}

fn raise_active_webview(app: &AppHandle, state: &BrowserState) -> Result<(), String> {
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())?
        .clone();
    let internal_tab = state
        .internal_tab
        .lock()
        .map_err(|_| "Dahili sekme durumu kullanılamıyor.".to_string())?
        .clone();
    let Some(active_tab) = active_tab else {
        return Ok(());
    };
    let label = if internal_tab.as_deref() == Some(active_tab.as_str()) {
        "main".to_string()
    } else {
        tab_label(&active_tab)?
    };
    raise_webview(app, &label)
}

fn create_tab_webview(
    app: &AppHandle,
    window: &Window,
    state: &BrowserState,
    tab_id: &str,
    url: Url,
) -> Result<(), String> {
    let label = tab_label(tab_id)?;
    let (x, width, height) = child_webview_dimensions(state, window)?;
    let private_mode = *state
        .private_mode
        .lock()
        .map_err(|_| "Private browsing state is unavailable.".to_string())?;
    let app_handle = app.clone();
    let load_tab_id = tab_id.to_string();
    let title_app_handle = app.clone();
    let title_tab_id = tab_id.to_string();
    let page_load_app_handle = app.clone();
    let download_app_handle = app.clone();
    let shields_app_handle = app.clone();
    let navigation_tab_id = tab_id.to_string();
    let shortcut_script = r#"(() => {
  const tabId = "__TAB_ID__";
  let menuSequence = "";
  document.addEventListener("click", (event) => {
    const anchor = event.target instanceof Element ? event.target.closest("a[href]") : null;
    if (!anchor) return;
    const url = anchor.href;
    let mode;
    if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey) mode = "download";
    else if (event.shiftKey && event.ctrlKey) mode = "foreground";
    else if (event.shiftKey && !event.ctrlKey && !event.metaKey) mode = "window";
    else if (event.ctrlKey || event.metaKey) mode = event.shiftKey ? "foreground" : "background";
    if (!mode) return;
    event.preventDefault();
    event.stopPropagation();
    const invoke = window.__TAURI_INTERNALS__?.invoke;
    if (typeof invoke === "function") {
      void invoke("dispatch_browser_link", { tabId, url, mode })
        .catch((error) => console.error("Browser link action failed:", error));
    }
  }, true);
  document.addEventListener("auxclick", (event) => {
    if (event.button !== 1) return;
    const anchor = event.target instanceof Element ? event.target.closest("a[href]") : null;
    if (!anchor) return;
    event.preventDefault();
    event.stopPropagation();
    const invoke = window.__TAURI_INTERNALS__?.invoke;
    if (typeof invoke === "function") {
      void invoke("dispatch_browser_link", { tabId, url: anchor.href, mode: "background" })
        .catch((error) => console.error("Browser middle-click failed:", error));
    }
  }, true);
  document.addEventListener("keydown", (event) => {
    const key = event.key.toLowerCase();
    const modifier = event.ctrlKey || event.metaKey;
    const target = event.target;
    const isTypingTarget = event.composedPath().some((element) =>
      element instanceof Element &&
      element.matches('input, textarea, select, [contenteditable="true"]')
    ) || (target instanceof Element &&
      target.closest('input, textarea, select, [contenteditable="true"]') !== null);
    const scratchpadShortcut =
      (event.key === '"' && !event.altKey && !event.ctrlKey && !event.metaKey) ||
      (event.code === "Backquote" && !event.shiftKey && !event.altKey &&
        !event.ctrlKey && !event.metaKey);
    let shortcut;
    if (menuSequence === "file" && key === "x") { shortcut = "close-window"; menuSequence = ""; }
    else if (menuSequence === "window" && key === "n") { shortcut = "minimize-window"; menuSequence = ""; }
    else if (menuSequence === "window" && key === "x") { shortcut = "maximize-window"; menuSequence = ""; }
    else if (modifier && event.shiftKey && key === "t") shortcut = "restore-tab";
    else if (modifier && event.shiftKey && key === "n") shortcut = "new-private-window";
    else if (modifier && event.shiftKey && key === "a") shortcut = "tab-search";
    else if (modifier && event.shiftKey && key === "b") shortcut = "bookmarks-bar";
    else if (modifier && event.shiftKey && key === "o") shortcut = "bookmarks-manager";
    else if (modifier && event.shiftKey && key === "w") shortcut = "close-window";
    else if (modifier && event.shiftKey && key === "m") shortcut = "guest-window";
    else if (modifier && event.shiftKey && key === "h") shortcut = "select-tabs";
    else if (modifier && event.shiftKey && key === "delete") shortcut = "clear-data";
    else if (modifier && event.shiftKey && key === "pageup") shortcut = "move-tab-left";
    else if (modifier && event.shiftKey && key === "pagedown") shortcut = "move-tab-right";
    else if (modifier && event.shiftKey && (key === "i" || key === "j")) shortcut = "devtools";
    else if (modifier && event.shiftKey && key === "r") shortcut = "hard-reload";
    else if (event.altKey && !modifier && !event.shiftKey && key === "g") shortcut = "toggle-gemini-panel";
    else if (modifier && !event.shiftKey && key === "t") shortcut = "new-tab";
    else if (modifier && !event.shiftKey && (key === "w" || key === "f4")) shortcut = "close-tab";
    else if (modifier && !event.shiftKey && key === "n") shortcut = "new-window";
    else if (modifier && !event.shiftKey && key === "h") shortcut = "history";
    else if (modifier && !event.shiftKey && key === "j") shortcut = "downloads";
    else if (modifier && !event.shiftKey && key === ",") shortcut = "settings";
    else if (modifier && !event.shiftKey && key === "d") shortcut = "bookmark";
    else if (modifier && !event.shiftKey && key === "f") shortcut = "find";
    else if (modifier && !event.shiftKey && (key === "k" || key === "e" || key === "l")) shortcut = "focus-address";
    else if (modifier && !event.shiftKey && key === "p") shortcut = "print";
    else if (modifier && !event.shiftKey && key === "s") shortcut = "save-page";
    else if (modifier && !event.shiftKey && key === "o") shortcut = "open-file";
    else if (modifier && !event.shiftKey && key === "u") shortcut = "view-source";
    else if (modifier && key === "g") shortcut = event.shiftKey ? "find-previous" : "find-next";
    else if (modifier && (key === "+" || key === "=")) shortcut = "zoom-in";
    else if (modifier && !event.shiftKey && key === "-") shortcut = "zoom-out";
    else if (modifier && !event.shiftKey && key === "0") shortcut = "zoom-reset";
    else if (event.key === "F12") shortcut = "devtools";
    else if (event.key === "F11") shortcut = "fullscreen";
    else if (event.key === "F1") shortcut = "help";
    else if (event.key === "F7") shortcut = "toggle-caret-browsing";
    else if (event.key === "F3") shortcut = event.shiftKey ? "find-previous" : "find-next";
    else if (event.key === "F10") shortcut = "focus-last-toolbar";
    else if (event.shiftKey && event.altKey && key === "t") shortcut = "focus-first-toolbar";
    else if (event.shiftKey && event.altKey && key === "a") shortcut = "focus-inactive-dialog";
    else if (event.shiftKey && event.altKey && key === "n") shortcut = "split-view";
    else if (event.shiftKey && key === "escape") shortcut = "task-manager";
    else if (event.ctrlKey && event.key === "F6") shortcut = "focus-web-content";
    else if (event.key === "F5" && !modifier) shortcut = "reload";
    else if (modifier && !event.shiftKey && key === "r") shortcut = "reload";
    else if (event.key === "F6" && !modifier) shortcut = "focus-address";
    else if (modifier && !event.shiftKey && key === "l") shortcut = "focus-address";
    else if (event.altKey && !modifier && !event.shiftKey && key === "d") shortcut = "focus-address";
    else if (scratchpadShortcut && !isTypingTarget) shortcut = "toggle-scratchpad";
    else if (modifier && key === "tab") shortcut = event.shiftKey ? "previous-tab" : "next-tab";
    else if (modifier && !event.shiftKey && key === "pagedown") shortcut = "next-tab";
    else if (modifier && !event.shiftKey && key === "pageup") shortcut = "previous-tab";
    else if (modifier && !event.shiftKey && /^[1-9]$/.test(event.key)) shortcut = `tab-${event.key}`;
    else if (event.altKey && !modifier && key === "arrowleft") shortcut = "back";
    else if (event.altKey && !modifier && key === "arrowright") shortcut = "forward";
    else if (event.altKey && !modifier && !event.shiftKey && key === "home") shortcut = "home";
    else if (event.altKey && !modifier && !event.shiftKey && key === "f4") shortcut = "close-window";
    else if (event.altKey && !modifier && !event.shiftKey && (key === "f" || key === "e")) { shortcut = "open-menu"; menuSequence = "file"; }
    else if (event.altKey && !modifier && !event.shiftKey && key === "enter") shortcut = "open-address-new-tab";
    else if (modifier && !event.shiftKey && key === "enter") shortcut = "complete-domain";
    else if (event.altKey && !modifier && !event.shiftKey && key === " ") { shortcut = "open-window-menu"; menuSequence = "window"; }
    else if (!modifier && !event.altKey && key === "backspace" && !isTypingTarget) shortcut = "back";
    else if (event.key === "Escape") shortcut = "escape";
    if (!shortcut) return;

    event.preventDefault();
    event.stopPropagation();
    const invoke = window.__TAURI_INTERNALS__?.invoke;
    if (typeof invoke === "function") {
      void invoke("dispatch_browser_shortcut", { tabId, shortcut })
        .catch((error) => console.error("Browser shortcut failed:", error));
    }
  }, true);
})();"#
        .replace("__TAB_ID__", tab_id);
    window
        .add_child(
            WebviewBuilder::new(label, WebviewUrl::External(url))
                .incognito(private_mode)
                .initialization_script(&shortcut_script)
                .initialization_script(&shields_initialization_script(tab_id))
                .on_download(move |_, event| match event {
                    DownloadEvent::Requested { url, .. } => {
                        if !matches!(url.scheme(), "http" | "https") {
                            return true;
                        }

                        let manager_path = match download_app_handle.path().resource_dir() {
                            Ok(resource_dir) => resource_dir.join("ddm-manager.exe"),
                            Err(error) => {
                                eprintln!("DDM resource directory could not be resolved: {error}");
                                return true;
                            }
                        };
                        if !manager_path.is_file() {
                            return true;
                        }

                        let deep_link = ddm_download_link(&url);
                        match std::process::Command::new(manager_path)
                            .arg(deep_link)
                            .spawn()
                        {
                            Ok(_) => false,
                            Err(error) => {
                                eprintln!(
                                    "DDM could not be launched; using the browser download: {error}"
                                );
                                true
                            }
                        }
                    }
                    DownloadEvent::Finished { .. } => true,
                    _ => true,
                })
                .on_navigation(move |url| {
                    let shields_state = shields_app_handle.state::<shields::ShieldsState>();
                    match shields::check_request(
                        &shields_state,
                        url.as_str(),
                        url.as_str(),
                        "document",
                        "GET",
                    ) {
                        Ok(true) => {
                            if let Err(error) = record_shields_block(
                                &shields_app_handle,
                                &shields_state,
                                &navigation_tab_id,
                                1,
                            ) {
                                eprintln!("Blocked navigation could not be recorded: {error}");
                            }
                            false
                        }
                        Ok(false) => {
                            if let Err(error) = shields_app_handle.emit(
                                "tab-navigated",
                                TabNavigation {
                                    tab_id: navigation_tab_id.clone(),
                                    url: url.to_string(),
                                },
                            ) {
                                eprintln!("Tab navigation could not be reported: {error}");
                            }
                            true
                        }
                        Err(error) => {
                            eprintln!("Navigation request could not be checked: {error}");
                            true
                        }
                    }
                })
                .on_document_title_changed(move |_, title| {
                    let _ = title_app_handle.emit(
                        "tab-title-updated",
                        TabTitleUpdated {
                            tab_id: title_tab_id.clone(),
                            title,
                        },
                    );
                })
                .on_page_load(move |_, payload| {
                    let loading = matches!(payload.event(), PageLoadEvent::Started);
                    let _ = app_handle.emit("tab-load-state", format!("{load_tab_id}|{loading}"));
                    if !loading {
                        let state = page_load_app_handle.state::<BrowserState>();
                        let is_active = state
                            .active_tab
                            .lock()
                            .map(|active| active.as_deref() == Some(load_tab_id.as_str()))
                            .unwrap_or(false);
                        let is_tracking = state
                            .gemini_live_tracking
                            .lock()
                            .map(|enabled| *enabled)
                            .unwrap_or(false);
                        if is_active && is_tracking {
                            if let Err(error) =
                                refresh_gemini_live_context(page_load_app_handle.clone())
                            {
                                eprintln!("Gemini live context could not be refreshed after page load: {error}");
                            }
                        }
                    }
                }),
            LogicalPosition::new(x, toolbar_height(state)),
            LogicalSize::new(width, height),
        )
        .map_err(|error| format!("Sekme webview'ı oluşturulamadı: {error}"))?;
    Ok(())
}

fn shields_initialization_script(tab_id: &str) -> String {
    r#"(() => {
  const tabId = "__TAB_ID__";
  const invoke = window.__TAURI_INTERNALS__?.invoke;
  if (typeof invoke !== "function") return;
  const nativeInvoke = (command, args) => invoke(command, args);
  const isHttpUrl = (value) => /^https?:\/\//i.test(String(value));
  const resolveUrl = (value) => new URL(String(value), window.location.href).href;

  const installYouTubeAdFallback = async () => {
    const host = window.location.hostname.toLowerCase();
    if (host !== "youtube.com" && !host.endsWith(".youtube.com")) return;

    const status = await nativeInvoke("get_shields_status", {
      tabId,
      url: window.location.href
    });
    if (!status.enabled || !status.siteEnabled) return;

    const cleanPlayerAds = (value) => {
      if (!value || typeof value !== "object") return value;
      delete value.adPlacements;
      delete value.playerAds;
      delete value.adSlots;
      for (const key of Object.keys(value)) cleanPlayerAds(value[key]);
      return value;
    };
    const nativeParse = JSON.parse;
    JSON.parse = function(text, reviver) {
      return cleanPlayerAds(nativeParse.call(this, text, reviver));
    };
    if (typeof Response !== "undefined") {
      const nativeJson = Response.prototype.json;
      Response.prototype.json = function() {
        return nativeJson.call(this).then(cleanPlayerAds);
      };
    }

    let pausedByShields = false;
    let originalPlaybackRate = 1;
    let originalMuted = false;
    const skipAds = () => {
      const player = document.getElementById("movie_player");
      const video = document.querySelector("video.html5-main-video");
      if (!player || !video) return;

      if (player.classList.contains("ad-showing")) {
        if (!pausedByShields) {
          originalPlaybackRate = Number.isFinite(video.playbackRate) ? video.playbackRate : 1;
          originalMuted = video.muted;
          pausedByShields = true;
        }
        video.muted = true;
        video.playbackRate = 16;
        const skipButton = document.querySelector(
          ".ytp-skip-ad-button, .ytp-ad-skip-button, button.ytp-ad-skip-button-modern"
        );
        if (skipButton instanceof HTMLElement) skipButton.click();
        void video.play().catch(() => {});
      } else {
        if (pausedByShields) {
          video.muted = originalMuted;
          video.playbackRate = originalPlaybackRate || 1;
          pausedByShields = false;
        }
      }
    };

    let observer = null;
    const start = () => {
      if (observer) observer.disconnect();
      observer = new MutationObserver(skipAds);
      observer.observe(document.documentElement || document, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ["class"]
      });
      window.setInterval(skipAds, 250);
    };
    if (document.documentElement) start();
    else document.addEventListener("DOMContentLoaded", start, { once: true });
  };
  void installYouTubeAdFallback().catch((error) => {
    console.error("Droothe Shields YouTube fallback failed:", error);
  });

  const checkRequest = (url, requestType, method) => {
    const absoluteUrl = resolveUrl(url);
    if (!isHttpUrl(absoluteUrl)) return Promise.resolve(false);
    return nativeInvoke("check_network_request", {
      tabId,
      sourceUrl: window.location.href,
      requestUrl: absoluteUrl,
      requestType,
      method: method || "GET"
    });
  };

  const nativeFetch = window.fetch;
  window.fetch = function(input, init) {
    const url = resolveUrl(typeof input === "string" || input instanceof URL ? input : input.url);
    const method = init?.method || (input instanceof Request ? input.method : "GET");
    if (!isHttpUrl(url)) return nativeFetch.apply(this, arguments);
    return checkRequest(url, "fetch", method).then(
      (blocked) => blocked
        ? new Response(null, { status: 204, statusText: "Blocked by Droothe Shields" })
        : nativeFetch.apply(this, arguments),
      (error) => {
        console.error("Droothe Shields request check failed:", error);
        return nativeFetch.apply(this, arguments);
      }
    );
  };

  const xhr = XMLHttpRequest.prototype;
  const nativeOpen = xhr.open;
  const nativeSend = xhr.send;
  xhr.open = function(method, url, async) {
    this.__drootheUrl = resolveUrl(url);
    this.__drootheMethod = String(method || "GET");
    this.__drootheAsync = async !== false;
    return nativeOpen.apply(this, arguments);
  };
  xhr.send = function() {
    if (!this.__drootheAsync || !isHttpUrl(this.__drootheUrl)) {
      return nativeSend.apply(this, arguments);
    }
    const request = this;
    const args = arguments;
    void checkRequest(request.__drootheUrl, "xmlhttprequest", request.__drootheMethod).then(
      (blocked) => {
        if (blocked) request.abort();
        else nativeSend.apply(request, args);
      },
      (error) => {
        console.error("Droothe Shields XHR check failed:", error);
        nativeSend.apply(request, args);
      }
    );
  };

  const nativeAppendChild = Node.prototype.appendChild;
  const nativeInsertBefore = Node.prototype.insertBefore;
  const insertScript = (parent, script, reference, insert) => {
    const source = script.src;
    if (!(script instanceof HTMLScriptElement) || !source || !isHttpUrl(source)) {
      return insert.call(parent, script, reference);
    }
    if (script.__drootheChecked === source) return insert.call(parent, script, reference);
    script.__drootheChecked = source;
    void checkRequest(source, "script", "GET").then(
      (blocked) => {
        if (blocked) {
          script.dispatchEvent(new Event("error"));
          return;
        }
        insert.call(parent, script, reference);
      },
      (error) => {
        console.error("Droothe Shields script check failed:", error);
        insert.call(parent, script, reference);
      }
    );
    return script;
  };
  Node.prototype.appendChild = function(child) {
    if (child instanceof HTMLScriptElement && child.src && isHttpUrl(child.src)) {
      return insertScript(this, child, null, nativeAppendChild);
    }
    return nativeAppendChild.call(this, child);
  };
  Node.prototype.insertBefore = function(child, reference) {
    if (child instanceof HTMLScriptElement && child.src && isHttpUrl(child.src)) {
      return insertScript(this, child, reference, nativeInsertBefore);
    }
    return nativeInsertBefore.call(this, child, reference);
  };

  const commonSelectors = [
    "ins.adsbygoogle",
    "iframe[src*=\"doubleclick\"]",
    "iframe[src*=\"googlesyndication\"]",
    "iframe[id*=\"google_ads\"]",
    "[data-ad-slot]",
    "[data-google-query-id]",
    "[data-ad-client]",
    "[data-ad-region]",
    "[id^=\"google_ads\"]",
    "[id^=\"div-gpt-ad\"]",
    ".adsbygoogle",
    ".ad-banner",
    ".advertisement",
    "[aria-label=\"Advertisement\"]",
    "[class*=\"reklam\"]",
    "[id*=\"reklam\"]",
    "[class*=\"ad-\"]",
    "[class*=\"ads-\"]",
    "[id*=\"ad-\"]",
    "[class*=\"banner-ad\"]",
    ".ytp-ad-overlay-container",
    ".ytp-ad-text",
    ".ytp-ad-module",
    "ytd-enforcement-message-view-model",
    "yt-mealbar-promo-renderer"
  ];
  const installCosmetics = async () => {
    try {
      const status = await nativeInvoke("get_shields_status", {
        tabId,
        url: window.location.href
      });
      if (!status.enabled || !status.siteEnabled) return;
      const payload = await nativeInvoke("get_cosmetic_filters", {
        url: window.location.href
      });
      const selectors = Array.from(new Set([
        ...payload.hideSelectors,
        ...payload.styleSelectors,
        ...commonSelectors
      ]));
      const cosmeticRecordedElements = new WeakSet();
      let observer = null;
      let debounceTimer = 0;
      let rafId = 0;

      const hasRealContent = (element) => {
        if (!(element instanceof HTMLElement)) return false;
        if (element.dataset.drootheShieldAd === "1") return false;
        if (element.textContent && element.textContent.trim().length > 0) return true;
        return Boolean(element.querySelector("img, picture, video, canvas, svg, main, article"));
      };

      const collapseAdSlot = (element) => {
        if (!(element instanceof HTMLElement) && !(element instanceof SVGElement)) return;
        if (!cosmeticRecordedElements.has(element)) {
          cosmeticRecordedElements.add(element);
          void nativeInvoke("record_blocked_request", { tabId, count: 1 }).catch(() => {});
        }
        element.dataset.drootheShieldAd = "1";
        element.style.setProperty("display", "none", "important");
        element.style.setProperty("visibility", "hidden", "important");
        element.style.setProperty("height", "0", "important");
        element.style.setProperty("min-height", "0", "important");
        element.style.setProperty("max-height", "0", "important");
        element.style.setProperty("margin", "0", "important");
        element.style.setProperty("padding", "0", "important");
        element.style.setProperty("border", "none", "important");
        element.style.setProperty("overflow", "hidden", "important");
        element.setAttribute("aria-hidden", "true");

        let parent = element.parentElement;
        for (let depth = 0; parent && depth < 5; depth += 1) {
          const marker = [
            parent.id,
            parent.getAttribute("class") || "",
            parent.getAttribute("data-ad-slot") || "",
            parent.getAttribute("data-ad-region") || ""
          ].join(" ").toLowerCase();
          const wrapperLooksAd = /(?:^|[-_])(ad|ads|advert|sponsor|reklam)(?:[-_]|\b)/.test(marker) ||
            /adsbygoogle|google_ads|data-ad-slot|ad-slot|banner-ad|reklam/.test(marker);
          if (wrapperLooksAd) {
            const meaningfulChildren = Array.from(parent.children).filter((child) =>
              child instanceof HTMLElement && child.dataset.drootheShieldAd !== "1"
            );
            if (meaningfulChildren.length === 0 ||
              meaningfulChildren.every((child) => !hasRealContent(child))) {
              collapseAdSlot(parent);
            }
            break;
          }
          parent = parent.parentElement;
        }
      };

      const applyCosmetics = () => {
        const root = document.head || document.documentElement;
        if (!root) return;
        let style = document.getElementById("droothe-shields-cosmetic");
        if (!style) {
          style = document.createElement("style");
          style.id = "droothe-shields-cosmetic";
          root.appendChild(style);
        }
        const css = selectors.map((selector) =>
          `${selector}{display:none!important;visibility:hidden!important;height:0!important;min-height:0!important;max-height:0!important;margin:0!important;padding:0!important;border:none!important;overflow:hidden!important}`
        ).join("\n");
        if (style.textContent !== css) style.textContent = css;

        for (const selector of selectors) {
          let elements;
          try {
            elements = document.querySelectorAll(selector);
          } catch {
            continue;
          }
          elements.forEach(collapseAdSlot);
        }

        document.querySelectorAll(
          "iframe[src*=\"doubleclick\"],iframe[src*=\"googlesyndication\"],iframe[id*=\"google_ads\"],ins.adsbygoogle"
        ).forEach(collapseAdSlot);

        document.querySelectorAll("iframe").forEach((iframe) => {
          const src = String(iframe.getAttribute("src") || "").trim();
          if (!src || iframe.dataset.drootheShieldBlocked === "1") {
            collapseAdSlot(iframe);
          }
        });

        const wrapperSelectors = [
          "[class*=\"ad-\"]",
          "[class*=\"ads-\"]",
          "[class*=\"reklam\"]",
          "[id*=\"ad-\"]",
          "[class*=\"banner-ad\"]"
        ].join(",");
        document.querySelectorAll(wrapperSelectors).forEach((wrapper) => {
          if (!wrapper.dataset.drootheShieldAd &&
            !Array.from(wrapper.children).some((child) =>
              child instanceof HTMLElement &&
              child.dataset.drootheShieldAd !== "1" &&
              hasRealContent(child)
            )) {
            collapseAdSlot(wrapper);
          }
        });

        document.querySelectorAll(
          "img[src],iframe[src],video[src],audio[src],source[src],link[href]"
        ).forEach((element) => {
          if (element.__drootheShieldResourceChecked) return;
          element.__drootheShieldResourceChecked = true;
          const url = element.src || element.href;
          if (!url || !isHttpUrl(url)) return;
          const type = element.tagName === "LINK" ? "image" : element.tagName.toLowerCase();
          void checkRequest(url, type, "GET").then((blocked) => {
            if (blocked) {
              element.dataset.drootheShieldBlocked = "1";
              collapseAdSlot(element);
            }
          }).catch(() => {});
        });

        if (payload.injectedScript && !document.getElementById("droothe-shields-scriptlet")) {
          const script = document.createElement("script");
          script.id = "droothe-shields-scriptlet";
          script.textContent = payload.injectedScript;
          root.appendChild(script);
        }
      };

      const scheduleCosmetics = () => {
        clearTimeout(debounceTimer);
        debounceTimer = window.setTimeout(() => {
          if (rafId) cancelAnimationFrame(rafId);
          rafId = requestAnimationFrame(applyCosmetics);
        }, 80);
      };

      applyCosmetics();
      observer = new MutationObserver(scheduleCosmetics);
      if (document.documentElement) {
        observer.observe(document.documentElement, {
          childList: true,
          subtree: true,
          attributes: true,
          attributeFilter: ["src", "href", "class", "id", "style"]
        });
      }
    } catch (error) {
      console.error("Droothe Shields cosmetic filtering failed:", error);
    }
  };
  void installCosmetics();
})();"#
        .replace("__TAB_ID__", tab_id)
}

fn record_shields_block(
    app: &AppHandle,
    state: &shields::ShieldsState,
    tab_id: &str,
    count: u32,
) -> Result<u32, String> {
    let blocked_count = shields::record_blocked(state, tab_id, count)?;
    let _ = app.emit(
        "shields-status-updated",
        ShieldsStatusUpdated {
            tab_id: tab_id.to_string(),
            blocked_count,
        },
    );
    Ok(blocked_count)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ShieldsStatusUpdated {
    tab_id: String,
    blocked_count: u32,
}

#[tauri::command]
fn export_all_cookies(app: AppHandle) -> Result<Vec<SerializableCookie>, String> {
    let mut cookies = Vec::new();
    for (label, webview) in app.webviews() {
        if !label.starts_with("tab-") {
            continue;
        }
        let webview_cookies = webview
            .cookies()
            .map_err(|error| format!("Çerezler okunamadı: {error}"))?;
        for cookie in webview_cookies {
            let same_site = match cookie.same_site() {
                Some(cookie::SameSite::Strict) => "Strict",
                Some(cookie::SameSite::Lax) => "Lax",
                Some(cookie::SameSite::None) => "None",
                None => "None",
            };
            cookies.push(SerializableCookie {
                name: cookie.name().to_string(),
                value: cookie.value().to_string(),
                domain: cookie.domain().unwrap_or_default().to_string(),
                path: cookie.path().unwrap_or("/").to_string(),
                secure: cookie.secure().unwrap_or(false),
                http_only: cookie.http_only().unwrap_or(false),
                same_site: same_site.to_string(),
                expires: cookie
                    .expires_datetime()
                    .map(|value| value.unix_timestamp()),
            });
        }
    }

    cookies.sort_by(|left, right| {
        (&left.domain, &left.path, &left.name).cmp(&(&right.domain, &right.path, &right.name))
    });
    cookies.dedup_by(|left, right| {
        left.name == right.name
            && left.value == right.value
            && left.domain == right.domain
            && left.path == right.path
    });
    Ok(cookies)
}

fn apply_cookies_to_webviews(
    app: &AppHandle,
    cookies: &[SerializableCookie],
) -> Result<(usize, usize), String> {
    let webviews = app.webviews();
    let Some(webview) = webviews.into_values().next() else {
        return Err("Aktif WebView bulunamadı.".into());
    };

    let mut imported = 0usize;
    let mut skipped = 0usize;

    for item in cookies {
        if item.name.is_empty() || item.domain.is_empty() {
            skipped += 1;
            continue;
        }
        let same_site = match item.same_site.as_str() {
            "Strict" => cookie::SameSite::Strict,
            "Lax" => cookie::SameSite::Lax,
            _ => cookie::SameSite::None,
        };
        let mut builder = cookie::CookieBuilder::new(item.name.clone(), item.value.clone())
            .domain(item.domain.clone())
            .path(item.path.clone())
            .secure(item.secure)
            .http_only(item.http_only)
            .same_site(same_site);
        if let Some(expires) = item.expires {
            if let Ok(datetime) = cookie::time::OffsetDateTime::from_unix_timestamp(expires) {
                builder = builder.expires(cookie::Expiration::DateTime(datetime));
            }
        }
        if webview.set_cookie(builder.build()).is_ok() {
            imported += 1;
        } else {
            skipped += 1;
        }
    }

    Ok((imported, skipped))
}

#[tauri::command]
fn import_all_cookies(app: AppHandle, cookies: Vec<SerializableCookie>) -> Result<(), String> {
    apply_cookies_to_webviews(&app, &cookies)?;
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserImportResponse {
    browser_name: String,
    profile_name: String,
    bookmarks: Vec<importer::ImportedBookmark>,
    passwords: Vec<importer::ImportedPassword>,
    history: Vec<importer::ImportedHistoryItem>,
    cookies_imported: usize,
    cookies_skipped: usize,
    cookies_app_bound: usize,
    passwords_app_bound: usize,
    warnings: Vec<String>,
}

#[tauri::command]
fn detect_installed_browsers() -> Vec<importer::DetectedBrowser> {
    importer::detect_browsers()
}

#[tauri::command]
fn import_browser_data(
    app: AppHandle,
    request: importer::ImportRequest,
) -> Result<BrowserImportResponse, String> {
    let mut outcome = importer::run_import(&request);
    let mut cookies_imported = 0usize;
    let mut cookies_skipped = 0usize;

    if request.import_cookies && !outcome.cookies.is_empty() {
        match apply_cookies_to_webviews(&app, &outcome.cookies) {
            Ok((imported, skipped)) => {
                cookies_imported = imported;
                cookies_skipped = skipped;
            }
            Err(err) => {
                outcome
                    .warnings
                    .push(format!("Çerezler WebView'a yazılamadı: {err}"));
            }
        }
    }

    Ok(BrowserImportResponse {
        browser_name: outcome.browser_name,
        profile_name: outcome.profile_name,
        bookmarks: outcome.bookmarks,
        passwords: outcome.passwords,
        history: outcome.history,
        cookies_imported,
        cookies_skipped,
        cookies_app_bound: outcome.cookies_app_bound,
        passwords_app_bound: outcome.passwords_app_bound,
        warnings: outcome.warnings,
    })
}

#[tauri::command]
fn get_shields_status(
    state: State<'_, shields::ShieldsState>,
    tab_id: String,
    url: String,
) -> Result<shields::ShieldsStatus, String> {
    tab_label(&tab_id)?;
    shields::get_status(&state, &tab_id, &url)
}

#[tauri::command]
fn toggle_site_shields(
    state: State<'_, shields::ShieldsState>,
    tab_id: String,
    url: String,
) -> Result<shields::ShieldsStatus, String> {
    tab_label(&tab_id)?;
    shields::toggle_site(&state, &tab_id, &url)
}

#[tauri::command]
fn get_cosmetic_resources(
    state: State<'_, shields::ShieldsState>,
    url: String,
) -> Result<shields::CosmeticPayload, String> {
    shields::cosmetic_resources(&state, &url)
}

#[tauri::command]
fn get_cosmetic_filters(
    state: State<'_, shields::ShieldsState>,
    url: String,
) -> Result<shields::CosmeticPayload, String> {
    shields::cosmetic_resources(&state, &url)
}

#[tauri::command]
fn refresh_shields_filters(
    app: AppHandle,
    state: State<'_, shields::ShieldsState>,
) -> Result<usize, String> {
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("Shields cache directory could not be resolved: {error}"))?;
    shields::refresh_filter_lists(&state, &cache_dir)
}

#[tauri::command]
fn check_network_request(
    app: AppHandle,
    state: State<'_, shields::ShieldsState>,
    tab_id: String,
    source_url: String,
    request_url: String,
    request_type: String,
    method: String,
) -> Result<bool, String> {
    tab_label(&tab_id)?;
    let blocked =
        shields::check_request(&state, &source_url, &request_url, &request_type, &method)?;
    if blocked {
        record_shields_block(&app, &state, &tab_id, 1)?;
    }
    Ok(blocked)
}

#[tauri::command]
fn record_blocked_request(
    app: AppHandle,
    state: State<'_, shields::ShieldsState>,
    tab_id: String,
    count: u32,
) -> Result<u32, String> {
    tab_label(&tab_id)?;
    record_shields_block(&app, &state, &tab_id, count)
}

#[tauri::command]
fn dispatch_browser_shortcut(
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
    shortcut: String,
) -> Result<(), String> {
    let valid_shortcut = matches!(
        shortcut.as_str(),
        "new-tab"
            | "new-window"
            | "new-private-window"
            | "guest-window"
            | "close-tab"
            | "close-window"
            | "minimize-window"
            | "maximize-window"
            | "restore-tab"
            | "reload"
            | "hard-reload"
            | "focus-address"
            | "history"
            | "downloads"
            | "bookmark"
            | "find"
            | "find-next"
            | "find-previous"
            | "print"
            | "save-page"
            | "toggle-caret-browsing"
            | "bookmarks-bar"
            | "bookmarks-manager"
            | "tab-search"
            | "open-file"
            | "open-address-new-tab"
            | "view-source"
            | "open-window-menu"
            | "complete-domain"
            | "select-tabs"
            | "move-tab-left"
            | "move-tab-right"
            | "clear-data"
            | "home"
            | "open-menu"
            | "task-manager"
            | "help"
            | "split-view"
            | "focus-first-toolbar"
            | "focus-last-toolbar"
            | "focus-inactive-dialog"
            | "focus-web-content"
            | "escape"
            | "back"
            | "forward"
            | "zoom-in"
            | "zoom-out"
            | "zoom-reset"
            | "fullscreen"
            | "devtools"
            | "toggle-scratchpad"
            | "toggle-gemini-panel"
            | "settings"
            | "next-tab"
            | "previous-tab"
            | "tab-1"
            | "tab-2"
            | "tab-3"
            | "tab-4"
            | "tab-5"
            | "tab-6"
            | "tab-7"
            | "tab-8"
            | "tab-9"
    );
    if !valid_shortcut {
        return Err("Geçersiz tarayıcı kısayolu.".into());
    }

    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())?
        .clone();
    let use_active_tab_id = shortcut == "toggle-gemini-panel"
        || (tab_id.is_empty() && matches!(shortcut.as_str(), "toggle-scratchpad" | "settings"));
    if !use_active_tab_id && active_tab.as_deref() != Some(tab_id.as_str()) {
        return Ok(());
    }
    let tab_id = if use_active_tab_id {
        active_tab.unwrap_or_default()
    } else {
        tab_id
    };
    if matches!(
        shortcut.as_str(),
        "focus-address" | "find" | "toggle-gemini-panel" | "settings"
    ) {
        if let Some(main_webview) = app.get_webview("main") {
            main_webview
                .set_focus()
                .map_err(|error| format!("Could not focus browser controls: {error}"))?;
        }
    }
    app.emit(
        "browser-shortcut",
        BrowserShortcutEvent { tab_id, shortcut },
    )
    .map_err(|error| format!("Tarayıcı kısayolu gönderilemedi: {error}"))
}

#[tauri::command]
fn dispatch_browser_link(
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
    url: String,
    mode: String,
) -> Result<(), String> {
    tab_label(&tab_id)?;
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())?
        .clone();
    if active_tab.as_deref() != Some(tab_id.as_str()) {
        return Ok(());
    }
    let parsed = parse_web_url(&url)?;
    if !matches!(
        mode.as_str(),
        "background" | "foreground" | "window" | "download"
    ) {
        return Err("Geçersiz bağlantı açma modu.".into());
    }
    app.emit(
        "browser-link",
        BrowserLinkEvent {
            url: parsed.to_string(),
            mode,
        },
    )
    .map_err(|error| format!("Bağlantı açma isteği gönderilemedi: {error}"))
}

fn is_internal_active(state: &BrowserState, tab_id: &str) -> Result<bool, String> {
    Ok(state
        .internal_tab
        .lock()
        .map_err(|_| "Internal tab state is unavailable.".to_string())?
        .as_deref()
        == Some(tab_id))
}

fn active_webview_for_tab(
    app: &AppHandle,
    state: &BrowserState,
    tab_id: &str,
) -> Result<tauri::Webview, String> {
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone();
    if active_tab.as_deref() != Some(tab_id) {
        return Err("The requested tab is not active.".into());
    }
    let label = if is_internal_active(state, tab_id)? {
        "main".to_string()
    } else {
        tab_label(tab_id)?
    };
    app.get_webview(&label)
        .ok_or_else(|| "The active page webview could not be found.".to_string())
}

#[tauri::command]
fn focus_active_webview(app: AppHandle, state: State<'_, BrowserState>) -> Result<(), String> {
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone();
    let Some(active_tab) = active_tab else {
        return Ok(());
    };
    let label = if is_internal_active(&state, &active_tab)? {
        "main".to_string()
    } else {
        tab_label(&active_tab)?
    };
    app.get_webview(&label)
        .ok_or_else(|| "The active page webview could not be found.".to_string())?
        .set_focus()
        .map_err(|error| format!("Could not focus the active page: {error}"))
}

#[tauri::command]
fn open_find_bar(
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
) -> Result<(), String> {
    let webview = active_webview_for_tab(&app, &state, &tab_id)?;
    let script = r#"(() => {
  const id = "__droothe_find_bar";
  const existing = document.getElementById(id);
  if (existing?.__drootheFindInput) {
    existing.__drootheFindInput.focus();
    existing.__drootheFindInput.select();
    return;
  }
  const host = document.createElement("div");
  host.id = id;
  host.style.cssText = "position:fixed;right:16px;top:12px;z-index:2147483647";
  const shadow = host.attachShadow({mode:"closed"});
  shadow.innerHTML = `<style>
    *{box-sizing:border-box;font:12px system-ui,sans-serif}
    .bar{display:flex;align-items:center;gap:6px;padding:8px;background:#18202c;color:#eee;border:1px solid #465267;border-radius:8px;box-shadow:0 6px 24px #0008}
    input{width:220px;padding:7px 8px;color:#fff;background:#101722;border:1px solid #465267;border-radius:5px;outline:none}
    button{padding:6px 8px;color:#eee;background:#263449;border:0;border-radius:5px;cursor:pointer}
    button:hover{background:#374a64}
  </style><div class="bar"><input aria-label="Find in page" placeholder="Find in page"><button data-dir="back" aria-label="Previous match">↑</button><button data-dir="forward" aria-label="Next match">↓</button><button data-close aria-label="Close find">×</button></div>`;
  const input = shadow.querySelector("input");
  host.__drootheFindInput = input;
  const search = (backward = false) => {
    window.__drootheFindQuery = input.value;
    if (input.value) window.find(input.value, false, backward, true, false, true, false);
  };
  input.addEventListener("input", () => search());
  shadow.querySelector('[data-dir="back"]').addEventListener("click", () => search(true));
  shadow.querySelector('[data-dir="forward"]').addEventListener("click", () => search());
  const close = () => host.remove();
  shadow.querySelector("[data-close]").addEventListener("click", close);
  shadow.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); close(); }
    if (event.key === "Enter") { event.preventDefault(); event.stopPropagation(); search(event.shiftKey); }
  });
  document.documentElement.appendChild(host);
  input.focus();
})();"#;
    webview
        .eval(script)
        .and_then(|_| webview.set_focus())
        .map_err(|error| format!("Could not open find in page: {error}"))
}

#[tauri::command]
fn escape_page_action(
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
) -> Result<(), String> {
    let webview = active_webview_for_tab(&app, &state, &tab_id)?;
    webview
        .eval(
            r#"(() => {
  const findBar = document.getElementById("__droothe_find_bar");
  if (findBar) findBar.remove();
  else window.stop();
})();"#,
        )
        .map_err(|error| format!("Escape action failed: {error}"))
}

#[tauri::command]
fn toggle_devtools(app: AppHandle, state: State<'_, BrowserState>) -> Result<(), String> {
    let tab_id = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone();
    let webview = if let Some(tab_id) = tab_id {
        let label = if is_internal_active(&state, &tab_id)? {
            "main".to_string()
        } else {
            tab_label(&tab_id)?
        };
        app.get_webview(&label)
            .ok_or_else(|| "The active webview could not be found.".to_string())?
    } else {
        app.get_webview("main")
            .ok_or_else(|| "The main webview could not be found.".to_string())?
    };
    let mut is_open = state
        .devtools_open
        .lock()
        .map_err(|_| "DevTools state is unavailable.".to_string())?;
    if *is_open {
        webview.close_devtools();
    } else {
        webview.open_devtools();
    }
    *is_open = !*is_open;
    Ok(())
}

#[tauri::command]
fn toggle_fullscreen(window: Window) -> Result<(), String> {
    let is_fullscreen = window
        .is_fullscreen()
        .map_err(|error| format!("Could not read fullscreen state: {error}"))?;
    window
        .set_fullscreen(!is_fullscreen)
        .map_err(|error| format!("Could not toggle fullscreen: {error}"))
}

#[tauri::command]
fn new_browser_window() -> Result<(), String> {
    spawn_browser_window(false)
}

#[tauri::command]
fn new_private_browser_window() -> Result<(), String> {
    spawn_browser_window(true)
}

fn spawn_browser_window(private_mode: bool) -> Result<(), String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate the browser executable: {error}"))?;
    let mut command = std::process::Command::new(executable);
    if private_mode {
        command.arg("--incognito");
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open a new browser window: {error}"))
}

#[tauri::command]
fn is_private_mode(state: State<'_, BrowserState>) -> Result<bool, String> {
    state
        .private_mode
        .lock()
        .map(|private_mode| *private_mode)
        .map_err(|_| "Private browsing state is unavailable.".into())
}

#[tauri::command]
fn open_downloads(app: AppHandle) -> Result<(), String> {
    let manager = app
        .path()
        .resource_dir()
        .map_err(|error| format!("Could not locate the downloads manager: {error}"))?
        .join("ddm-manager.exe");
    if !manager.is_file() {
        return Err("The bundled downloads manager was not found.".into());
    }
    std::process::Command::new(manager)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open downloads: {error}"))
}

#[tauri::command]
fn win_minimize(window: Window) -> Result<(), String> {
    window.minimize().map_err(|error| error.to_string())
}

#[tauri::command]
fn win_toggle_maximize(window: Window) -> Result<(), String> {
    let maximized = window.is_maximized().map_err(|error| error.to_string())?;
    let result = if maximized {
        window.unmaximize()
    } else {
        window.maximize()
    };
    result.map_err(|error| error.to_string())
}

#[tauri::command]
fn win_close(window: Window) -> Result<(), String> {
    window.close().map_err(|error| error.to_string())
}

fn show_internal_tab(
    app: &AppHandle,
    window: &Window,
    state: &BrowserState,
    tab_id: &str,
    previous_active: Option<String>,
) -> Result<(), String> {
    let label = tab_label(tab_id)?;
    if let Some(webview) = app.get_webview(&label) {
        webview
            .hide()
            .map_err(|error| format!("Sekme gizlenemedi: {error}"))?;
    }
    if let Some(previous_id) = previous_active {
        if previous_id != tab_id {
            if let Ok(label) = tab_label(&previous_id) {
                if let Some(webview) = app.get_webview(&label) {
                    webview
                        .hide()
                        .map_err(|error| format!("Önceki sekme gizlenemedi: {error}"))?;
                }
            }
        }
    }

    let (width, height) = logical_window_dimensions(window)?;
    let scratchpad_open = *state
        .scratchpad_open
        .lock()
        .map_err(|_| "Scratchpad durumu kullanılamıyor.".to_string())?;
    let gemini_panel_open = *state
        .gemini_panel_open
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())?;
    let right_panel_open = *state
        .right_panel_open
        .lock()
        .map_err(|_| "Right panel state is unavailable.".to_string())?;

    sync_main_webview_geometry(
        app,
        true,
        scratchpad_open,
        gemini_panel_open,
        right_panel_open,
        toolbar_height(state),
        width,
        height,
    )?;
    set_active_tab(state, tab_id.to_string(), true)?;
    raise_active_webview(app, state)?;
    if let Err(error) = refresh_gemini_live_context(app.clone()) {
        eprintln!("Gemini live context could not be updated for the internal page: {error}");
    }
    if gemini_panel_open {
        sync_gemini_panel_webview(app, window, state, true, false)?;
    }
    Ok(())
}

fn update_webview_bounds(
    app: &AppHandle,
    state: &BrowserState,
    tab_id: Option<String>,
    is_internal: bool,
    scratchpad_open: bool,
    gemini_panel_open: bool,
    right_panel_open: bool,
    physical_size: PhysicalSize<u32>,
    scale_factor: f64,
) {
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return;
    }
    let window_width = f64::from(physical_size.width) / scale_factor;
    let panel_width = current_gemini_panel_width(state, window_width);
    if let Ok(mut stored_width) = state.gemini_panel_width.lock() {
        *stored_width = panel_width;
    }
    if let Err(error) = app.emit("gemini-panel-width-updated", panel_width) {
        eprintln!("Gemini panel width could not be emitted: {error}");
    }
    let left_offset = if gemini_panel_open { panel_width } else { 0.0 };
    let scratchpad_offset = if scratchpad_open {
        SCRATCHPAD_WIDTH
    } else {
        0.0
    };
    let right_panel_offset = if right_panel_open {
        GEMINI_PANEL_WIDTH
    } else {
        0.0
    };
    let child_width =
        (window_width - left_offset - scratchpad_offset - right_panel_offset).max(200.0);
    let window_height = f64::from(physical_size.height) / scale_factor;
    let toolbar_height = toolbar_height(state);
    let height = (window_height - toolbar_height).max(1.0);

    let _ = sync_main_webview_geometry(
        app,
        is_internal,
        scratchpad_open,
        gemini_panel_open,
        right_panel_open,
        toolbar_height,
        window_width,
        window_height,
    );

    if let Err(error) =
        update_gemini_panel_bounds(app, state, gemini_panel_open, window_width, window_height)
    {
        eprintln!("{error}");
    }
    if let Some(window) = app.get_window("main") {
        if let Err(error) = sync_gemini_resizer_webview(app, &window, state, gemini_panel_open) {
            eprintln!("{error}");
        }
    }

    if !is_internal {
        if let Some(tab_id) = tab_id {
            if let Ok(label) = tab_label(&tab_id) {
                if let Some(webview) = app.get_webview(&label) {
                    let _ = webview
                        .set_position(LogicalPosition::new(left_offset, toolbar_height))
                        .and_then(|_| webview.set_size(LogicalSize::new(child_width, height)));
                }
            }
        }
    }
}

#[tauri::command]
fn history_tab(
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
    action: String,
) -> Result<(), String> {
    let label = if is_internal_active(&state, &tab_id)? {
        "main".to_string()
    } else {
        tab_label(&tab_id)?
    };
    let script = match action.as_str() {
        "goBack" => "history.back()",
        "goForward" => "history.forward()",
        "reload" => "location.reload()",
        "hardReload" => {
            r#"fetch(location.href, {cache:"reload", credentials:"include"}).finally(() => location.reload());"#
        }
        "stop" => "window.stop()",
        "print" => "window.print()",
        "savePage" => r#"(() => {
  const blob = new Blob([document.documentElement.outerHTML], {type:"text/html;charset=utf-8"});
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = (document.title || location.hostname || "page").replace(/[\\/:*?"<>|]+/g, "_") + ".html";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
})();"#,
        "findNext" => "if (window.__drootheFindQuery) window.find(window.__drootheFindQuery, false, false, true, false, true, false);",
        "findPrevious" => "if (window.__drootheFindQuery) window.find(window.__drootheFindQuery, false, true, true, false, true, false);",
        "toggleCaretBrowsing" => r#"(() => {
  const enabled = document.documentElement.dataset.drootheCaretBrowsing !== "true";
  document.documentElement.dataset.drootheCaretBrowsing = String(enabled);
  const noticeId = "__droothe_caret_notice";
  let notice = document.getElementById(noticeId);
  if (!notice) {
    notice = document.createElement("div");
    notice.id = noticeId;
    notice.style.cssText = "position:fixed;left:16px;bottom:16px;z-index:2147483647;padding:8px 12px;border-radius:8px;background:#18202c;color:#fff;font:12px system-ui;box-shadow:0 4px 18px #0008";
    document.documentElement.appendChild(notice);
  }
  notice.textContent = enabled ? "Caret browsing on — press F7 to turn off" : "Caret browsing off";
  if (window.__drootheCaretHandler) {
    document.removeEventListener("keydown", window.__drootheCaretHandler, true);
    window.__drootheCaretHandler = null;
  }
  if (enabled) {
    const handler = (event) => {
      if (document.documentElement.dataset.drootheCaretBrowsing !== "true"
          || !["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)
          || event.target instanceof Element && event.target.closest('input, textarea, select, [contenteditable="true"]')) return;
      const selection = window.getSelection();
      if (!selection) return;
      if (!selection.rangeCount) {
        const range = document.createRange();
        range.selectNodeContents(document.body);
        range.collapse(true);
        selection.addRange(range);
      } else {
        const direction = event.key === "ArrowLeft" || event.key === "ArrowUp" || event.key === "Home" ? "backward" : "forward";
        const granularity = event.key === "Home" || event.key === "End" ? "line" : event.key.startsWith("Arrow") ? "character" : "line";
        selection.modify("move", direction, granularity);
      }
      event.preventDefault();
    };
    window.__drootheCaretHandler = handler;
    document.addEventListener("keydown", handler, true);
  } else {
    setTimeout(() => notice.remove(), 1500);
  }
})();"#,
        "viewSource" => r#"(() => {
  const id = "__droothe_view_source";
  document.getElementById(id)?.remove();
  const host = document.createElement("div");
  host.id = id;
  host.style.cssText = "position:fixed;inset:0;z-index:2147483647;background:#111827;color:#e5e7eb;overflow:auto;padding:20px;font:12px/1.5 ui-monospace,monospace";
  const close = document.createElement("button");
  close.textContent = "Close source (Esc)";
  close.style.cssText = "position:sticky;top:0;padding:8px 12px;margin-bottom:12px;border:0;border-radius:6px;background:#334155;color:white;cursor:pointer";
  close.onclick = () => host.remove();
  const source = document.createElement("pre");
  source.style.whiteSpace = "pre-wrap";
  source.textContent = "<!doctype html>\n" + document.documentElement.outerHTML;
  host.append(close, source);
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { event.preventDefault(); host.remove(); }
  });
  document.documentElement.appendChild(host);
  close.focus();
})();"#,
        "zoomIn" => r#"(() => {
  const root = document.documentElement;
  const current = Number(root.dataset.drootheZoom || "1");
  const next = Math.min(3, Math.round((current + 0.1) * 10) / 10);
  root.dataset.drootheZoom = String(next);
  root.style.zoom = String(next);
})();"#,
        "zoomOut" => r#"(() => {
  const root = document.documentElement;
  const current = Number(root.dataset.drootheZoom || "1");
  const next = Math.max(0.5, Math.round((current - 0.1) * 10) / 10);
  root.dataset.drootheZoom = String(next);
  root.style.zoom = String(next);
})();"#,
        "zoomReset" => "document.documentElement.dataset.drootheZoom = '1'; document.documentElement.style.zoom = '1';",
        _ => return Err("Geçersiz gezinme işlemi.".into()),
    };
    let webview = app
        .get_webview(&label)
        .ok_or_else(|| "Sekme bulunamadı.".to_string())?;
    webview
        .eval(script)
        .map_err(|error| format!("Gezinme işlemi başarısız: {error}"))
}

#[tauri::command]
async fn sync_active_webview_bounds(
    app: AppHandle,
    state: State<'_, BrowserState>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scratchpad_open: bool,
    gemini_panel_open: bool,
    gemini_panel_width: f64,
    right_panel_open: bool,
    bookmarks_bar_open: bool,
) -> Result<(), String> {
    *state
        .bookmarks_bar_open
        .lock()
        .map_err(|_| "Bookmarks bar state is unavailable.".to_string())? = bookmarks_bar_open;
    let toolbar_height = toolbar_height(&state);
    if ![x, y, width, height, gemini_panel_width]
        .iter()
        .all(|value| value.is_finite())
        || x < 0.0
        || y < toolbar_height - 2.0
        || width <= 0.0
        || height <= 0.0
    {
        return Err("Webview sınırları geçersiz.".into());
    }

    let safe_y = y.max(toolbar_height);

    *state
        .scratchpad_open
        .lock()
        .map_err(|_| "Scratchpad durumu kullanılamıyor.".to_string())? = scratchpad_open;

    let window = app
        .get_window("main")
        .ok_or_else(|| "Ana pencere bulunamadı.".to_string())?;
    let panel_was_open = *state
        .gemini_panel_open
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())?;
    *state
        .gemini_panel_open
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())? = gemini_panel_open;
    *state
        .right_panel_open
        .lock()
        .map_err(|_| "Right panel state is unavailable.".to_string())? = right_panel_open;
    let (window_width, window_height) = logical_window_dimensions(&window)?;
    let panel_width = clamped_gemini_panel_width(gemini_panel_width, window_width);
    *state
        .gemini_panel_width
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())? = panel_width;
    app.emit("gemini-panel-width-updated", panel_width)
        .map_err(|error| format!("Gemini panel genişliği gönderilemedi: {error}"))?;

    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())?
        .clone()
        .ok_or_else(|| "Etkin sekme bulunamadı.".to_string())?;
    let internal_tab = state
        .internal_tab
        .lock()
        .map_err(|_| "Dahili sekme durumu kullanılamıyor.".to_string())?
        .clone();
    let is_internal = internal_tab.as_deref() == Some(active_tab.as_str());

    sync_main_webview_geometry(
        &app,
        is_internal,
        scratchpad_open,
        gemini_panel_open,
        right_panel_open,
        toolbar_height,
        window_width,
        window_height,
    )?;
    sync_gemini_panel_webview(
        &app,
        &window,
        &state,
        gemini_panel_open,
        gemini_panel_open && !panel_was_open,
    )?;

    if is_internal {
        if gemini_panel_open {
            return Ok(());
        }
        return raise_active_webview(&app, &state);
    }

    let label = tab_label(&active_tab)?;
    let webview = app
        .get_webview(&label)
        .ok_or_else(|| "Etkin sekme webview'ı bulunamadı.".to_string())?;
    webview
        .set_position(LogicalPosition::new(x, safe_y))
        .and_then(|_| webview.set_size(LogicalSize::new(width, height)))
        .map_err(|error| format!("Sekme boyutu eşitlenemedi: {error}"))?;
    if gemini_panel_open {
        Ok(())
    } else {
        raise_active_webview(&app, &state)
    }
}

#[tauri::command]
fn resize_gemini_panel(
    app: AppHandle,
    state: State<'_, BrowserState>,
    width: f64,
    final_update: Option<bool>,
) -> Result<f64, String> {
    if !width.is_finite() {
        return Err("Gemini panel genişliği geçersiz.".into());
    }

    let window = app
        .get_window("main")
        .ok_or_else(|| "Ana pencere bulunamadı.".to_string())?;
    let (window_width, window_height) = logical_window_dimensions(&window)?;
    let width = clamped_gemini_panel_width(width, window_width);
    *state
        .gemini_panel_width
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())? = width;

    let panel_open = *state
        .gemini_panel_open
        .lock()
        .map_err(|_| "Gemini panel state is unavailable.".to_string())?;
    update_gemini_panel_bounds(&app, &state, panel_open, window_width, window_height)?;
    let final_update = final_update.unwrap_or(true);

    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone();
    let internal_tab = state
        .internal_tab
        .lock()
        .map_err(|_| "Internal tab state is unavailable.".to_string())?
        .clone();
    if panel_open {
        if let Some(tab_id) = active_tab.filter(|tab_id| internal_tab.as_deref() != Some(tab_id)) {
            if let Some(webview) = app.get_webview(&tab_label(&tab_id)?) {
                let scratchpad_open = *state
                    .scratchpad_open
                    .lock()
                    .map_err(|_| "Scratchpad state is unavailable.".to_string())?;
                let right_panel_open = *state
                    .right_panel_open
                    .lock()
                    .map_err(|_| "Right panel state is unavailable.".to_string())?;
                let right_offset = if right_panel_open {
                    GEMINI_PANEL_WIDTH
                } else {
                    0.0
                };
                let scratchpad_offset = if scratchpad_open {
                    SCRATCHPAD_WIDTH
                } else {
                    0.0
                };
                webview
                    .set_position(LogicalPosition::new(width, toolbar_height(&state)))
                    .and_then(|_| {
                        webview.set_size(LogicalSize::new(
                            (window_width - width - right_offset - scratchpad_offset).max(200.0),
                            (window_height - toolbar_height(&state)).max(1.0),
                        ))
                    })
                    .map_err(|error| {
                        format!("Gemini boyutu değişirken sekme güncellenemedi: {error}")
                    })?;
            }
        }
    }
    if final_update {
        sync_gemini_resizer_webview(&app, &window, &state, panel_open)?;
        app.emit("gemini-panel-width-updated", width)
            .map_err(|error| format!("Gemini panel genişliği gönderilemedi: {error}"))?;
    }
    Ok(width)
}

#[tauri::command]
async fn open_tab(
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
    url: String,
) -> Result<(), String> {
    let label = tab_label(&tab_id)?;
    let previous_active = state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())?
        .clone();

    let window = app
        .get_window("main")
        .ok_or_else(|| "Ana pencere bulunamadı.".to_string())?;
    if is_internal_url(&url) {
        return show_internal_tab(&app, &window, &state, &tab_id, previous_active);
    }

    let url = parse_web_url(&url)?;
    let (width, _) = logical_window_dimensions(&window)?;
    let shell_height = shell_webview_height(&state, &window)?;
    let main_webview = app
        .get_webview("main")
        .ok_or_else(|| "Ana arayüz webview'ı bulunamadı.".to_string())?;
    main_webview
        .set_position(LogicalPosition::new(0.0, 0.0))
        .and_then(|_| main_webview.set_size(LogicalSize::new(width, shell_height)))
        .and_then(|_| main_webview.show())
        .map_err(|error| format!("Tarayıcı araç çubuğu gösterilemedi: {error}"))?;

    if app.get_webview(&label).is_none() {
        create_tab_webview(&app, &window, &state, &tab_id, url)?;
    }

    if let Some(previous_id) = previous_active {
        if previous_id != tab_id {
            if let Ok(previous_label) = tab_label(&previous_id) {
                if let Some(previous) = app.get_webview(&previous_label) {
                    previous
                        .hide()
                        .map_err(|error| format!("Önceki sekme gizlenemedi: {error}"))?;
                }
            }
        }
    }

    let webview = app
        .get_webview(&label)
        .ok_or_else(|| "Sekme webview'ı bulunamadı.".to_string())?;
    let (child_x, child_width, child_height) = child_webview_dimensions(&state, &window)?;
    webview
        .set_position(LogicalPosition::new(child_x, toolbar_height(&state)))
        .and_then(|_| webview.set_size(LogicalSize::new(child_width, child_height)))
        .and_then(|_| webview.show())
        .map_err(|error| format!("Sekme gösterilemedi: {error}"))?;
    set_active_tab(&state, tab_id, false)?;
    raise_active_webview(&app, &state)?;
    if let Err(error) = refresh_gemini_live_context(app.clone()) {
        eprintln!("Gemini live context could not be refreshed after tab activation: {error}");
    }
    Ok(())
}

#[tauri::command]
async fn navigate_tab(
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
    url: String,
) -> Result<(), String> {
    let label = tab_label(&tab_id)?;
    let window = app
        .get_window("main")
        .ok_or_else(|| "Ana pencere bulunamadı.".to_string())?;
    let previous_active = state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())?
        .clone();

    if is_internal_url(&url) {
        return show_internal_tab(&app, &window, &state, &tab_id, previous_active);
    }

    let url = parse_web_url(&url)?;
    let (width, _) = logical_window_dimensions(&window)?;
    let shell_height = shell_webview_height(&state, &window)?;
    let main_webview = app
        .get_webview("main")
        .ok_or_else(|| "Ana arayüz webview'ı bulunamadı.".to_string())?;
    main_webview
        .set_position(LogicalPosition::new(0.0, 0.0))
        .and_then(|_| main_webview.set_size(LogicalSize::new(width, shell_height)))
        .and_then(|_| main_webview.show())
        .map_err(|error| format!("Tarayıcı araç çubuğu gösterilemedi: {error}"))?;

    let is_new_webview = app.get_webview(&label).is_none();
    if is_new_webview {
        create_tab_webview(&app, &window, &state, &tab_id, url)?;
    } else {
        app.get_webview(&label)
            .ok_or_else(|| "Sekme bulunamadı.".to_string())?
            .navigate(url)
            .map_err(|error| format!("Adrese gidilemedi: {error}"))?;
    }
    let webview = app
        .get_webview(&label)
        .ok_or_else(|| "Sekme bulunamadı.".to_string())?;
    let (child_x, child_width, child_height) = child_webview_dimensions(&state, &window)?;
    if let Some(previous_id) = previous_active {
        if previous_id != tab_id {
            if let Ok(previous_label) = tab_label(&previous_id) {
                if let Some(previous) = app.get_webview(&previous_label) {
                    previous
                        .hide()
                        .map_err(|error| format!("Önceki sekme gizlenemedi: {error}"))?;
                }
            }
        }
    }
    webview
        .set_position(LogicalPosition::new(child_x, toolbar_height(&state)))
        .and_then(|_| webview.set_size(LogicalSize::new(child_width, child_height)))
        .and_then(|_| webview.show())
        .map_err(|error| format!("Sekme gösterilemedi: {error}"))?;
    set_active_tab(&state, tab_id, false)?;
    raise_active_webview(&app, &state)?;
    if let Err(error) = refresh_gemini_live_context(app.clone()) {
        eprintln!("Gemini live context could not be refreshed after navigation: {error}");
    }
    Ok(())
}

#[tauri::command]
fn close_tab(
    app: AppHandle,
    state: State<'_, BrowserState>,
    shields_state: State<'_, shields::ShieldsState>,
    tab_id: String,
) -> Result<(), String> {
    let label = tab_label(&tab_id)?;
    if let Some(webview) = app.get_webview(&label) {
        webview
            .close()
            .map_err(|error| format!("Sekme kapatılamadı: {error}"))?;
    }
    let _ = shields::clear_tab(&shields_state, &tab_id);

    let mut active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Sekme durumu kullanılamıyor.".to_string())?;
    if active_tab.as_deref() == Some(tab_id.as_str()) {
        *active_tab = None;
    }
    let mut internal_tab = state
        .internal_tab
        .lock()
        .map_err(|_| "Dahili sekme durumu kullanılamıyor.".to_string())?;
    if internal_tab.as_deref() == Some(tab_id.as_str()) {
        *internal_tab = None;
    }
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .manage(BrowserState::default())
        .manage(shields::ShieldsState::default())
        .invoke_handler(tauri::generate_handler![
            open_tab,
            navigate_tab,
            close_tab,
            history_tab,
            sync_active_webview_bounds,
            resize_gemini_panel,
            dispatch_browser_shortcut,
            dispatch_browser_link,
            capture_active_tab_to_gemini,
            sync_gemini_live_context,
            focus_active_webview,
            open_find_bar,
            escape_page_action,
            toggle_devtools,
            toggle_fullscreen,
            new_browser_window,
            new_private_browser_window,
            is_private_mode,
            open_downloads,
            win_minimize,
            win_toggle_maximize,
            win_close,
            get_shields_status,
            toggle_site_shields,
            get_cosmetic_resources,
            get_cosmetic_filters,
            refresh_shields_filters,
            check_network_request,
            record_blocked_request,
            export_all_cookies,
            import_all_cookies,
            detect_installed_browsers,
            import_browser_data,
            cookie_importer::start_cookie_receiver
        ])
        .setup(|app| {
            let private_mode = std::env::args().any(|argument| argument == "--incognito");
            *app.state::<BrowserState>()
                .private_mode
                .lock()
                .map_err(|_| {
                    std::io::Error::new(
                        std::io::ErrorKind::Other,
                        "Private browsing state is unavailable.",
                    )
                })? = private_mode;
            let window = app
                .get_window("main")
                .expect("main window must be configured in tauri.conf.json");
            let scale_factor = window.scale_factor()?;
            let physical_size = window.inner_size()?;
            let width = f64::from(physical_size.width) / scale_factor;
            let main_webview = app
                .get_webview("main")
                .expect("main webview must be created from tauri.conf.json");
            main_webview.set_position(LogicalPosition::new(0.0, 0.0))?;
            main_webview.set_size(LogicalSize::new(width, TOOLBAR_HEIGHT))?;

            let app_handle = app.handle().clone();
            if let Ok(cache_dir) = app_handle.path().app_cache_dir() {
                let refresh_handle = app_handle.clone();
                std::thread::spawn(move || {
                    let state = refresh_handle.state::<shields::ShieldsState>();
                    let _ = shields::refresh_filter_lists(&state, &cache_dir);
                });
            }
            let resize_window = window.clone();
            window.on_window_event(move |event| match event {
                WindowEvent::Resized(physical_size) => {
                    if let Ok(scale_factor) = resize_window.scale_factor() {
                        let state = app_handle.state::<BrowserState>();
                        let (
                            active_tab,
                            is_internal,
                            scratchpad_open,
                            gemini_panel_open,
                            right_panel_open,
                        ) = active_webview_layout(&state);
                        update_webview_bounds(
                            &app_handle,
                            &state,
                            active_tab,
                            is_internal,
                            scratchpad_open,
                            gemini_panel_open,
                            right_panel_open,
                            *physical_size,
                            scale_factor,
                        );
                    }
                }
                WindowEvent::ScaleFactorChanged {
                    scale_factor,
                    new_inner_size,
                    ..
                } => {
                    let state = app_handle.state::<BrowserState>();
                    let (
                        active_tab,
                        is_internal,
                        scratchpad_open,
                        gemini_panel_open,
                        right_panel_open,
                    ) = active_webview_layout(&state);
                    update_webview_bounds(
                        &app_handle,
                        &state,
                        active_tab,
                        is_internal,
                        scratchpad_open,
                        gemini_panel_open,
                        right_panel_open,
                        *new_inner_size,
                        *scale_factor,
                    );
                }
                _ => {}
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Droothe Browser başlatılamadı");
}

#[cfg(test)]
mod tests {
    use super::{
        clamped_gemini_panel_width, ddm_download_link, is_internal_url,
        parse_gemini_page_context_result,
    };
    use url::Url;

    #[test]
    fn internal_pages_are_recognized_without_allowing_unknown_schemes() {
        assert!(is_internal_url("droothe://settings"));
        assert!(is_internal_url("DROOTHE://history/"));
        assert!(!is_internal_url("droothe://unknown"));
        assert!(!is_internal_url("https://example.com"));
    }

    #[test]
    fn gemini_panel_width_is_limited_to_half_the_window() {
        assert_eq!(clamped_gemini_panel_width(900.0, 1200.0), 600.0);
        assert_eq!(clamped_gemini_panel_width(100.0, 1200.0), 260.0);
    }

    #[test]
    fn ddm_download_link_encodes_the_source_url() {
        let url = Url::parse("https://example.com/file?a=1&b=two").expect("valid URL");
        assert_eq!(
            ddm_download_link(&url),
            "ddm://download?url=https%3A%2F%2Fexample.com%2Ffile%3Fa%3D1%26b%3Dtwo"
        );
    }

    #[test]
    fn gemini_page_context_uses_the_native_url() {
        let native_url = Url::parse("https://example.com/page").expect("valid URL");
        let context = parse_gemini_page_context_result(
            r#"{"title":"Example","url":"","selection":"","text":"Page content"}"#,
            &native_url,
        )
        .expect("valid page context");

        assert_eq!(context.title, "Example");
        assert_eq!(context.url, "https://example.com/page");
        assert_eq!(context.text, "Page content");
    }

    #[test]
    fn gemini_page_context_accepts_a_json_encoded_result() {
        let native_url = Url::parse("https://example.com/page").expect("valid URL");
        let result = serde_json::to_string(
            r#"{"title":"Example","url":"https://example.com/page","selection":"","text":"Page content"}"#,
        )
        .expect("JSON string");

        assert!(parse_gemini_page_context_result(&result, &native_url).is_ok());
    }

    #[test]
    fn gemini_page_context_rejects_empty_page_data() {
        let native_url = Url::parse("https://example.com/page").expect("valid URL");

        assert!(parse_gemini_page_context_result(
            r#"{"title":"","url":"","selection":"","text":""}"#,
            &native_url,
        )
        .is_err());
    }
}
