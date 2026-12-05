//! Every text of the setup has a German translation.

#[test]
fn every_setup_text_has_a_german_translation() {
    let po = include_str!("../translations/de/LC_MESSAGES/feder-setup.po");
    let missing = feder_core::po::missing(
        po,
        &[
            include_str!("../ui/setup.slint"),
            include_str!("../../feder-config/ui/window-controls.slint"),
        ],
    );
    assert!(missing.is_empty(), "no German text for: {missing:#?}");
}
