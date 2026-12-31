#![allow(unexpected_cfgs)] // objc 0.2 emits obsolete cargo-clippy cfg checks.
use crate::*;

#[cfg(target_os = "macos")]
pub(crate) fn get_all_displays() -> Vec<DisplayInfo> {
    use cocoa::appkit::NSScreen;
    use cocoa::base::{id, nil};
    use cocoa::foundation::NSRect;
    use cocoa::foundation::NSString;
    use objc::{msg_send, sel, sel_impl};

    let mut displays = Vec::new();

    unsafe {
        // Use NSScreen instead of CGDisplay for accurate coordinates
        let screens: id = NSScreen::screens(nil);
        let count: u64 = msg_send![screens, count];

        for i in 0..count {
            let screen: id = msg_send![screens, objectAtIndex: i];
            let frame: NSRect = msg_send![screen, frame];
            let visible_frame: NSRect = msg_send![screen, visibleFrame];

            // Get backing scale factor for Retina detection
            let scale: f64 = msg_send![screen, backingScaleFactor];

            // Calculate physical pixels
            let pixels_wide = (frame.size.width * scale) as u32;
            let pixels_high = (frame.size.height * scale) as u32;

            log::debug!(
                "NSScreen {}: frame=({}, {}, {}x{}), visible=({}, {}, {}x{}), scale={}, pixels={}x{}",
                i,
                frame.origin.x, frame.origin.y,
                frame.size.width, frame.size.height,
                visible_frame.origin.x, visible_frame.origin.y,
                visible_frame.size.width, visible_frame.size.height,
                scale,
                pixels_wide, pixels_high
            );

            let description: id = msg_send![screen, deviceDescription];
            let key = cocoa::foundation::NSString::alloc(nil).init_str("NSScreenNumber");
            let number: id = msg_send![description, objectForKey: key];
            let display_id: u32 = msg_send![number, unsignedIntValue];
            let _: () = msg_send![key, release];
            displays.push(DisplayInfo {
                id: display_id.to_string(),
                origin_x: frame.origin.x,
                origin_y: frame.origin.y,
                width: frame.size.width,
                height: frame.size.height,
                pixels_wide,
                pixels_high,
            });
        }
    }

    displays
}

#[cfg(target_os = "windows")]
pub(crate) fn get_all_displays() -> Vec<DisplayInfo> {
    use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoA, HDC, HMONITOR, MONITORINFO,
    };

    let mut displays = Vec::new();

    unsafe extern "system" fn monitor_enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _lprect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let displays = &mut *(lparam as *mut Vec<DisplayInfo>);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;

        if GetMonitorInfoA(hmonitor, &mut info) != 0 {
            let rect = info.rcMonitor;
            let width = (rect.right - rect.left) as f64;
            let height = (rect.bottom - rect.top) as f64;

            displays.push(DisplayInfo {
                id: format!("{:x}", hmonitor as usize),
                origin_x: rect.left as f64,
                origin_y: rect.top as f64,
                width,
                height,
                pixels_wide: width as u32,
                pixels_high: height as u32,
            });
        }
        TRUE
    }

    unsafe {
        EnumDisplayMonitors(
            0 as HDC,
            std::ptr::null(),
            Some(monitor_enum_proc),
            &mut displays as *mut Vec<DisplayInfo> as LPARAM,
        );

        displays
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn get_all_displays() -> Vec<DisplayInfo> {
    vec![DisplayInfo {
        id: "default".into(),
        origin_x: 0.0,
        origin_y: 0.0,
        width: 1920.0,
        height: 1080.0,
        pixels_wide: 1920,
        pixels_high: 1080,
    }]
}

/// Check if launch at login is enabled (LaunchAgent exists)
#[cfg(target_os = "macos")]
fn is_launch_at_login_enabled() -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    let plist_path = format!("{}/Library/LaunchAgents/me.sandydoo.driftpaper.plist", home);
    std::path::Path::new(&plist_path).exists()
}

/// Enable launch at login by creating a LaunchAgent
#[cfg(target_os = "macos")]
fn enable_launch_at_login() {
    let home = std::env::var("HOME").unwrap_or_default();
    let launch_agents_dir = format!("{}/Library/LaunchAgents", home);
    let plist_path = format!("{}/me.sandydoo.driftpaper.plist", launch_agents_dir);

    // Get the path to the current executable
    let exe_path = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "/Applications/DriftPaper.app/Contents/MacOS/DriftPaper".to_string());

    let plist_content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>me.sandydoo.driftpaper</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#,
        exe_path
    );

    // Create LaunchAgents directory if it doesn't exist
    let _ = std::fs::create_dir_all(&launch_agents_dir);

    match std::fs::write(&plist_path, plist_content) {
        Ok(_) => log::info!("Launch at login enabled: {}", plist_path),
        Err(e) => log::error!("Failed to enable launch at login: {}", e),
    }
}

