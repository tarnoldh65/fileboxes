//! Light, dark, and system display modes. The colors themselves are in `main.css`.

use dioxus::prelude::*;

use super::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Light,
    Dark,
    /// Whichever the computer is set to.
    System,
}

/// The View menu's items in order, each with its label.
pub const MODES: [(&str, Mode); 3] = [
    ("Light", Mode::Light),
    ("Dark", Mode::Dark),
    ("System", Mode::System),
];

pub fn mode(label: &str) -> Option<Mode> {
    MODES.iter().find(|(l, _)| *l == label).map(|(_, m)| *m)
}

/// Changes the mode and remembers it in the browser's storage.
pub fn choose(mut state: AppState, mode: Mode) {
    state.mode.set(mode);
    document::eval(&format!("localStorage.setItem('display', '{mode:?}');"));
}

/// Restores the remembered mode, and shows the current one.
pub fn use_display(mut state: AppState) {
    use_future(move || async move {
        let label = document::eval("return localStorage.getItem('display') ?? '';");
        if let Some(mode) = label.join::<String>().await.ok().and_then(|l| mode(&l)) {
            state.mode.set(mode);
        }
    });
    use_effect(move || {
        let mode = (state.mode)();
        document::eval(&format!(
            "document.documentElement.dataset.display = '{mode:?}';"
        ));
        #[cfg(feature = "desktop")]
        {
            use dioxus::desktop::tao::window::Theme;
            // The title bar.
            dioxus::desktop::window().set_theme(match mode {
                Mode::Light => Some(Theme::Light),
                Mode::Dark => Some(Theme::Dark),
                Mode::System => None,
            });
            super::menu::check(mode);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_items_map_to_their_modes() {
        assert_eq!(mode("Light"), Some(Mode::Light));
        assert_eq!(mode("Dark"), Some(Mode::Dark));
        assert_eq!(mode("System"), Some(Mode::System));
        assert_eq!(mode("New"), None);
        // Modes are remembered by name.
        for (label, mode) in MODES {
            assert_eq!(label, format!("{mode:?}"));
        }
    }
}
