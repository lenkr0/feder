//! Every text of the window has a German translation.

#[test]
fn every_window_text_has_a_german_translation() {
    let po = include_str!("../translations/de/LC_MESSAGES/feder-config.po");
    let missing = feder_core::po::missing(
        po,
        &[
            include_str!("../ui/app.slint"),
            include_str!("../ui/window-controls.slint"),
        ],
    );
    assert!(missing.is_empty(), "no German text for: {missing:#?}");
}
