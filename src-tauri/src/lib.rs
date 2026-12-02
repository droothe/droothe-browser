mod importer;
mod shields;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Mutex,
    time::Duration,
};
use tauri::{
    webview::{DownloadEvent, PageLoadEvent, WebviewBuilder},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalSize, State, WebviewUrl,
    Window, WindowEvent,
};
use url::Url;

const TOOLBAR_HEIGHT: f64 = 84.0;
const SCRATCHPAD_WIDTH: f64 = 360.0;
const AI_PANEL_WIDTH: f64 = 360.0;
const AI_CREDENTIAL_SERVICE: &str = "com.droothe.browser.ai";
const GEMINI_PRIMARY_MODEL: &str = "gemini-3.8-flash";
const GEMINI_FALLBACK_MODEL: &str = "gemini-3.5-flash-lite";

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
    scratchpad_open: Mutex<bool>,
    assistant_open: Mutex<bool>,
    devtools_open: Mutex<bool>,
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

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AiMessage {
    role: String,
    content: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PageContextResult {
    request_id: String,
    text: String,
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

fn is_new_tab_url(value: &str) -> bool {
    value.trim().is_empty()
        || value
            .trim()
            .trim_end_matches('/')
            .eq_ignore_ascii_case("droothe://newtab")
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

fn active_webview_layout(state: &BrowserState) -> (Option<String>, bool, bool, bool) {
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
    let assistant_open = state
        .assistant_open
        .lock()
        .map(|open| *open)
        .unwrap_or(false);
    let scratchpad_open = state
        .scratchpad_open
        .lock()
        .map(|open| *open)
        .unwrap_or(false);
    let is_internal = active_tab.is_some() && active_tab == internal_tab;
    (active_tab, is_internal, scratchpad_open, assistant_open)
}

fn child_webview_dimensions(
    state: &BrowserState,
    window: &Window,
) -> Result<(f64, f64, f64), String> {
    let (window_width, window_height) = logical_window_dimensions(window)?;
    let assistant_open = *state
        .assistant_open
        .lock()
        .map_err(|_| "AI assistant panel state is unavailable.".to_string())?;
    let scratchpad_open = *state
        .scratchpad_open
        .lock()
        .map_err(|_| "Scratchpad durumu kullanılamıyor.".to_string())?;
    let assistant_offset = if assistant_open { AI_PANEL_WIDTH } else { 0.0 };
    let scratchpad_offset = if scratchpad_open {
        SCRATCHPAD_WIDTH
    } else {
        0.0
    };
    let width = (window_width - assistant_offset - scratchpad_offset).max(200.0);
    let height = (window_height - TOOLBAR_HEIGHT).max(1.0);
    Ok((0.0, width, height))
}

fn shell_webview_height(state: &BrowserState, window: &Window) -> Result<f64, String> {
    let (_, window_height) = logical_window_dimensions(window)?;
    let scratchpad_open = *state
        .scratchpad_open
        .lock()
        .map_err(|_| "Scratchpad durumu kullanılamıyor.".to_string())?;
    let assistant_open = *state
        .assistant_open
        .lock()
        .map_err(|_| "AI assistant panel state is unavailable.".to_string())?;
    Ok(if scratchpad_open || assistant_open {
        window_height
    } else {
        TOOLBAR_HEIGHT
    })
}

fn sync_main_webview_geometry(
    app: &AppHandle,
    is_internal: bool,
    scratchpad_open: bool,
    assistant_open: bool,
    window_width: f64,
    window_height: f64,
) -> Result<(), String> {
    let Some(main_webview) = app.get_webview("main") else {
        return Ok(());
    };
    let main_height = if is_internal || scratchpad_open || assistant_open {
        window_height
    } else {
        TOOLBAR_HEIGHT
    };

    main_webview
        .set_position(LogicalPosition::new(0.0, 0.0))
        .and_then(|_| main_webview.set_size(LogicalSize::new(window_width, main_height)))
        .and_then(|_| main_webview.show())
        .map_err(|error| format!("Ana arayüz bounds güncellenemedi: {error}"))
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
    let app_handle = app.clone();
    let load_tab_id = tab_id.to_string();
    let title_app_handle = app.clone();
    let title_tab_id = tab_id.to_string();
    let download_app_handle = app.clone();
    let shields_app_handle = app.clone();
    let navigation_tab_id = tab_id.to_string();
    let shortcut_script = r#"(() => {
  const tabId = "__TAB_ID__";
  document.addEventListener("keydown", (event) => {
    const key = event.key.toLowerCase();
    const modifier = event.ctrlKey || event.metaKey;
    const target = event.target;
    const isTypingTarget = target instanceof Element
      && target.closest('input, textarea, select, [contenteditable="true"]') !== null;
    let shortcut;
    if (modifier && event.shiftKey && key === "t") shortcut = "restore-tab";
    else if (modifier && event.shiftKey && key === "a") shortcut = "toggle-assistant";
    else if (modifier && event.shiftKey && key === "r") shortcut = "hard-reload";
    else if (modifier && event.shiftKey && key === "i") shortcut = "devtools";
    else if (modifier && !event.shiftKey && key === "t") shortcut = "new-tab";
    else if (modifier && !event.shiftKey && (key === "w" || key === "f4")) shortcut = "close-tab";
    else if (modifier && !event.shiftKey && key === "n") shortcut = "new-window";
    else if (modifier && !event.shiftKey && key === "h") shortcut = "history";
    else if (modifier && !event.shiftKey && key === "j") shortcut = "downloads";
    else if (modifier && !event.shiftKey && key === "d") shortcut = "bookmark";
    else if (modifier && !event.shiftKey && key === "f") shortcut = "find";
    else if (modifier && (key === "+" || key === "=")) shortcut = "zoom-in";
    else if (modifier && !event.shiftKey && key === "-") shortcut = "zoom-out";
    else if (modifier && !event.shiftKey && key === "0") shortcut = "zoom-reset";
    else if (event.key === "F12") shortcut = "devtools";
    else if (event.key === "F11") shortcut = "fullscreen";
    else if (event.key === "F5" && !modifier) shortcut = "reload";
    else if (modifier && !event.shiftKey && key === "r") shortcut = "reload";
    else if (event.key === "F6" && !modifier) shortcut = "focus-address";
    else if (modifier && !event.shiftKey && key === "l") shortcut = "focus-address";
    else if (event.altKey && !modifier && !event.shiftKey && key === "d") shortcut = "focus-address";
    else if (event.key === '"' && !isTypingTarget) shortcut = "toggle-scratchpad";
    else if (modifier && (key === "tab" || key === "pagedown")) shortcut = event.shiftKey && key === "tab" ? "previous-tab" : "next-tab";
    else if (modifier && key === "pageup") shortcut = "previous-tab";
    else if (modifier && !event.shiftKey && /^[1-9]$/.test(event.key)) shortcut = `tab-${event.key}`;
    else if (event.altKey && !modifier && key === "arrowleft") shortcut = "back";
    else if (event.altKey && !modifier && key === "arrowright") shortcut = "forward";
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
                }),
            LogicalPosition::new(x, TOOLBAR_HEIGHT),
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
    for webview in app.webviews().into_values() {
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
            | "close-tab"
            | "restore-tab"
            | "reload"
            | "hard-reload"
            | "focus-address"
            | "history"
            | "downloads"
            | "bookmark"
            | "find"
            | "escape"
            | "back"
            | "forward"
            | "zoom-in"
            | "zoom-out"
            | "zoom-reset"
            | "fullscreen"
            | "devtools"
            | "toggle-scratchpad"
            | "toggle-assistant"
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
    if shortcut != "toggle-assistant" && active_tab.as_deref() != Some(tab_id.as_str()) {
        return Ok(());
    }
    let tab_id = if shortcut == "toggle-assistant" {
        active_tab.unwrap_or_default()
    } else {
        tab_id
    };
    if matches!(
        shortcut.as_str(),
        "focus-address" | "find" | "toggle-assistant"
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

fn ai_credential_entry(provider_id: &str) -> Result<keyring::Entry, String> {
    if !matches!(provider_id, "openai" | "anthropic" | "gemini" | "ollama") {
        return Err("Unsupported AI provider.".into());
    }
    keyring::Entry::new(AI_CREDENTIAL_SERVICE, provider_id)
        .map_err(|error| format!("Could not access the OS credential store: {error}"))
}

fn read_ai_api_key(provider_id: &str) -> Result<Option<String>, String> {
    match ai_credential_entry(provider_id)?.get_password() {
        Ok(api_key) => Ok(Some(api_key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(format!(
            "Could not read the API key from the OS credential store: {error}"
        )),
    }
}

fn require_main_webview(webview: &tauri::Webview) -> Result<(), String> {
    if webview.label() != "main" {
        return Err(
            "AI settings and requests are only available from the browser interface.".into(),
        );
    }
    Ok(())
}

#[tauri::command]
fn ai_has_api_key(webview: tauri::Webview, provider_id: String) -> Result<bool, String> {
    require_main_webview(&webview)?;
    Ok(read_ai_api_key(&provider_id)?.is_some())
}

#[tauri::command]
fn set_ai_api_key(
    webview: tauri::Webview,
    provider_id: String,
    api_key: String,
) -> Result<(), String> {
    require_main_webview(&webview)?;
    if api_key.len() > 4096 {
        return Err("API keys must not exceed 4096 bytes.".into());
    }
    let entry = ai_credential_entry(&provider_id)?;
    if api_key.trim().is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!(
                "Could not remove the API key from the OS credential store: {error}"
            )),
        }
    } else {
        entry.set_password(api_key.trim()).map_err(|error| {
            format!("Could not save the API key in the OS credential store: {error}")
        })
    }
}

fn validate_ai_model(model: &str) -> Result<(), String> {
    if model.is_empty()
        || model.len() > 160
        || !model.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | ':')
        })
    {
        return Err("The AI model name is invalid.".into());
    }
    Ok(())
}

fn gemini_endpoint(model: &str, api_key: &str) -> Result<String, String> {
    let mut url = Url::parse(&format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    ))
    .map_err(|error| format!("Invalid Gemini endpoint: {error}"))?;
    url.query_pairs_mut().append_pair("key", api_key);
    Ok(url.to_string())
}

fn should_retry_gemini(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 404 | 429 | 503)
}

