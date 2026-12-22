//! Unit tests for `src/ui/theme.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

#[test]
fn themes_become_terminal_colors_and_accents_switch() {
    let netrunner = sequence("Netrunner").unwrap();
    // Netrunner is the window's 7th, base64 "Nw==".
    let netrunner = netrunner
        .strip_prefix("\x1b]1337;SetUserVar=KALIPSO_THEME=Nw==\x07")
        .unwrap();
    assert!(netrunner.starts_with("\x1b]4;0;rgb:1b/1d/27\x07"));
    assert!(netrunner.contains("\x1b]4;15;rgb:ff/ff/ff\x07"));
    assert!(
        netrunner
            .ends_with("\x1b]10;rgb:00/ff/cc\x07\x1b]11;rgb:00/1a/22\x07\x1b]12;rgb:ff/00/55\x07")
    );
    let own = format!("{RESET}\x1b]1337;SetUserVar=KALIPSO_THEME=MA==\x07");
    assert_eq!(sequence(OWN), Some(own), "0 gives the window its own");
    assert!(sequence("Nope").is_none());

    // A theme the window hasn't got itself comes with its colors, a gradient's from the top.
    let blacklight = user_var("KALIPSO_THEME", "#0F0019 #D7B4FF #00F0FF");
    assert!(sequence("Blacklight").unwrap().starts_with(&blacklight));
    let colors = "#0A1430 #C8FFF0 #5CFFB0 #04211F #0A1430 #1E0B33";
    let lights = sequence("Northern Lights").unwrap();
    assert!(lights.starts_with(&user_var("KALIPSO_THEME", colors)));
    assert!(
        lights.contains("\x1b]11;rgb:0a/14/30\x07"),
        "a terminal gets the middle"
    );

    assert!(!set_accent("Purple"));
    assert!(set_accent("Magenta"));
    assert_eq!(accent(), Color::LightMagenta);
    set_accent("Cyan");
}

#[test]
fn themes_have_their_own_names_and_gradients_are_themes_the_window_lacks() {
    let mut names: Vec<&str> = THEMES.iter().map(|theme| theme.0).chain([OWN]).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), THEMES.len() + 1);
    for (name, top, bottom) in GRADIENTS {
        let index = THEMES.iter().position(|theme| theme.0 == name);
        assert!(index.is_some_and(|index| index >= WINDOW_THEMES), "{name}");
        assert_eq!(
            gradient(name),
            Some([top, THEMES[index.unwrap()].1, bottom])
        );
    }
    assert_eq!(gradient("Netrunner"), None);
    for (name, background, foreground, cursor) in THEMES {
        for color in [background, foreground, cursor] {
            assert!(
                color.len() == 7 && u32::from_str_radix(&color[1..], 16).is_ok(),
                "{name}: {color}"
            );
        }
    }
}

/// `color` as the themes' palette has it.
fn hex(color: Color) -> String {
    let index = match color {
        Color::Rgb(r, g, b) => return format!("#{r:02X}{g:02X}{b:02X}"),
        Color::Black => 0,
        Color::Red => 1,
        Color::Green => 2,
        Color::Yellow => 3,
        Color::Blue => 4,
        Color::Magenta => 5,
        Color::Cyan => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightRed => 9,
        Color::LightGreen => 10,
        Color::LightYellow => 11,
        Color::LightBlue => 12,
        Color::LightMagenta => 13,
        Color::LightCyan => 14,
        Color::White => 15,
        other => panic!("{other:?} isn't in the palette"),
    };
    PALETTE[index].to_owned()
}

