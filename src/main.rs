#[cfg(feature = "desktop")]
fn main() {
    use dioxus::desktop::Config;
    use fileboxes::ui::{App, menu::menu_bar};
    dioxus::LaunchBuilder::desktop()
        .with_cfg(Config::new().with_menu(menu_bar()))
        .launch(App);
}

#[cfg(not(feature = "desktop"))]
fn main() {
    dioxus::launch(fileboxes::ui::App);
}