async fn send_ai_request(
    provider_id: &str,
    model: &str,
    endpoint: &str,
    messages: &[AiMessage],
) -> Result<String, String> {
    if provider_id != "gemini" {
        validate_ai_model(model)?;
    }
    if messages.is_empty() || messages.len() > 40 {
        return Err("The conversation must contain between 1 and 40 messages.".into());
    }
    if messages.iter().any(|message| {
        !matches!(message.role.as_str(), "user" | "assistant") || message.content.len() > 60_000
    }) {
        return Err("The conversation contains an invalid role or an oversized message.".into());
    }

    let api_key = read_ai_api_key(provider_id)?;
    if provider_id != "ollama" && api_key.as_deref().unwrap_or("").is_empty() {
        return Err("Save an API key in AI Assistant settings before sending a message.".into());
    }
    let client = reqwest::Client::builder()
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|error| format!("Could not create AI provider client: {error}"))?;
    let message_values = messages
        .iter()
        .map(|message| json!({"role": message.role, "content": message.content}))
        .collect::<Vec<_>>();
    let (url, body, auth_header) = match provider_id {
        "openai" => (
            "https://api.openai.com/v1/chat/completions".to_string(),
            json!({"model": model, "messages": message_values, "max_tokens": 2048}),
            Some(format!("Bearer {}", api_key.as_deref().unwrap_or_default())),
        ),
        "anthropic" => {
            let anthropic_messages = messages
                .iter()
                .map(|message| json!({"role": message.role, "content": message.content}))
                .collect::<Vec<_>>();
            (
                "https://api.anthropic.com/v1/messages".to_string(),
                json!({"model": model, "max_tokens": 2048, "messages": anthropic_messages}),
                Some(api_key.clone().unwrap_or_default()),
            )
        }
        "gemini" => {
            let url =
                gemini_endpoint(GEMINI_PRIMARY_MODEL, api_key.as_deref().unwrap_or_default())?;
            let contents = messages
                .iter()
                .map(|message| {
                    json!({
                        "role": if message.role == "assistant" { "model" } else { "user" },
                        "parts": [{"text": message.content}]
                    })
                })
                .collect::<Vec<_>>();
            (
                url.to_string(),
                json!({"contents": contents, "generationConfig": {"maxOutputTokens": 2048}}),
                None,
            )
        }
        "ollama" => {
            let mut url = Url::parse(endpoint)
                .map_err(|error| format!("Invalid Ollama endpoint: {error}"))?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(
                    "Ollama endpoint must be an HTTP(S) URL without embedded credentials.".into(),
                );
            }
            let path = url.path().trim_end_matches('/');
            if !path.ends_with("/api/chat") {
                url.set_path(&format!("{path}/api/chat"));
            }
            (
                url.to_string(),
                json!({"model": model, "messages": message_values, "stream": false}),
                api_key
                    .as_ref()
                    .filter(|key| !key.trim().is_empty())
                    .map(|key| format!("Bearer {key}")),
            )
        }
        _ => return Err("Unsupported AI provider.".into()),
    };

    let mut request = client.post(&url).json(&body);
    if let Some(auth) = auth_header.as_deref() {
        request = if provider_id == "anthropic" {
            request
                .header("x-api-key", auth)
                .header("anthropic-version", "2023-06-01")
        } else {
            request.header("Authorization", auth)
        };
    }
    let response = request
        .send()
        .await
        .map_err(|error| format!("AI provider request failed: {error}"))?;
    let response = if provider_id == "gemini" && should_retry_gemini(response.status()) {
        let fallback_url = gemini_endpoint(
            GEMINI_FALLBACK_MODEL,
            api_key.as_deref().unwrap_or_default(),
        )?;
        client
            .post(fallback_url)
            .json(&body)
            .send()
            .await
            .map_err(|error| format!("AI provider request failed: {error}"))?
    } else {
        response
    };
    let status = response.status();
    let response_text = response
        .text()
        .await
        .map_err(|error| format!("Could not read AI provider response: {error}"))?;
    if !status.is_success() {
        return Err(format!(
            "AI provider returned HTTP {status}: {response_text}"
        ));
    }
    let response: Value = serde_json::from_str(&response_text)
        .map_err(|error| format!("AI provider returned invalid JSON: {error}"))?;

    let answer = match provider_id {
        "openai" => response["choices"][0]["message"]["content"]
            .as_str()
            .map(str::to_owned),
        "anthropic" => response["content"].as_array().map(|items| {
            items
                .iter()
                .filter_map(|item| item["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        }),
        "gemini" => response["candidates"][0]["content"]["parts"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("")
            }),
        "ollama" => response["message"]["content"].as_str().map(str::to_owned),
        _ => None,
    }
    .filter(|answer| !answer.trim().is_empty())
    .ok_or_else(|| {
        response["error"]["message"]
            .as_str()
            .map(|message| format!("AI provider error: {message}"))
            .unwrap_or_else(|| "AI provider response did not contain a message.".into())
    })?;
    Ok(answer)
}

#[tauri::command]
async fn chat_with_ai(
    webview: tauri::Webview,
    provider_id: String,
    model: String,
    endpoint: String,
    messages: Vec<AiMessage>,
) -> Result<String, String> {
    require_main_webview(&webview)?;
    send_ai_request(&provider_id, &model, &endpoint, &messages).await
}

#[tauri::command]
fn extract_active_page_text(
    webview: tauri::Webview,
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
    request_id: String,
) -> Result<(), String> {
    require_main_webview(&webview)?;
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone();
    if active_tab.as_deref() != Some(tab_id.as_str()) || is_internal_active(&state, &tab_id)? {
        return Err("The active tab does not contain an external page.".into());
    }
    if request_id.is_empty()
        || request_id.len() > 80
        || !request_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("Invalid page context request identifier.".into());
    }
    let webview = app
        .get_webview(&tab_label(&tab_id)?)
        .ok_or_else(|| "The active page webview could not be found.".to_string())?;
    let tab_id_json = serde_json::to_string(&tab_id).map_err(|error| error.to_string())?;
    let request_id_json = serde_json::to_string(&request_id).map_err(|error| error.to_string())?;
    let script = format!(
        r#"(() => {{
  const invoke = window.__TAURI_INTERNALS__?.invoke;
  if (typeof invoke === "function") void invoke("report_page_context", {{
    tabId: {tab_id_json},
    requestId: {request_id_json},
    text: (document.body?.innerText ?? "").slice(0, 20000)
  }}).catch((error) => console.error("Page context could not be sent:", error));
}})();"#
    );
    webview
        .eval(&script)
        .map_err(|error| format!("Could not read active page context: {error}"))
}