/// Disable launch at login by removing the LaunchAgent
#[cfg(target_os = "macos")]
fn disable_launch_at_login() {
    let home = std::env::var("HOME").unwrap_or_default();
    let plist_path = format!("{}/Library/LaunchAgents/me.sandydoo.driftpaper.plist", home);

    match std::fs::remove_file(&plist_path) {
        Ok(_) => log::info!("Launch at login disabled"),
        Err(e) => log::error!("Failed to disable launch at login: {}", e),
    }
}

/// Setup macOS screen configuration change observer
/// This monitors for display resolution changes, display add/remove, etc.
#[cfg(target_os = "macos")]
pub(crate) fn setup_screen_change_observer() {
    use cocoa::base::{id, nil};
    use cocoa::foundation::{NSAutoreleasePool, NSString};
    use objc::declare::ClassDecl;
    use objc::runtime::{Object, Sel};
    use objc::{class, msg_send, sel, sel_impl};

    extern "C" fn screen_did_change(_this: &Object, _cmd: Sel, _notification: id) {
        log::info!("Screen configuration changed - will reinitialize displays");
        SCREEN_CONFIG_CHANGED.store(true, Ordering::SeqCst);
        wake();
    }

    unsafe {
        let _pool = NSAutoreleasePool::new(nil);

        // Create observer class if it doesn't exist
        let class_name = "ScreenChangeObserver";
        let observer: id;

        if let Some(existing_class) = objc::runtime::Class::get(class_name) {
            observer = msg_send![existing_class, new];
        } else {
            let superclass = class!(NSObject);
            let mut decl = ClassDecl::new(class_name, superclass).unwrap();
            decl.add_method(
                sel!(screenDidChange:),
                screen_did_change as extern "C" fn(&Object, Sel, id),
            );
            let observer_class = decl.register();
            observer = msg_send![observer_class, new];
        }

        // Register for screen change notifications
        let notification_center: id = msg_send![class!(NSNotificationCenter), defaultCenter];
        let notification_name =
            NSString::alloc(nil).init_str("NSApplicationDidChangeScreenParametersNotification");

        let _: () = msg_send![notification_center, addObserver:observer
            selector:sel!(screenDidChange:)
            name:notification_name
            object:nil];

        // Retain observer to prevent deallocation
        let _: () = msg_send![observer, retain];

        log::info!("Screen change observer registered");
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn setup_screen_change_observer() {
    log::warn!("Screen change observer is only supported on macOS");
}

/// A menu bar submenu that selects one value of a setting.
#[cfg(target_os = "macos")]
struct MenuSetting {
    title: &'static str,
    current: &'static AtomicU32,
    save: fn(&mut UserPreferences, u32),
    options: Vec<(String, u32)>,
}

#[cfg(target_os = "macos")]
fn menu_settings() -> &'static [MenuSetting] {
    fn setting(
        title: &'static str,
        current: &'static AtomicU32,
        save: fn(&mut UserPreferences, u32),
        labels: &[&str],
    ) -> MenuSetting {
        let options = labels.iter().map(|label| label.to_string()).zip(0..);
        MenuSetting {
            title,
            current,
            save,
            options: options.collect(),
        }
    }
    static SETTINGS: OnceLock<Vec<MenuSetting>> = OnceLock::new();
    SETTINGS.get_or_init(|| {
        // Keep a custom rate from the command line or preferences selectable.
        let mut rates = vec![15, 30, 60, CURRENT_FPS.load(Ordering::SeqCst)];
        rates.sort();
        rates.dedup();
        vec![
            setting(
                "Animation",
                &CURRENT_ANIMATION,
                |prefs, value| prefs.animation = value,
                &flux::settings::Animation::LABELS,
            ),
            setting(
                "Animation Speed",
                &CURRENT_ANIMATION_SPEED,
                |prefs, value| prefs.animation_speed = value,
                &SPEED_LABELS,
            ),
            MenuSetting {
                title: "Color Scheme",
                current: &CURRENT_COLOR_SCHEME,
                save: |prefs, value| prefs.color_scheme = value,
                options: PALETTE_PRESETS
                    .iter()
                    .map(|entry| (entry.1.to_string(), entry.0))
                    .collect(),
            },
            setting(
                "Density",
                &CURRENT_DENSITY,
                |prefs, value| prefs.density = value,
                &["Sparse", "Normal", "Dense"],
            ),
            setting(
                "Noise Strength",
                &CURRENT_NOISE_STRENGTH,
                |prefs, value| prefs.noise_strength = value,
                &["Low", "Medium", "High", "Max"],
            ),
            setting(
                "Line Length",
                &CURRENT_LINE_LENGTH,
                |prefs, value| prefs.line_length = value,
                &["Short", "Medium", "Long", "Extra Long"],
            ),
            setting(
                "Line Width",
                &CURRENT_LINE_WIDTH,
                |prefs, value| prefs.line_width = value,
                &["Thin", "Medium", "Thick"],
            ),
            setting(
                "View Scale",
                &CURRENT_VIEW_SCALE,
                |prefs, value| prefs.view_scale = value,
                &["Compact", "Normal", "Wide"],
            ),
            setting(
                "Brightness",
                &CURRENT_BRIGHTNESS,
                |prefs, value| prefs.brightness = value,
                &["Dim", "Normal", "Bright", "Vivid"],
            ),
            MenuSetting {
                title: "Frame Rate",
                current: &CURRENT_FPS,
                save: |prefs, value| prefs.fps = value,
                options: rates
                    .into_iter()
                    .map(|fps| (format!("{fps} FPS"), fps))
                    .collect(),
            },
        ]
    })
}

// An item tag holds the setting index and the value. Index 0 is reserved for other
// items, because separators have tag 0.
#[cfg(target_os = "macos")]
const TAG_STRIDE: i64 = 1000;
#[cfg(target_os = "macos")]
const LOGIN_TAG: i64 = 1;
#[cfg(target_os = "macos")]
fn setting_tag(index: usize, value: u32) -> i64 {
    (index as i64 + 1) * TAG_STRIDE + value as i64
}
#[cfg(target_os = "macos")]
fn setting_from_tag(tag: i64) -> Option<(&'static MenuSetting, u32)> {
    let index = usize::try_from(tag / TAG_STRIDE).ok()?.checked_sub(1)?;
    let value = u32::try_from(tag % TAG_STRIDE).ok()?;
    Some((menu_settings().get(index)?, value))
}

#[cfg(target_os = "macos")]
fn choose_custom_image() {
    // Decode on a separate thread to keep the menu and the animation responsive.
    std::thread::spawn(|| {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
            .set_title("Choose an image for color theme")
            .pick_file()
        else {
            return;
        };
        match extract_colors_from_image(&path) {
            Ok(wheel) => {
                *custom_color_wheel()
                    .lock()
                    .unwrap_or_else(|err| err.into_inner()) = Some(wheel);
                update_preferences(|prefs| {
                    prefs.color_scheme = CUSTOM_COLOR_SCHEME;
                    prefs.custom_color_wheel = Some(wheel);
                    prefs.custom_image_path = Some(path.to_string_lossy().to_string());
                });
                CURRENT_COLOR_SCHEME.store(CUSTOM_COLOR_SCHEME, Ordering::SeqCst);
                SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                wake();
                log::info!("Custom color theme extracted from: {path:?}");
            }
            Err(err) => log::error!("Failed to extract colors: {err}"),
        }
    });
}

/// Setup macOS menu bar item for wallpaper control
#[cfg(target_os = "macos")]
pub(crate) fn setup_menu_bar() {
    use cocoa::appkit::{NSMenu, NSMenuItem, NSStatusBar};
    use cocoa::base::{id, nil, NO};
    use cocoa::foundation::{NSAutoreleasePool, NSString};
    use objc::declare::ClassDecl;
    use objc::runtime::{Object, Sel};
    use objc::{class, msg_send, sel, sel_impl};

    extern "C" fn quit(_: &Object, _: Sel, _: id) {
        log::info!("Quit requested from menu bar");
        SHOULD_QUIT.store(true, Ordering::SeqCst);
        wake();
    }
    extern "C" fn toggle_login(_: &Object, _: Sel, _: id) {
        if is_launch_at_login_enabled() {
            disable_launch_at_login();
        } else {
            enable_launch_at_login();
        }
    }
    extern "C" fn custom_image(_: &Object, _: Sel, _: id) {
        choose_custom_image();
    }
    extern "C" fn select(_: &Object, _: Sel, sender: id) {
        let tag: i64 = unsafe { msg_send![sender, tag] };
        if let Some((setting, value)) = setting_from_tag(tag) {
            log::info!("{} changed to {value}", setting.title);
            setting.current.store(value, Ordering::SeqCst);
            SETTINGS_CHANGED.store(true, Ordering::SeqCst);
            wake();
            update_preferences(|prefs| (setting.save)(prefs, value));
        }
    }
    // Each menu reads the committed state when it opens, so handlers do not
    // update check marks. This includes asynchronous custom image selection.
    extern "C" fn menu_will_open(_: &Object, _: Sel, menu: id) {
        unsafe {
            let count: i64 = msg_send![menu, numberOfItems];
            for index in 0..count {
                let item: id = msg_send![menu, itemAtIndex: index];
                let tag: i64 = msg_send![item, tag];
                let checked = match setting_from_tag(tag) {
                    Some((setting, value)) => setting.current.load(Ordering::SeqCst) == value,
                    None => tag == LOGIN_TAG && is_launch_at_login_enabled(),
                };
                let _: () = msg_send![item, setState: checked as i64];
            }
        }
    }

    unsafe fn string(text: &str) -> id {
        NSString::alloc(nil).init_str(text).autorelease()
    }
    unsafe fn new_menu(handler: id) -> id {
        let menu = NSMenu::new(nil).autorelease();
        let _: () = msg_send![menu, setDelegate: handler];
        let _: () = msg_send![menu, setAutoenablesItems: NO];
        menu
    }
    unsafe fn add_item(menu: id, handler: id, title: &str, action: Sel, key: &str, tag: i64) {
        let item = NSMenuItem::alloc(nil)
            .initWithTitle_action_keyEquivalent_(string(title), action, string(key))
            .autorelease();
        let _: () = msg_send![item, setTarget: handler];
        let _: () = msg_send![item, setTag: tag];
        menu.addItem_(item);
    }

    unsafe {
        let _pool = NSAutoreleasePool::new(nil);

        // Ensure NSApplication is initialized for LSUIElement apps
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, setActivationPolicy: 1i64]; // NSApplicationActivationPolicyAccessory

        let mut decl = ClassDecl::new("DriftMenuHandler", class!(NSObject)).unwrap();
        for (selector, action) in [
            (
                sel!(selectSetting:),
                select as extern "C" fn(&Object, Sel, id),
            ),
            (sel!(chooseCustomImage:), custom_image),
            (sel!(toggleLogin:), toggle_login),
            (sel!(quitApp:), quit),
            (sel!(menuWillOpen:), menu_will_open),
        ] {
            decl.add_method(selector, action);
        }
        // Targets and delegates are weak. This +1 reference keeps the handler alive.
        let handler: id = msg_send![decl.register(), new];

        let menu = new_menu(handler);
        for (index, setting) in menu_settings().iter().enumerate() {
            let submenu = new_menu(handler);
            for (label, value) in &setting.options {
                let tag = setting_tag(index, *value);
                add_item(submenu, handler, label, sel!(selectSetting:), "", tag);
            }
            if std::ptr::eq(setting.current, &CURRENT_COLOR_SCHEME) {
                submenu.addItem_(NSMenuItem::separatorItem(nil));
                let tag = setting_tag(index, CUSTOM_COLOR_SCHEME);
                add_item(
                    submenu,
                    handler,
                    "Custom Image...",
                    sel!(chooseCustomImage:),
                    "",
                    tag,
                );
            }
            let root = NSMenuItem::new(nil).autorelease();
            let _: () = msg_send![root, setTitle: string(setting.title)];
            let _: () = msg_send![root, setSubmenu: submenu];
            menu.addItem_(root);
        }
        menu.addItem_(NSMenuItem::separatorItem(nil));
        add_item(
            menu,
            handler,
            "Launch at Login",
            sel!(toggleLogin:),
            "",
            LOGIN_TAG,
        );
        menu.addItem_(NSMenuItem::separatorItem(nil));
        add_item(menu, handler, "Quit DriftPaper", sel!(quitApp:), "q", 0);

        // The status bar does not own its items. Retain this one for the process lifetime.
        let status_item: id = NSStatusBar::systemStatusBar(nil).statusItemWithLength_(50.0);
        let _: () = msg_send![status_item, retain];
        let button: id = msg_send![status_item, button];
        let _: () = msg_send![button, setTitle: string("Drift")];
        let _: () = msg_send![status_item, setMenu: menu];
        log::info!("Menu bar item created");
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[test]
    fn menu_tags_identify_every_setting_value() {
        for (index, setting) in menu_settings().iter().enumerate() {
            for (_, value) in &setting.options {
                let (found, decoded) = setting_from_tag(setting_tag(index, *value)).unwrap();
                assert_eq!((found.title, decoded), (setting.title, *value));
            }
        }
        for tag in [-1, 0, LOGIN_TAG, setting_tag(menu_settings().len(), 0)] {
            assert!(setting_from_tag(tag).is_none());
        }
    }
    #[test]
    fn menu_saves_each_setting_to_its_own_preference() {
        for setting in menu_settings() {
            for (_, value) in &setting.options {
                let mut prefs = UserPreferences::default();
                (setting.save)(&mut prefs, *value);
                let saved = match setting.title {
                    "Animation" => prefs.animation,
                    "Animation Speed" => prefs.animation_speed,
                    "Color Scheme" => prefs.color_scheme,
                    "Density" => prefs.density,
                    "Noise Strength" => prefs.noise_strength,
                    "Line Length" => prefs.line_length,
                    "Line Width" => prefs.line_width,
                    "View Scale" => prefs.view_scale,
                    "Brightness" => prefs.brightness,
                    "Frame Rate" => prefs.fps,
                    title => panic!("untested menu setting {title}"),
                };
                assert_eq!(saved, *value, "{}", setting.title);
            }
        }
    }
}

// ==================== Windows Startup Registry ====================

#[cfg(target_os = "windows")]
fn is_run_on_login_enabled() -> bool {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run") {
        key.get_value::<String, _>("DriftPaper").is_ok()
    } else {
        false
    }
}

