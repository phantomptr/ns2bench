//! Linux AppImage: the window gets the title bar buttons the desktop asks for.
//!
//! On Wayland, GTK draws the title bar. The AppImage brings its own GNOME defaults, which say
//! "close" only and hide the distribution's (Ubuntu's: minimize, maximize, close). So ask the
//! host's own settings and tell GTK. The .deb uses the host's GTK and needs none of this.

use gtk::prelude::*;

const ALL_BUTTONS: &str = ":minimize,maximize,close";

/// Call after GTK has started and before a window is made.
pub fn use_the_desktops_buttons() {
    let Some(appdir) = std::env::var("APPDIR").ok().filter(|d| !d.is_empty()) else { return };
    if std::env::var_os("APPIMAGE").is_none() { return; }
    let Some(settings) = gtk::Settings::default() else { return };
    let now = settings.gtk_decoration_layout().map(|l| l.to_string()).unwrap_or_default();
    let gnome = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').any(|d| d.eq_ignore_ascii_case("gnome"));
    let host = if gnome { host_layout(&appdir) } else { None };
    if let Some(layout) = layout_for(&now, host.as_deref()) {
        settings.set_gtk_decoration_layout(Some(&layout));
    }
}

/// The layout to set, if GTK's own should change. GNOME's setting counts as it is, also when it
/// leaves out buttons; elsewhere nobody maintains it, so only make sure the buttons are there.
fn layout_for(now: &str, host: Option<&str>) -> Option<String> {
    match host {
        Some(h) => (h != now).then(|| h.to_string()),
        None => (!now.contains("minimize")).then(|| ALL_BUTTONS.to_string()),
    }
}

/// The host's setting, read by the host's own tool without the AppImage's files in its way.
fn host_layout(appdir: &str) -> Option<String> {
    let mut cmd = std::process::Command::new("/usr/bin/gsettings");
    cmd.args(["get", "org.gnome.desktop.wm.preferences", "button-layout"]);
    for var in ["LD_LIBRARY_PATH", "LD_PRELOAD", "GSETTINGS_SCHEMA_DIR", "GIO_MODULE_DIR"] {
        cmd.env_remove(var);
    }
    match without_appdir(&std::env::var("XDG_DATA_DIRS").unwrap_or_default(), appdir) {
        Some(dirs) => cmd.env("XDG_DATA_DIRS", dirs),
        None => cmd.env_remove("XDG_DATA_DIRS"),
    };
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    parse(&String::from_utf8_lossy(&out.stdout))
}

fn without_appdir(dirs: &str, appdir: &str) -> Option<String> {
    let kept: Vec<_> = dirs.split(':').filter(|d| !d.is_empty() && !std::path::Path::new(d).starts_with(appdir)).collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

/// `':minimize,maximize,close'` as gsettings prints it.
fn parse(out: &str) -> Option<String> {
    let v = out.trim().strip_prefix('\'')?.strip_suffix('\'')?;
    v.contains(':').then(|| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktops_buttons_win_over_the_appimages() {
        // Ubuntu
        assert_eq!(layout_for("menu:close", parse("':minimize,maximize,close'\n").as_deref()).as_deref(), Some(ALL_BUTTONS));
        // buttons on the left, and a GNOME that only wants close: as the person set it
        assert_eq!(layout_for("menu:close", Some("close,minimize:")).as_deref(), Some("close,minimize:"));
        assert_eq!(layout_for("menu:close", Some("menu:close")), None);
        // another desktop, or no answer
        assert_eq!(layout_for("menu:close", None).as_deref(), Some(ALL_BUTTONS));
        assert_eq!(layout_for("close,minimize:", None), None);
        assert_eq!(parse("No such schema"), None);
    }

    #[test]
    fn the_hosts_tool_does_not_see_the_appimages_files() {
        assert_eq!(without_appdir("/tmp/.mount_x/usr/share/:/tmp/.mount_x//usr/share:/usr/share::/usr/local/share", "/tmp/.mount_x").as_deref(), Some("/usr/share:/usr/local/share"));
        assert_eq!(without_appdir("/tmp/.mount_x/usr/share", "/tmp/.mount_x"), None);
    }
}