fn is_internal_active(state: &BrowserState, tab_id: &str) -> Result<bool, String> {
    Ok(state
        .internal_tab
        .lock()
        .map_err(|_| "Internal tab state is unavailable.".to_string())?
        .as_deref()
        == Some(tab_id))
}

#[tauri::command]
fn report_page_context(
    webview: tauri::Webview,
    app: AppHandle,
    state: State<'_, BrowserState>,
    tab_id: String,
    request_id: String,
    text: String,
) -> Result<(), String> {
    if webview.label() != tab_label(&tab_id)? {
        return Err("Page context can only be reported by its source tab.".into());
    }
    if request_id.is_empty()
        || request_id.len() > 80
        || !request_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("Invalid page context request identifier.".into());
    }
    let active_tab = state
        .active_tab
        .lock()
        .map_err(|_| "Active tab state is unavailable.".to_string())?
        .clone();
    if active_tab.as_deref() != Some(tab_id.as_str()) || is_internal_active(&state, &tab_id)? {
        return Err("Page context is only accepted from the active external tab.".into());
    }
    app.emit(
        "page-context-result",
        PageContextResult {
            request_id,
            text: text.chars().take(20_000).collect(),
        },
    )
    .map_err(|error| format!("Could not deliver page context: {error}"))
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
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate the browser executable: {error}"))?;
    std::process::Command::new(executable)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open a new browser window: {error}"))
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
    let assistant_open = *state
        .assistant_open
        .lock()
        .map_err(|_| "AI assistant panel state is unavailable.".to_string())?;

    sync_main_webview_geometry(app, true, scratchpad_open, assistant_open, width, height)?;
    set_active_tab(state, tab_id.to_string(), true)?;
    raise_active_webview(app, state)
}

