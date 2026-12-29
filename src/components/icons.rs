//! Line icons on a 16-point grid. They take the colour of the text they stand beside.

use rune::Icon;

macro_rules! icons {
    ($($(#[$doc:meta])* $name:ident $body:literal)*) => {
        $(
            $(#[$doc])*
            pub static $name: Icon = Icon {
                name: stringify!($name),
                view: 16.0,
                body: concat!(
                    r#"<g fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">"#,
                    $body,
                    "</g>"
                ),
            };
        )*

        #[cfg(test)]
        const ALL: &[&Icon] = &[$(&$name),*];
    };
}

icons! {
    // Pages.
    INSTANCES r#"<rect x="5" y="5.5" width="9" height="8" rx="1.5"/><path d="M2 10V4a1.5 1.5 0 0 1 1.5-1.5H10"/><path d="M5 8.3h9"/>"#
    PROFILES r#"<path d="M4 2.5h8a.8.8 0 0 1 .8.8v10.2L8 10.7l-4.8 2.8V3.3a.8.8 0 0 1 .8-.8z"/>"#
    QUEUE r#"<path d="M2.5 4h7M2.5 8h5M2.5 12h5"/><path d="M11 8v5.5M8.9 11.4 11 13.5l2.1-2.1"/>"#
    DIAGNOSTICS r#"<path d="M1.8 8.5h2.7l2-5.5 3 10 2-4.5h2.7"/>"#
    SETTINGS r#"<path d="M2.5 4.5h5M11 4.5h2.5M2.5 11.5H5M8.5 11.5h5"/><circle cx="9.2" cy="4.5" r="1.7"/><circle cx="6.8" cy="11.5" r="1.7"/>"#

    // Client actions.
    LAUNCH r#"<path d="M5 3.2v9.6a.4.4 0 0 0 .6.35l7.6-4.8a.4.4 0 0 0 0-.7L5.6 2.85a.4.4 0 0 0-.6.35z"/>"#
    /// Launches that follow each other.
    STAGGER r#"<path d="M2.5 3.5h5M5.5 8h5M8.5 12.5h5"/>"#
    FOCUS r#"<path d="M2.5 5.5v-2a1 1 0 0 1 1-1h2M10.5 2.5h2a1 1 0 0 1 1 1v2M13.5 10.5v2a1 1 0 0 1-1 1h-2M5.5 13.5h-2a1 1 0 0 1-1-1v-2"/><circle cx="8" cy="8" r="1.8"/>"#
    RESTART r#"<path d="M13.2 8a5.2 5.2 0 1 1-1.6-3.75"/><path d="M13.4 2.3v2.6h-2.6"/>"#
    STOP r#"<rect x="3.8" y="3.8" width="8.4" height="8.4" rx="1.3"/>"#
    INSPECT r#"<path d="M1.8 8S4 3.8 8 3.8 14.2 8 14.2 8 12 12.2 8 12.2 1.8 8 1.8 8z"/><circle cx="8" cy="8" r="1.9"/>"#
    KILL r#"<path d="M8 2v5.5"/><path d="M4.7 4.2a5.3 5.3 0 1 0 6.6 0"/>"#

    // Window layouts.
    GRID r#"<rect x="2.5" y="2.5" width="4.7" height="4.7" rx=".8"/><rect x="8.8" y="2.5" width="4.7" height="4.7" rx=".8"/><rect x="2.5" y="8.8" width="4.7" height="4.7" rx=".8"/><rect x="8.8" y="8.8" width="4.7" height="4.7" rx=".8"/>"#
    CASCADE r#"<path d="M2.5 9.5v-6a1 1 0 0 1 1-1h6"/><path d="M4.8 11.8V6a1 1 0 0 1 1-1h6"/><rect x="7.2" y="7.5" width="6.3" height="6" rx="1"/>"#
    SIDE_BY_SIDE r#"<rect x="2.5" y="3" width="4.7" height="10" rx=".8"/><rect x="8.8" y="3" width="4.7" height="10" rx=".8"/>"#

    // Status.
    LOCK r#"<rect x="3.2" y="7" width="9.6" height="6.5" rx="1.3"/><path d="M5.3 7V5a2.7 2.7 0 0 1 5.4 0v2"/>"#
    UNLOCK r#"<rect x="3.2" y="7" width="9.6" height="6.5" rx="1.3"/><path d="M5.3 7V5a2.7 2.7 0 0 1 5.2-1"/>"#
    SHIELD r#"<path d="M8 2l5 1.8v3.9c0 3-2 5.2-5 6.3-3-1.1-5-3.3-5-6.3V3.8z"/>"#
    WARNING r#"<path d="M7.1 2.9 1.9 12a1 1 0 0 0 .9 1.5h10.4a1 1 0 0 0 .9-1.5L8.9 2.9a1 1 0 0 0-1.8 0z"/><path d="M8 6.3v3.2M8 11.5v.1"/>"#
    ERROR r#"<circle cx="8" cy="8" r="5.8"/><path d="M8 5v3.6M8 10.9v.1"/>"#
    INFO r#"<circle cx="8" cy="8" r="5.8"/><path d="M8 7.4V11M8 5.1V5"/>"#
    CHECK r#"<path d="M3 8.5l3.3 3.3L13 4.8"/>"#
    MEMORY r#"<rect x="3.5" y="3.5" width="9" height="9" rx="1.3"/><path d="M6 1.8v1.7M10 1.8v1.7M6 12.5v1.7M10 12.5v1.7M1.8 6h1.7M1.8 10h1.7M12.5 6h1.7M12.5 10h1.7"/>"#
    CLOCK r#"<circle cx="8" cy="8" r="5.8"/><path d="M8 4.8V8l2.2 1.4"/>"#
    PAUSE r#"<path d="M5.5 3.5v9M10.5 3.5v9"/>"#
    SPINNER r#"<path d="M8 2.4A5.6 5.6 0 1 1 2.4 8"/>"#

    // Editing.
    PLUS r#"<path d="M8 3v10M3 8h10"/>"#
    MINUS r#"<path d="M3 8h10"/>"#
    CLOSE r#"<path d="M4 4l8 8M12 4l-8 8"/>"#
    EDIT r#"<path d="M10.6 3.2l2.2 2.2-7.3 7.3-2.8.6.6-2.8z"/>"#
    DUPLICATE r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.3"/><path d="M3.6 10.5A1.1 1.1 0 0 1 2.5 9.4V3.6a1.1 1.1 0 0 1 1.1-1.1h5.8a1.1 1.1 0 0 1 1.1 1.1"/><path d="M9.5 7.8v3.4M7.8 9.5h3.4"/>"#
    COPY r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.3"/><path d="M3.6 10.5A1.1 1.1 0 0 1 2.5 9.4V3.6a1.1 1.1 0 0 1 1.1-1.1h5.8a1.1 1.1 0 0 1 1.1 1.1"/>"#
    TRASH r#"<path d="M2.8 4.3h10.4M6.3 4.3V3a.7.7 0 0 1 .7-.7h2a.7.7 0 0 1 .7.7v1.3M4 4.3l.6 8.3a1 1 0 0 0 1 .9h4.8a1 1 0 0 0 1-.9l.6-8.3"/>"#
    TAG r#"<path d="M2.5 3.3v4.3a1 1 0 0 0 .3.7l5 5a1 1 0 0 0 1.4 0l4.1-4.1a1 1 0 0 0 0-1.4l-5-5a1 1 0 0 0-.7-.3H3.3a.8.8 0 0 0-.8.8z"/><path d="M5.4 5.4v.1"/>"#

    // Navigation and tools.
    SEARCH r#"<circle cx="7" cy="7" r="4.3"/><path d="M10.2 10.2l3.3 3.3"/>"#
    REFRESH r#"<path d="M2.8 8a5.2 5.2 0 0 1 8.9-3.7l1.5 1.5M13.2 8a5.2 5.2 0 0 1-8.9 3.7l-1.5-1.5"/><path d="M13.4 2.9v2.9h-2.9M2.6 13.1v-2.9h2.9"/>"#
    FOLDER r#"<path d="M2 12V4.2a1 1 0 0 1 1-1h3.2l1.6 1.8H13a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z"/>"#
    EXPORT r#"<path d="M8 9.8V2.5M5.2 5.2 8 2.5l2.8 2.7"/><path d="M2.8 9.5v2.7a1.1 1.1 0 0 0 1.1 1.1h8.2a1.1 1.1 0 0 0 1.1-1.1V9.5"/>"#
    EXTERNAL r#"<path d="M9 2.8h4.2V7M13 3 7.8 8.2"/><path d="M11.5 9.3v3a1 1 0 0 1-1 1H3.8a1 1 0 0 1-1-1V5.6a1 1 0 0 1 1-1h3"/>"#
    CHEVRON_UP r#"<path d="M4 10l4-4 4 4"/>"#
    CHEVRON_DOWN r#"<path d="M4 6l4 4 4-4"/>"#
    CHEVRON_LEFT r#"<path d="M10 4L6 8l4 4"/>"#
    CHEVRON_RIGHT r#"<path d="M6 4l4 4-4 4"/>"#
    SORT_UP r#"<path d="M8 12.8V3.4M4.8 6.5 8 3.3l3.2 3.2"/>"#
    SORT_DOWN r#"<path d="M8 3.2v9.4M4.8 9.5 8 12.7l3.2-3.2"/>"#
    SIDEBAR r#"<rect x="2" y="3" width="12" height="10" rx="1.4"/><path d="M6 3v10"/>"#
    /// The drawer at full height, and back again.
    EXPAND r#"<path d="M9.5 2.5h4v4M6.5 13.5h-4v-4M13.2 2.8 9.4 6.6M2.8 13.2l3.8-3.8"/>"#
    SHRINK r#"<path d="M13.5 6.5h-4v-4M2.5 9.5h4v4M9.8 6.2l3.7-3.7M6.2 9.8l-3.7 3.7"/>"#
    /// Keeps the newest log line in view.
    FOLLOW r#"<path d="M8 2.5v7.3M4.9 6.9 8 10l3.1-3.1M3 13.3h10"/>"#
    ROWS_COMPACT r#"<path d="M2.5 3h11M2.5 6.3h11M2.5 9.7h11M2.5 13h11"/>"#
    ROWS_COMFORTABLE r#"<path d="M2.5 3.5h11M2.5 8h11M2.5 12.5h11"/>"#
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_named_apart_and_take_the_text_colour() {
        let names: std::collections::HashSet<_> = ALL.iter().map(|icon| icon.name).collect();
        assert_eq!(names.len(), ALL.len());
        for icon in ALL {
            assert!(icon.body.contains("currentColor"), "{}", icon.name);
            assert!(
                !icon.body.contains('#'),
                "{} sets its own colour",
                icon.name
            );
        }
    }
}