/// WCAG's contrast ratio, from 1 (none) to 21 (black on white).
fn contrast(a: &str, b: &str) -> f64 {
    let luminance = |hex: &str| {
        let channel = |i: usize| {
            let c = u8::from_str_radix(&hex[i..i + 2], 16).unwrap() as f64 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn footer_colors_read_on_every_themes_background() {
    // 4.5 is WCAG's minimum for text. Popovers are on the palette's black, and a gradient
    // theme's text can be anywhere on its gradient.
    let gradients =
        (GRADIENTS.iter()).flat_map(|&(name, top, bottom)| [(name, top), (name, bottom)]);
    let backgrounds = (THEMES.iter().map(|theme| (theme.0, theme.1)))
        .chain(gradients)
        .chain([("popover", PALETTE[0])]);
    let text = [MUTED, RISE, FALL, BRANCH, NOTE].into_iter();
    let accents = ACCENTS.iter().map(|&(_, accent)| accent);
    for (theme, background) in backgrounds {
        for color in text.clone().chain(accents.clone()) {
            let ratio = contrast(&hex(color), background);
            assert!(ratio >= 4.5, "{color:?} on {theme}: {ratio:.2}");
        }
    }
    for (name, background, foreground, _) in THEMES {
        for background in gradient(name).unwrap_or([background; 3]) {
            let ratio = contrast(foreground, background);
            assert!(
                ratio >= 4.5,
                "{name}'s own text on {background}: {ratio:.2}"
            );
        }
    }
    // Chips: black text on the accent, and the palette's black.
    for (name, accent) in ACCENTS {
        let ratio = contrast(&hex(Color::Black), &hex(accent));
        assert!(ratio >= 4.5, "black on {name}: {ratio:.2}");
    }
    assert!(
        contrast(&hex(MUTED), "#FFFFFF") >= 3.0,
        "muted reads on a light terminal"
    );
    assert!(
        contrast(&hex(Color::DarkGray), THEMES[0].1) < 2.0,
        "why MUTED exists"
    );
}

#[test]
fn the_saved_opacity_stays_between_ten_and_a_hundred_percent() {
    use serde_json::json;
    assert_eq!(saved_opacity(&json!({"opacity": 80})), Some(80));
    assert_eq!(
        saved_opacity(&json!({"opacity": 3})),
        Some(10),
        "never all but gone"
    );
    assert_eq!(saved_opacity(&json!({"opacity": 0})), Some(10));
    assert_eq!(saved_opacity(&json!({"opacity": 250})), Some(100));
    assert_eq!(
        saved_opacity(&json!({"opacity": u64::MAX})),
        Some(100),
        "no wrap-around"
    );
    assert_eq!(saved_opacity(&json!({})), None, "not set");
    assert_eq!(
        saved_opacity(&json!({"opacity": "80"})),
        None,
        "a string isn't a number"
    );
    assert_eq!(saved_opacity(&json!({"opacity": -5})), None);
    assert_eq!(saved_opacity(&json!(null)), None);
    assert_eq!(opacity(55), user_var("KALIPSO_OPACITY", "55"));
}

#[test]
fn user_vars_are_base64_in_an_iterm_sequence() {
    assert_eq!(
        user_var("KALIPSO", "1"),
        "\x1b]1337;SetUserVar=KALIPSO=MQ==\x07"
    );
    assert_eq!(
        user_var("X", ""),
        "\x1b]1337;SetUserVar=X=\x07",
        "empty clears it"
    );
    assert_eq!(
        user_var("KALIPSO_ROOT", "/home/ä"),
        "\x1b]1337;SetUserVar=KALIPSO_ROOT=L2hvbWUvw6Q=\x07",
        "UTF-8 bytes"
    );
}

#[test]
fn colors_are_written_the_way_terminals_read_them() {
    assert_eq!(rgb("#AEE2FF"), "rgb:ae/e2/ff");
    assert_eq!(rgb("000000"), "rgb:00/00/00", "the # is optional");
    // Every theme gives the window either its number or three colors and maybe a gradient.
    for (index, (name, ..)) in THEMES.iter().enumerate() {
        let told = window_theme(index);
        if index < WINDOW_THEMES {
            assert_eq!(told, (index + 1).to_string(), "{name}");
        } else {
            let colors = told.split(' ').count();
            let expected = if gradient(name).is_some() { 6 } else { 3 };
            assert_eq!(colors, expected, "{name}: {told}");
        }
    }
    // A sequence has all sixteen palette colors and the three of the theme.
    for (name, ..) in THEMES {
        let out = sequence(name).unwrap();
        assert_eq!(out.matches("\x1b]4;").count(), 16, "{name}");
        for code in ["\x1b]10;", "\x1b]11;", "\x1b]12;"] {
            assert_eq!(out.matches(code).count(), 1, "{name}: {code:?}");
        }
    }
    assert!(
        RESET.contains("\x1b]104\x07"),
        "the palette goes back to the terminal's"
    );
}

#[test]
fn accents_have_names_of_their_own() {
    let mut names: Vec<&str> = ACCENTS.iter().map(|(name, _)| *name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), ACCENTS.len());
    // Only a name in the list sets it; the accent stays what it was otherwise.
    assert!(!set_accent(""));
    assert!(!set_accent("cyan"), "names are matched exactly");
}