#[cfg(target_os = "windows")]
fn set_run_on_login(enable: bool) {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        KEY_SET_VALUE | KEY_QUERY_VALUE,
    ) {
        if enable {
            // Get the current executable path
            if let Ok(exe_path) = std::env::current_exe() {
                let path_str = exe_path.to_string_lossy().to_string();
                if let Err(e) = key.set_value("DriftPaper", &path_str) {
                    log::error!("Failed to set run on login: {}", e);
                } else {
                    log::info!("Run on login enabled: {}", path_str);
                }
            }
        } else {
            if let Err(e) = key.delete_value("DriftPaper") {
                log::warn!("Failed to remove run on login (may not exist): {}", e);
            } else {
                log::info!("Run on login disabled");
            }
        }
    } else {
        log::error!("Failed to open registry key for run on login");
    }
}

// ==================== Windows System Tray ====================

#[cfg(target_os = "windows")]
pub(crate) fn setup_menu_bar() -> Option<tray_icon::TrayIcon> {
    use muda::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
    use tray_icon::{Icon, TrayIconBuilder};

    let prefs = load_preferences();

    // Load cached custom color wheel if available, or fall back
    if prefs.color_scheme == 4 {
        if let Some(wheel) = prefs.custom_color_wheel {
            if let Ok(mut guard) = custom_color_wheel().lock() {
                *guard = Some(wheel);
            }
            log::info!("Loaded cached custom color wheel from preferences (Windows)");
        }
    }

    // Load preferences into atomics
    CURRENT_DENSITY.store(prefs.density, Ordering::SeqCst);
    CURRENT_NOISE_STRENGTH.store(prefs.noise_strength, Ordering::SeqCst);
    CURRENT_LINE_LENGTH.store(prefs.line_length, Ordering::SeqCst);
    CURRENT_LINE_WIDTH.store(prefs.line_width, Ordering::SeqCst);
    CURRENT_VIEW_SCALE.store(prefs.view_scale, Ordering::SeqCst);
    CURRENT_BRIGHTNESS.store(prefs.brightness, Ordering::SeqCst);

    // Create menu
    let menu = Menu::new();

    // Color Scheme submenu
    let color_submenu = Submenu::new("Color Scheme", true);
    let mut color_values: Vec<_> = PALETTE_PRESETS.iter().map(|entry| entry.0).collect();
    let mut color_items: Vec<_> = PALETTE_PRESETS
        .iter()
        .map(|&(id, label, _, _)| {
            CheckMenuItem::new(
                label,
                true,
                CURRENT_COLOR_SCHEME.load(Ordering::SeqCst) == id,
                None,
            )
        })
        .collect();
    for item in &color_items {
        let _ = color_submenu.append(item);
    }
    let _ = color_submenu.append(&muda::PredefinedMenuItem::separator());
    let custom = CheckMenuItem::new(
        "Custom Image...",
        true,
        CURRENT_COLOR_SCHEME.load(Ordering::SeqCst) == 4,
        None,
    );
    let _ = color_submenu.append(&custom);
    color_items.push(custom);
    color_values.push(4);
    let _ = menu.append(&color_submenu);

    // Density submenu
    let density_submenu = Submenu::new("Density", true);
    let density_sparse = CheckMenuItem::new("Sparse", true, prefs.density == 0, None);
    let density_normal = CheckMenuItem::new("Normal", true, prefs.density == 1, None);
    let density_dense = CheckMenuItem::new("Dense", true, prefs.density == 2, None);
    let _ = density_submenu.append(&density_sparse);
    let _ = density_submenu.append(&density_normal);
    let _ = density_submenu.append(&density_dense);
    let _ = menu.append(&density_submenu);

    // Noise Strength submenu
    let noise_submenu = Submenu::new("Noise Strength", true);
    let noise_low = CheckMenuItem::new("Low", true, prefs.noise_strength == 0, None);
    let noise_medium = CheckMenuItem::new("Medium", true, prefs.noise_strength == 1, None);
    let noise_high = CheckMenuItem::new("High", true, prefs.noise_strength == 2, None);
    let noise_max = CheckMenuItem::new("Max", true, prefs.noise_strength == 3, None);
    let _ = noise_submenu.append(&noise_low);
    let _ = noise_submenu.append(&noise_medium);
    let _ = noise_submenu.append(&noise_high);
    let _ = noise_submenu.append(&noise_max);
    let _ = menu.append(&noise_submenu);

    // Line Length submenu
    let length_submenu = Submenu::new("Line Length", true);
    let length_short = CheckMenuItem::new("Short", true, prefs.line_length == 0, None);
    let length_medium = CheckMenuItem::new("Medium", true, prefs.line_length == 1, None);
    let length_long = CheckMenuItem::new("Long", true, prefs.line_length == 2, None);
    let length_extra = CheckMenuItem::new("Extra Long", true, prefs.line_length == 3, None);
    let _ = length_submenu.append(&length_short);
    let _ = length_submenu.append(&length_medium);
    let _ = length_submenu.append(&length_long);
    let _ = length_submenu.append(&length_extra);
    let _ = menu.append(&length_submenu);

    // Line Width submenu
    let width_submenu = Submenu::new("Line Width", true);
    let width_thin = CheckMenuItem::new("Thin", true, prefs.line_width == 0, None);
    let width_medium = CheckMenuItem::new("Medium", true, prefs.line_width == 1, None);
    let width_thick = CheckMenuItem::new("Thick", true, prefs.line_width == 2, None);
    let _ = width_submenu.append(&width_thin);
    let _ = width_submenu.append(&width_medium);
    let _ = width_submenu.append(&width_thick);
    let _ = menu.append(&width_submenu);

    // View Scale submenu
    let scale_submenu = Submenu::new("View Scale", true);
    let scale_compact = CheckMenuItem::new("Compact", true, prefs.view_scale == 0, None);
    let scale_normal = CheckMenuItem::new("Normal", true, prefs.view_scale == 1, None);
    let scale_wide = CheckMenuItem::new("Wide", true, prefs.view_scale == 2, None);
    let _ = scale_submenu.append(&scale_compact);
    let _ = scale_submenu.append(&scale_normal);
    let _ = scale_submenu.append(&scale_wide);
    let _ = menu.append(&scale_submenu);

    // Brightness submenu
    let brightness_submenu = Submenu::new("Brightness", true);
    let brightness_dim = CheckMenuItem::new("Dim", true, prefs.brightness == 0, None);
    let brightness_normal = CheckMenuItem::new("Normal", true, prefs.brightness == 1, None);
    let brightness_bright = CheckMenuItem::new("Bright", true, prefs.brightness == 2, None);
    let brightness_vivid = CheckMenuItem::new("Vivid", true, prefs.brightness == 3, None);
    let _ = brightness_submenu.append(&brightness_dim);
    let _ = brightness_submenu.append(&brightness_normal);
    let _ = brightness_submenu.append(&brightness_bright);
    let _ = brightness_submenu.append(&brightness_vivid);
    let _ = menu.append(&brightness_submenu);

    let _ = menu.append(&PredefinedMenuItem::separator());

    let fps_submenu = Submenu::new("Frame Rate", true);
    let mut fps_values = vec![15u32, 30, 60];
    let current_fps = CURRENT_FPS.load(Ordering::SeqCst);
    if !fps_values.contains(&current_fps) {
        fps_values.push(current_fps);
        fps_values.sort();
    }
    let animation_submenu = Submenu::new("Animation", true);
    let animation_items: Vec<_> = flux::settings::Animation::LABELS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            CheckMenuItem::new(
                *name,
                true,
                i as u32 == CURRENT_ANIMATION.load(Ordering::SeqCst),
                None,
            )
        })
        .collect();
    for item in &animation_items {
        let _ = animation_submenu.append(item);
    }
    let _ = menu.append(&animation_submenu);
    let speed_submenu = Submenu::new("Animation Speed", true);
    let speed_items: Vec<_> = SPEED_LABELS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            CheckMenuItem::new(
                *name,
                true,
                i as u32 == CURRENT_ANIMATION_SPEED.load(Ordering::SeqCst),
                None,
            )
        })
        .collect();
    for item in &speed_items {
        let _ = speed_submenu.append(item);
    }
    let _ = menu.append(&speed_submenu);

    let fps_items: Vec<_> = fps_values
        .iter()
        .map(|&fps| CheckMenuItem::new(format!("{fps} FPS"), true, fps == current_fps, None))
        .collect();
    for item in &fps_items {
        let _ = fps_submenu.append(item);
    }
    let _ = menu.append(&fps_submenu);

    // Run on Login item
    let run_on_login_enabled = is_run_on_login_enabled();
    let run_on_login_item = CheckMenuItem::new("Run on Login", true, run_on_login_enabled, None);
    let _ = menu.append(&run_on_login_item);

    let _ = menu.append(&PredefinedMenuItem::separator());

    // Quit item
    let quit_item = MenuItem::new("Quit DriftPaper", true, None);
    let quit_id = quit_item.id().clone();
    let _ = menu.append(&quit_item);

    // Try to load the app icon from embedded bytes, fall back to simple icon
    let icon = {
        // Embed the 32x32 PNG icon at compile time
        let icon_bytes = include_bytes!("../Assets.xcassets/AppIcon.appiconset/32.png");
        match image::load_from_memory(icon_bytes) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let (width, height) = rgba.dimensions();
                Icon::from_rgba(rgba.into_raw(), width, height).unwrap_or_else(|_| {
                    let icon_data = vec![255u8; 32 * 32 * 4];
                    Icon::from_rgba(icon_data, 32, 32).expect("Failed to create fallback icon")
                })
            }
            Err(_) => {
                let icon_data = vec![255u8; 32 * 32 * 4];
                Icon::from_rgba(icon_data, 32, 32).expect("Failed to create fallback icon")
            }
        }
    };

    // Build tray icon - must be kept alive for the duration of the program
    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("DriftPaper - Right-click for settings")
        .with_icon(icon)
        .build()
        .expect("Failed to create tray icon");

    log::info!("Windows system tray created");

    MENU_GROUPS.with(|groups| {
        *groups.borrow_mut() = vec![
            (
                color_items.clone(),
                &CURRENT_COLOR_SCHEME,
                color_values.clone(),
            ),
            (
                vec![
                    density_sparse.clone(),
                    density_normal.clone(),
                    density_dense.clone(),
                ],
                &CURRENT_DENSITY,
                vec![0, 1, 2],
            ),
            (
                vec![
                    noise_low.clone(),
                    noise_medium.clone(),
                    noise_high.clone(),
                    noise_max.clone(),
                ],
                &CURRENT_NOISE_STRENGTH,
                vec![0, 1, 2, 3],
            ),
            (
                vec![
                    length_short.clone(),
                    length_medium.clone(),
                    length_long.clone(),
                    length_extra.clone(),
                ],
                &CURRENT_LINE_LENGTH,
                vec![0, 1, 2, 3],
            ),
            (
                vec![
                    width_thin.clone(),
                    width_medium.clone(),
                    width_thick.clone(),
                ],
                &CURRENT_LINE_WIDTH,
                vec![0, 1, 2],
            ),
            (
                vec![
                    scale_compact.clone(),
                    scale_normal.clone(),
                    scale_wide.clone(),
                ],
                &CURRENT_VIEW_SCALE,
                vec![0, 1, 2],
            ),
            (
                vec![
                    brightness_dim.clone(),
                    brightness_normal.clone(),
                    brightness_bright.clone(),
                    brightness_vivid.clone(),
                ],
                &CURRENT_BRIGHTNESS,
                vec![0, 1, 2, 3],
            ),
            (fps_items.clone(), &CURRENT_FPS, fps_values.clone()),
            (
                animation_items.clone(),
                &CURRENT_ANIMATION,
                (0..flux::settings::Animation::ALL.len() as u32).collect(),
            ),
            (speed_items.clone(), &CURRENT_ANIMATION_SPEED, vec![0, 1, 2]),
        ];
    });
    let animation_ids: Vec<_> = animation_items
        .iter()
        .map(|item| item.id().0.clone())
        .collect();
    let speed_ids: Vec<_> = speed_items.iter().map(|item| item.id().0.clone()).collect();
    let fps_ids: Vec<_> = fps_items.iter().map(|item| item.id().0.clone()).collect();

    // Extract string IDs before spawning thread (MenuId contains Rc which is not Send)
    let color_ids: Vec<_> = color_items.iter().map(|item| item.id().0.clone()).collect();
    let density_ids: Vec<String> = [&density_sparse, &density_normal, &density_dense]
        .iter()
        .map(|item| item.id().0.clone())
        .collect();
    let noise_ids: Vec<String> = [&noise_low, &noise_medium, &noise_high, &noise_max]
        .iter()
        .map(|item| item.id().0.clone())
        .collect();
    let length_ids: Vec<String> = [&length_short, &length_medium, &length_long, &length_extra]
        .iter()
        .map(|item| item.id().0.clone())
        .collect();
    let width_ids: Vec<String> = [&width_thin, &width_medium, &width_thick]
        .iter()
        .map(|item| item.id().0.clone())
        .collect();
    let scale_ids: Vec<String> = [&scale_compact, &scale_normal, &scale_wide]
        .iter()
        .map(|item| item.id().0.clone())
        .collect();
    let brightness_ids: Vec<String> = [
        &brightness_dim,
        &brightness_normal,
        &brightness_bright,
        &brightness_vivid,
    ]
    .iter()
    .map(|item| item.id().0.clone())
    .collect();
    let run_on_login_id_str = run_on_login_item.id().0.clone();
    let quit_id_str = quit_id.0.clone();

    // Spawn thread to handle menu events
    std::thread::spawn(move || {
        use muda::MenuEvent;
        let menu_channel = MenuEvent::receiver();

        loop {
            if let Ok(event) = menu_channel.recv() {
                let id_str = &event.id.0;

                for (id, fps) in fps_ids.iter().zip(&fps_values) {
                    if id == id_str {
                        CURRENT_FPS.store(*fps, Ordering::SeqCst);
                        update_preferences(|prefs| prefs.fps = *fps);
                        wake();
                    }
                }
                for (ids, speed) in [(&animation_ids, false), (&speed_ids, true)] {
                    if let Some(index) = ids.iter().position(|id| id == id_str) {
                        if speed {
                            CURRENT_ANIMATION_SPEED.store(index as u32, Ordering::SeqCst);
                            update_preferences(|prefs| prefs.animation_speed = index as u32);
                        } else {
                            CURRENT_ANIMATION.store(index as u32, Ordering::SeqCst);
                            update_preferences(|prefs| prefs.animation = index as u32);
                        }
                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                        wake();
                    }
                }
                // Check color scheme
                for (color_id, &scheme) in color_ids.iter().zip(&color_values) {
                    if id_str == color_id {
                        if scheme == 4 {
                            // Custom Image - open file dialog
                            let dialog = rfd::FileDialog::new()
                                .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"])
                                .set_title("Choose an image for color theme");
                            if let Some(path) = dialog.pick_file() {
                                match extract_colors_from_image(&path) {
                                    Ok(wheel) => {
                                        if let Ok(mut guard) = custom_color_wheel().lock() {
                                            *guard = Some(wheel);
                                        }
                                        update_preferences(|prefs| {
                                            prefs.color_scheme = 4;
                                            prefs.custom_color_wheel = Some(wheel);
                                            prefs.custom_image_path =
                                                Some(path.to_string_lossy().to_string());
                                        });
                                        CURRENT_COLOR_SCHEME.store(4, Ordering::SeqCst);
                                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                                        wake();
                                        log::info!("Custom color theme extracted from: {:?}", path);
                                    }
                                    Err(e) => {
                                        log::error!("Failed to extract colors: {}", e);
                                        continue;
                                    }
                                }
                            } else {
                                log::info!("Custom image file dialog cancelled");
                                continue;
                            }
                        } else {
                            CURRENT_COLOR_SCHEME.store(scheme, Ordering::SeqCst);
                            SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                            wake();
                            update_preferences(|prefs| {
                                prefs.color_scheme = scheme;
                            });
                        }
                        log::info!("Color scheme changed to {}", scheme);
                    }
                }

                // Check density
                for (i, density_id) in density_ids.iter().enumerate() {
                    if id_str == density_id {
                        CURRENT_DENSITY.store(i as u32, Ordering::SeqCst);
                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                        wake();
                        update_preferences(|prefs| {
                            prefs.density = i as u32;
                        });
                        log::info!("Density changed to {}", i);
                    }
                }

                // Check noise
                for (i, noise_id) in noise_ids.iter().enumerate() {
                    if id_str == noise_id {
                        CURRENT_NOISE_STRENGTH.store(i as u32, Ordering::SeqCst);
                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                        wake();
                        update_preferences(|prefs| {
                            prefs.noise_strength = i as u32;
                        });
                        log::info!("Noise strength changed to {}", i);
                    }
                }

                // Check line length
                for (i, length_id) in length_ids.iter().enumerate() {
                    if id_str == length_id {
                        CURRENT_LINE_LENGTH.store(i as u32, Ordering::SeqCst);
                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                        wake();
                        update_preferences(|prefs| {
                            prefs.line_length = i as u32;
                        });
                        log::info!("Line length changed to {}", i);
                    }
                }

                // Check line width
                for (i, width_id) in width_ids.iter().enumerate() {
                    if id_str == width_id {
                        CURRENT_LINE_WIDTH.store(i as u32, Ordering::SeqCst);
                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                        wake();
                        update_preferences(|prefs| {
                            prefs.line_width = i as u32;
                        });
                        log::info!("Line width changed to {}", i);
                    }
                }

                // Check view scale
                for (i, scale_id) in scale_ids.iter().enumerate() {
                    if id_str == scale_id {
                        CURRENT_VIEW_SCALE.store(i as u32, Ordering::SeqCst);
                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                        wake();
                        update_preferences(|prefs| {
                            prefs.view_scale = i as u32;
                        });
                        log::info!("View scale changed to {}", i);
                    }
                }

                // Check brightness
                for (i, brightness_id) in brightness_ids.iter().enumerate() {
                    if id_str == brightness_id {
                        CURRENT_BRIGHTNESS.store(i as u32, Ordering::SeqCst);
                        SETTINGS_CHANGED.store(true, Ordering::SeqCst);
                        wake();
                        update_preferences(|prefs| {
                            prefs.brightness = i as u32;
                        });
                        log::info!("Brightness changed to {}", i);
                    }
                }

                // Check run on login toggle
                if id_str == &run_on_login_id_str {
                    // Toggle the current state
                    let currently_enabled = is_run_on_login_enabled();
                    set_run_on_login(!currently_enabled);
                    update_preferences(|prefs| {
                        prefs.run_on_login = !currently_enabled;
                    });
                    log::info!("Run on login toggled to {}", !currently_enabled);
                }

                // Check quit
                if id_str == &quit_id_str {
                    log::info!("Quit requested from tray");
                    SHOULD_QUIT.store(true, Ordering::SeqCst);
                    wake();
                    break;
                }
            }
        }
    });

    Some(tray_icon)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn setup_menu_bar() {
    log::warn!("System tray is only supported on macOS and Windows");
}

#[cfg(target_os = "windows")]
type MenuGroup = (Vec<muda::CheckMenuItem>, &'static AtomicU32, Vec<u32>);
#[cfg(target_os = "windows")]
thread_local! { static MENU_GROUPS: std::cell::RefCell<Vec<MenuGroup>> = const { std::cell::RefCell::new(Vec::new()) }; }

pub(crate) fn sync_menu_state() {
    #[cfg(target_os = "windows")]
    MENU_GROUPS.with(|groups| {
        for (items, current, values) in groups.borrow().iter() {
            for (item, value) in items.iter().zip(values) {
                let checked = current.load(Ordering::SeqCst) == *value;
                if item.is_checked() != checked {
                    item.set_checked(checked);
                }
            }
        }
    });
}