fn update_webview_bounds(
    app: &AppHandle,
    tab_id: Option<String>,
    is_internal: bool,
    scratchpad_open: bool,
    assistant_open: bool,
    physical_size: PhysicalSize<u32>,
    scale_factor: f64,
) {
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return;
    }
    let window_width = f64::from(physical_size.width) / scale_factor;
    let assistant_offset = if assistant_open { AI_PANEL_WIDTH } else { 0.0 };
    let scratchpad_offset = if scratchpad_open {
        SCRATCHPAD_WIDTH
    } else {
        0.0
    };
    let child_width = (window_width - assistant_offset - scratchpad_offset).max(200.0);
    let window_height = f64::from(physical_size.height) / scale_factor;
    let height = (window_height - TOOLBAR_HEIGHT).max(1.0);

    let _ = sync_main_webview_geometry(
        app,
        is_internal,
        scratchpad_open,
        assistant_open,
        window_width,
        window_height,
    );

    if !is_internal {
        if let Some(tab_id) = tab_id {
            if let Ok(label) = tab_label(&tab_id) {
                if let Some(webview) = app.get_webview(&label) {
                    let _ = webview
                        .set_position(LogicalPosition::new(0.0, TOOLBAR_HEIGHT))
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
fn sync_active_webview_bounds(
    app: AppHandle,
    state: State<'_, BrowserState>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scratchpad_open: bool,
    assistant_open: bool,
) -> Result<(), String> {
    if ![x, y, width, height].iter().all(|value| value.is_finite())
        || x < 0.0
        || y < TOOLBAR_HEIGHT - 2.0
        || width <= 0.0
        || height <= 0.0
    {
        return Err("Webview sınırları geçersiz.".into());
    }

    let safe_y = y.max(TOOLBAR_HEIGHT);

    *state
        .scratchpad_open
        .lock()
        .map_err(|_| "Scratchpad durumu kullanılamıyor.".to_string())? = scratchpad_open;

    let window = app
        .get_window("main")
        .ok_or_else(|| "Ana pencere bulunamadı.".to_string())?;
    *state
        .assistant_open
        .lock()
        .map_err(|_| "AI assistant panel state is unavailable.".to_string())? = assistant_open;
    let (window_width, window_height) = logical_window_dimensions(&window)?;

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
        assistant_open,
        window_width,
        window_height,
    )?;

    if is_internal {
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
    if assistant_open {
        app.get_webview("main")
            .ok_or_else(|| "Ana arayüz webview'ı bulunamadı.".to_string())?
            .set_focus()
            .map_err(|error| format!("AI paneline odaklanılamadı: {error}"))
    } else {
        raise_active_webview(&app, &state)
    }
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
    if is_new_tab_url(&url) {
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
        .set_position(LogicalPosition::new(child_x, TOOLBAR_HEIGHT))
        .and_then(|_| webview.set_size(LogicalSize::new(child_width, child_height)))
        .and_then(|_| webview.show())
        .map_err(|error| format!("Sekme gösterilemedi: {error}"))?;
    set_active_tab(&state, tab_id, false)?;
    raise_active_webview(&app, &state)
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

    if is_new_tab_url(&url) {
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
        .set_position(LogicalPosition::new(child_x, TOOLBAR_HEIGHT))
        .and_then(|_| webview.set_size(LogicalSize::new(child_width, child_height)))
        .and_then(|_| webview.show())
        .map_err(|error| format!("Sekme gösterilemedi: {error}"))?;
    set_active_tab(&state, tab_id, false)?;
    raise_active_webview(&app, &state)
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
            dispatch_browser_shortcut,
            ai_has_api_key,
            set_ai_api_key,
            chat_with_ai,
            extract_active_page_text,
            report_page_context,
            open_find_bar,
            escape_page_action,
            toggle_devtools,
            toggle_fullscreen,
            new_browser_window,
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
            import_browser_data
        ])
        .setup(|app| {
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
                        let (active_tab, is_internal, scratchpad_open, assistant_open) =
                            active_webview_layout(&state);
                        update_webview_bounds(
                            &app_handle,
                            active_tab,
                            is_internal,
                            scratchpad_open,
                            assistant_open,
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
                    let (active_tab, is_internal, scratchpad_open, assistant_open) =
                        active_webview_layout(&state);
                    update_webview_bounds(
                        &app_handle,
                        active_tab,
                        is_internal,
                        scratchpad_open,
                        assistant_open,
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
    use super::{ddm_download_link, should_retry_gemini, validate_ai_model};
    use url::Url;

    #[test]
    fn ai_model_names_reject_path_and_query_characters() {
        assert!(validate_ai_model("gpt-4o-mini").is_ok());
        assert!(validate_ai_model("models/gemini").is_err());
        assert!(validate_ai_model("model?key=value").is_err());
    }

    #[test]
    fn gemini_fallback_is_limited_to_selected_http_statuses() {
        assert!(should_retry_gemini(reqwest::StatusCode::NOT_FOUND));
        assert!(should_retry_gemini(reqwest::StatusCode::TOO_MANY_REQUESTS));
        assert!(should_retry_gemini(
            reqwest::StatusCode::SERVICE_UNAVAILABLE
        ));
        assert!(!should_retry_gemini(
            reqwest::StatusCode::INTERNAL_SERVER_ERROR
        ));
    }

    #[test]
    fn ddm_download_link_encodes_the_source_url() {
        let url = Url::parse("https://example.com/file?a=1&b=two").expect("valid URL");
        assert_eq!(
            ddm_download_link(&url),
            "ddm://download?url=https%3A%2F%2Fexample.com%2Ffile%3Fa%3D1%26b%3Dtwo"
        );
    }
}
