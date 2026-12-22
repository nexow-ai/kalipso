//! Unit tests for `src/panes/media.rs`.

use super::*;

use image::Rgba;
use ratatui::style::Color;

#[test]
fn an_svg_is_drawn_in_its_own_shape() {
    let shown = svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" fill="red"/></svg>"#, Size::new(100, 101)).unwrap();
    assert_eq!(shown.caption, "200 × 100 · SVG");
    // Twice as wide as tall, in cells twice as tall as wide (the half-block picker's).
    let fits = shown
        .protocol
        .size_for(Resize::Fit(None), Size::new(100, 100));
    assert_eq!((fits.width, fits.height), (100, 25));
    assert!(svg("<svg", Size::new(10, 10)).is_err());
}

#[test]
fn a_figure_is_as_wide_as_asked_or_as_it_is_but_fits_its_room() {
    let dir = crate::test_support::dir("figure");
    let png = dir.join("wide.png");
    RgbaImage::new(400, 100).save(&png).unwrap();
    let svg = dir.join("logo.svg");
    std::fs::write(
        &svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#,
    )
    .unwrap();
    // The half-block picker's cells are 10 × 20 pixels.
    let cells = |path: &Path, width, room| figure(path, width, room, 1 << 20).unwrap().1;
    assert_eq!(cells(&png, None, 100), Size::new(40, 5));
    assert_eq!(cells(&png, None, 20), Size::new(20, 3));
    assert_eq!(cells(&png, Some(200), 100), Size::new(20, 3));
    assert_eq!(cells(&svg, Some(80), 100), Size::new(8, 4));
    assert!(
        figure(&dir, None, 10, 1 << 20).is_err(),
        "a folder isn't a picture"
    );
}

/// Whether `program` runs here; the tests that need it skip without it.
fn installed(program: &str) -> bool {
    let found = std::process::Command::new(program)
        .arg("-version")
        .output()
        .is_ok();
    if !found {
        eprintln!("skipped: no {program}");
    }
    found
}

#[test]
fn pdfinfo_gives_each_page_its_size_paper_and_turn() {
    let pages = parse_pdfinfo(
        "Pages:           2\nPage    1 size:  612 x 792 pts (letter)\nPage    1 rot:   0\n\
         Page    2 size:  595.276 x 841.89 pts\nPage    2 rot:   270\nFile size:       3170 bytes\n",
    );
    let page = |width, height, turned, paper: &str| Page {
        width,
        height,
        turned,
        paper: paper.into(),
    };
    assert_eq!(
        pages,
        [
            page(612.0, 792.0, false, "letter"),
            page(595.276, 841.89, true, "595 × 842 pt"),
        ]
    );
    assert!(parse_pdfinfo("Syntax Error: not a PDF\n").is_empty());
    let missing = output(&mut Command::new("kalipso-no-such-program"), "poppler");
    assert_eq!(
        missing.unwrap_err(),
        "needs kalipso-no-such-program, from poppler"
    );
}

#[test]
fn a_pdf_page_fills_its_room_and_turns_no_further_than_the_ends() {
    if !installed("pdftoppm") {
        return;
    }
    let path = crate::test_support::dir("pdf").join("two.pdf");
    crate::test_support::two_page_pdf(&path);
    let mut pdf = Pdf::open(&path).unwrap();
    assert_eq!(pdf.pages.len(), 2);
    pdf.turn(-1);
    assert_eq!(pdf.page, 0);
    let room = (100, 100);
    let fits = |shown: &Shown| {
        let cells = (shown.protocol).size_for(Resize::Fit(None), Size::new(100, 100));
        (cells.width, cells.height)
    };
    // The half-block picker's cells are 10 × 20 pixels: 100 × 50 pixels fill 10 × 3.
    let wide = pdf.render(room).unwrap();
    assert_eq!(fits(&wide), (10, 3));
    assert!(wide.caption.starts_with("Page 1 / 2 · 200 × 100 pt · "));
    pdf.turn(isize::MAX);
    // Turned, it is 50 × 100.
    let turned = pdf.render(room).unwrap();
    assert_eq!(fits(&turned), (5, 5));
    assert!(turned.caption.starts_with("Page 2 / 2"));
    assert!(Pdf::open(&path.with_extension("missing")).is_err());
}

#[test]
fn ffprobe_gives_the_picture_upright_its_length_and_whether_it_has_sound() {
    let probe = parse_probe(
        r#"{"streams": [
            {"codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080,
             "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}]},
            {"codec_type": "audio", "codec_name": "aac"}],
          "format": {"duration": "12.500000"}}"#,
    );
    let expected = Probe {
        width: 1080.0,
        height: 1920.0,
        seconds: 12.5,
        codec: "H264".into(),
        sound: true,
    };
    assert_eq!(probe, Some(expected));
    let silent = parse_probe(
        r#"{"streams": [{"codec_type": "video", "codec_name": "vp9", "width": 64, "height": 48}],
            "format": {}}"#,
    )
    .unwrap();
    assert_eq!(
        (silent.width, silent.seconds, silent.sound),
        (64.0, 0.0, false)
    );
    assert_eq!(
        parse_probe(r#"{"streams": [{"codec_type": "audio"}]}"#),
        None
    );
    assert_eq!(
        (clock(187.9), clock(3723.0)),
        ("3:07".into(), "1:02:03".into())
    );
}

#[test]
fn a_video_shows_a_still_and_plays_until_paused() {
    if !installed("ffmpeg") || !installed("ffprobe") {
        return;
    }
    let path = crate::test_support::dir("video").join("clip.mp4");
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=duration=2:size=64x48:rate=10")
        .args(["-f", "lavfi", "-i", "sine=duration=2", "-shortest"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success());
    let mut video = Video::open(&path).unwrap();
    assert_eq!((video.probe.width, video.probe.height), (64.0, 48.0));
    assert!(video.probe.sound && (video.probe.seconds - 2.0).abs() < 0.2);
    // A room smaller than the video: its frames are made to fit, and no larger than it is.
    video.room = (32, 100);
    assert_eq!(video.frame_size(), (32, 24));
    video.room = (1000, 1000);
    assert_eq!(video.grab().unwrap().dimensions(), (64, 48));
    video.seek(1.0, None);
    assert_eq!(video.at, 1.0);
    video.seek(9.0, None);
    assert!((video.at - 1.5).abs() < 0.2, "not past its last frame");
    video.seek(0.0, None);
    video.toggle(None);
    assert!(video.playing());
    let start = Instant::now();
    while video.latest.lock().unwrap().is_none() && start.elapsed().as_secs() < 5 {
        thread::sleep(std::time::Duration::from_millis(20));
    }
    let frame = video.latest.lock().unwrap().take().expect("a frame");
    assert_eq!(frame.dimensions(), (64, 48));
    video.toggle(None);
    assert!(!video.playing() && video.children.is_empty() && video.at > 0.0);
}

/// What `draw` draws on a screen of `width` × `height` cells.
fn screen(width: u16, height: u16, draw: impl FnOnce(&mut Frame)) -> ratatui::buffer::Buffer {
    use ratatui::{Terminal, backend::TestBackend};
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(draw).unwrap();
    terminal.backend().buffer().clone()
}

fn rows_of(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    let area = buffer.area;
    (0..area.height)
        .map(|y| (0..area.width).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

/// A PDF of `pages` pages that pdftoppm is never asked to draw.
fn pdf_of(path: &Path, pages: usize) -> Pdf {
    let page = |_| Page {
        width: 200.0,
        height: 100.0,
        turned: false,
        paper: "200 × 100 pt".into(),
    };
    Pdf {
        path: path.to_owned(),
        pages: (0..pages).map(page).collect(),
        bytes: 0,
        page: 0,
        drawn: None,
        shown: Err(String::new()),
    }
}

/// A full HD video `seconds` long (0 for unknown), paused at its start.
fn video_of(path: &Path, seconds: f64) -> Video {
    Video {
        path: path.to_owned(),
        probe: Probe {
            width: 1920.0,
            height: 1080.0,
            seconds,
            codec: "H264".into(),
            sound: false,
        },
        bytes: 0,
        at: 0.0,
        started: None,
        children: Vec::new(),
        latest: Arc::default(),
        room: (0, 0),
        still: None,
        shown: None,
        error: None,
    }
}

#[test]
fn image_files_are_known_by_their_extension_in_any_case() {
    for name in [
        "a.png", "b.JPG", "c.jpeg", "d.Gif", "e.webp", "f.bmp", "g.ico",
    ] {
        assert!(is_image(Path::new(name)), "{name}");
    }
    for name in ["logo.svg", "doc.pdf", "png", "archive.png.zip", ".png"] {
        assert!(!is_image(Path::new(name)), "{name}");
    }
}

#[test]
fn sizes_read_in_bytes_kilobytes_or_megabytes() {
    for (bytes, said) in [
        (0, "0 B"),
        (999, "999 B"),
        (1_000, "1 kB"),
        (999_999, "999 kB"),
        (1_000_000, "1.0 MB"),
        (1_260_000, "1.3 MB"),
        (64 * 1024 * 1024, "67.1 MB"),
    ] {
        assert_eq!(human_size(bytes), said, "{bytes}");
    }
}

#[test]
fn times_read_as_a_clock() {
    for (seconds, said) in [
        (0.0, "0:00"),
        (59.99, "0:59"),
        (60.0, "1:00"),
        (3599.0, "59:59"),
        (3600.0, "1:00:00"),
        (36_061.0, "10:01:01"),
        (-5.0, "0:00"),
    ] {
        assert_eq!(clock(seconds), said, "{seconds}");
    }
}

#[test]
fn fitting_keeps_the_shape_and_never_goes_under_a_pixel() {
    let any = f64::INFINITY;
    assert_eq!(fit((100.0, 50.0), (10, 10), any), (10, 5));
    assert_eq!(
        fit((100.0, 50.0), (1000, 1000), any),
        (1000, 500),
        "made larger to fill the room"
    );
    assert_eq!(
        fit((64.0, 48.0), (1000, 1000), 64.0),
        (64, 48),
        "no wider than the widest"
    );
    assert_eq!(fit((1000.0, 1.0), (10, 10), any), (10, 1));
    assert_eq!(fit((10.0, 10.0), (0, 0), any), (1, 1));
}

#[test]
fn the_room_for_a_picture_leaves_a_row_for_its_caption() {
    // The half-block picker's cells are 10 × 20 pixels.
    assert_eq!(room(Rect::new(3, 4, 10, 5)), (100, 80));
    assert_eq!(room(Rect::new(0, 0, 10, 0)), (100, 0));
}

#[test]
fn files_too_large_or_not_files_are_refused_before_they_are_read() {
    let dir = crate::test_support::dir("media-refused");
    let png = dir.join("dot.png");
    RgbaImage::new(64, 64).save(&png).unwrap();
    let bytes = std::fs::metadata(&png).unwrap().len();
    assert_eq!(size_of(&png, bytes), Ok(bytes), "just small enough");
    let too_large = Some("too large to show (0 MB)".to_owned());
    assert_eq!(size_of(&png, bytes - 1).err(), too_large);
    assert_eq!(load(&png, bytes - 1).err(), too_large);
    let huge = dir.join("huge.png");
    // Sparse, so it takes no room on the disk.
    (std::fs::File::create(&huge).unwrap())
        .set_len(3 * 1024 * 1024 + 1)
        .unwrap();
    assert_eq!(
        size_of(&huge, 1024 * 1024),
        Err("too large to show (3 MB)".into())
    );
    assert_eq!(size_of(&dir, u64::MAX), Err("not a file".into()));
    let missing = size_of(&dir.join("missing.png"), u64::MAX).unwrap_err();
    assert!(missing.contains("No such file"), "{missing}");
}

#[test]
fn a_picture_is_known_by_what_it_holds_whatever_its_name() {
    let dir = crate::test_support::dir("media-decode");
    let said = |path: &Path| {
        decode(path, 1 << 20).map(|(image, caption)| ((image.width(), image.height()), caption))
    };
    let bytes = |path: &Path| std::fs::metadata(path).unwrap().len();
    RgbaImage::new(3, 5).save(dir.join("real.png")).unwrap();
    let named = dir.join("named.jpg");
    std::fs::copy(dir.join("real.png"), &named).unwrap();
    assert_eq!(
        said(&named),
        Ok(((3, 5), format!("3 × 5 · PNG · {} B", bytes(&named))))
    );
    let jpeg = dir.join("photo.jpg");
    RgbImage::new(4, 4).save(&jpeg).unwrap();
    assert_eq!(
        said(&jpeg),
        Ok(((4, 4), format!("4 × 4 · JPEG · {} B", bytes(&jpeg))))
    );
    let gif = dir.join("still.gif");
    RgbaImage::new(2, 2).save(&gif).unwrap();
    assert_eq!(
        said(&gif),
        Ok(((2, 2), format!("2 × 2 · GIF · {} B", bytes(&gif))))
    );
    for (name, bytes) in [("broken.png", &b"not a picture"[..]), ("empty.png", b"")] {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        assert!(said(&path).is_err(), "{name}");
    }
}

#[test]
fn a_figure_of_a_broken_or_too_large_file_is_refused_and_no_room_still_gets_a_cell() {
    let dir = crate::test_support::dir("media-figure-edges");
    let png = dir.join("wide.png");
    RgbaImage::new(400, 100).save(&png).unwrap();
    let bad = dir.join("bad.svg");
    std::fs::write(&bad, "<svg").unwrap();
    let own = dir.join("own.svg");
    std::fs::write(
        &own,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#,
    )
    .unwrap();
    let cells = |path: &Path, room, max| figure(path, None, room, max).map(|(_, size)| size);
    assert!(cells(&bad, 10, 1 << 20).is_err(), "a broken SVG");
    assert_eq!(
        cells(&png, 10, 10).err(),
        Some("too large to show (0 MB)".into())
    );
    assert_eq!(
        cells(&png, 0, 1 << 20),
        Ok(Size::new(1, 1)),
        "no room: one cell"
    );
    assert_eq!(
        cells(&own, 100, 1 << 20),
        Ok(Size::new(1, 1)),
        "an SVG with no width asked for is as wide as it is"
    );
}

#[test]
fn an_svg_caption_gives_its_size_in_whole_pixels() {
    let shown = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10.4" height="20.6"/>"#,
        Size::new(10, 10),
    );
    assert_eq!(
        shown.map(|s| s.caption).ok().as_deref(),
        Some("10 × 21 · SVG")
    );
}

#[test]
fn a_picture_is_centered_with_its_caption_on_the_last_row() {
    // Stripes, so each half-block cell has two colors and draws a block.
    let stripes = |_, y| Rgba([255 * (y / 10 % 2) as u8, 0, 255, 255]);
    let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(100, 40, stripes));
    let mut shown = Shown::new(image, "caption".into());
    let rows = rows_of(&screen(30, 6, |frame| {
        draw(frame, frame.area(), &mut shown)
    }));
    // 100 × 40 pixels are 10 × 2 cells, in the middle of the 30 × 5 above the caption.
    let blank = " ".repeat(30);
    let picture = format!("{0}{1}{0}", " ".repeat(10), "▄".repeat(10));
    assert_eq!(
        rows,
        [
            blank.clone(),
            picture.clone(),
            picture,
            blank.clone(),
            blank.clone(),
            format!("{}caption{}", " ".repeat(12), " ".repeat(11))
        ],
        "an odd space left over goes before the caption"
    );
    let rows = rows_of(&screen(30, 1, |frame| {
        draw(frame, frame.area(), &mut shown)
    }));
    assert_eq!(
        rows,
        [blank],
        "one row has no room for a picture and its caption"
    );
}

#[test]
fn a_picture_that_failed_says_why_in_its_place() {
    let rows = rows_of(&screen(30, 2, |frame| failed(frame, frame.area(), "oops")));
    assert_eq!(
        rows,
        [
            format!("{}Can't draw this: oops{}", " ".repeat(5), " ".repeat(4)),
            " ".repeat(30)
        ]
    );
}

#[test]
fn the_rows_of_a_figure_scrolled_half_away_are_its_bottom() {
    // Red on top, blue below: two cells, one above the other.
    let halves = |_, y| match y < 20 {
        true => Rgba([255, 0, 0, 255]),
        false => Rgba([0, 0, 255, 255]),
    };
    let colors = |clip_top| {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(10, 40, halves));
        let mut shown = Shown::new(image, String::new());
        let buffer = screen(1, 1, |frame| {
            draw_rows(frame, frame.area(), &mut shown, clip_top)
        });
        (buffer[(0, 0)].fg, buffer[(0, 0)].bg)
    };
    let (red, blue) = (Color::Rgb(255, 0, 0), Color::Rgb(0, 0, 255));
    assert_eq!(colors(false), (red, red), "its top, when that shows");
    assert_eq!(
        colors(true),
        (blue, blue),
        "its bottom, when its top is cut"
    );
}

#[test]
fn pdfinfo_lines_that_say_nothing_useful_are_skipped() {
    let pages = parse_pdfinfo(
        "Page    1 rot:   90\nPage    1 size:  0 x 792 pts\nPage    2 size:  abc x 10 pts\n\
         Page    3 size:  100 x 50 pts\nPage    3 rot:   180\nPage    4 size:  10 x 20 pts (A4)\n\
         Page    4 rot:   -90\nno colon here\nTitle:  Page 5 size: 1 x 1\n",
    );
    let page = |width, height, turned, paper: &str| Page {
        width,
        height,
        turned,
        paper: paper.into(),
    };
    assert_eq!(
        pages,
        [
            page(100.0, 50.0, false, "100 × 50 pt"),
            page(10.0, 20.0, true, "A4")
        ],
        "no page of no size, no turn before a page, and a half turn isn't a quarter"
    );
}

#[test]
fn ffprobe_output_without_a_usable_picture_gives_nothing() {
    for json in [
        "not json",
        "{}",
        r#"{"streams": []}"#,
        r#"{"streams": [{"codec_type": "video", "width": 0, "height": 10}]}"#,
        r#"{"streams": [{"codec_type": "video", "height": 10}]}"#,
    ] {
        assert_eq!(parse_probe(json), None, "{json}");
    }
}

#[test]
fn ffprobe_rotation_tags_and_stream_lengths_are_read_too() {
    let probe = parse_probe(
        r#"{"streams": [{"codec_type": "video", "width": 640, "height": 480,
            "tags": {"rotate": "90"}, "duration": "3.5"}], "format": {}}"#,
    );
    let expected = Probe {
        width: 480.0,
        height: 640.0,
        seconds: 3.5,
        codec: "VIDEO".into(),
        sound: false,
    };
    assert_eq!(probe, Some(expected), "a missing codec is just a video");
    let upside_down = parse_probe(
        r#"{"streams": [{"codec_type": "video", "codec_name": "av1", "width": 640,
            "height": 480, "side_data_list": [{"rotation": 180}]}],
          "format": {"duration": "N/A"}}"#,
    )
    .unwrap();
    assert_eq!(
        (
            upside_down.width,
            upside_down.height,
            upside_down.seconds,
            upside_down.codec.as_str()
        ),
        (640.0, 480.0, 0.0, "AV1"),
        "a half turn keeps its shape, and N/A is no length"
    );
}

#[test]
fn a_program_that_fails_is_known_by_the_last_thing_it_said() {
    let sh = |script: &str| output(Command::new("sh").args(["-c", script]), "dash");
    assert_eq!(sh("echo out"), Ok(b"out\n".to_vec()));
    assert_eq!(
        sh("echo first >&2; echo '  last  ' >&2; echo >&2; exit 3"),
        Err("last".into())
    );
    assert_eq!(
        sh("exit 1"),
        Err("sh failed".into()),
        "a program that says nothing is named"
    );
    assert_eq!(
        output(&mut Command::new("cat"), "coreutils"),
        Ok(Vec::new()),
        "nothing comes in, so nothing waits for it"
    );
}

#[test]
fn a_folder_or_a_file_that_isnt_a_pdf_does_not_open() {
    let dir = crate::test_support::dir("media-not-pdf");
    assert_eq!(Pdf::open(&dir).err().as_deref(), Some("not a file"));
    if !installed("pdfinfo") {
        return;
    }
    let fake = dir.join("fake.pdf");
    std::fs::write(&fake, "hello").unwrap();
    let said = Pdf::open(&fake).err().unwrap();
    assert!(
        said.starts_with("Syntax Error: "),
        "what poppler says last: {said}"
    );
}

#[test]
fn pdf_keys_and_the_wheel_turn_pages_no_further_than_the_ends() {
    let mut viewer = Viewer::Pdf(pdf_of(Path::new("unused.pdf"), 3));
    let page = |viewer: &Viewer| match viewer {
        Viewer::Pdf(pdf) => pdf.page,
        Viewer::Video(_) => unreachable!(),
    };
    let mut pages = Vec::new();
    for code in [
        KeyCode::Right,
        KeyCode::Char(' '),
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Up,
        KeyCode::PageUp,
        KeyCode::End,
        KeyCode::Home,
        KeyCode::PageDown,
    ] {
        assert!(viewer.key(code, None), "{code:?}");
        pages.push(page(&viewer));
    }
    assert_eq!(pages, [1, 2, 2, 1, 0, 0, 2, 0, 1]);
    assert!(
        !viewer.key(KeyCode::Char('x'), None),
        "other keys are the editor's"
    );
    viewer.mouse(MouseEventKind::ScrollDown, None);
    viewer.mouse(MouseEventKind::ScrollDown, None);
    assert_eq!(page(&viewer), 2, "the wheel stops at the last page");
    viewer.mouse(MouseEventKind::ScrollUp, None);
    viewer.mouse(MouseEventKind::Down(MouseButton::Left), None);
    viewer.pause();
    assert_eq!(page(&viewer), 1, "a click or a pause turns no page");
}

#[test]
fn a_pdf_page_that_cannot_be_drawn_says_why_in_its_place() {
    let dir = crate::test_support::dir("media-pdf-gone");
    let mut pdf = pdf_of(&dir.join("gone.pdf"), 1);
    let small = rows_of(&screen(200, 1, |frame| pdf.draw(frame, frame.area())));
    assert_eq!(
        (small[0].trim(), pdf.drawn),
        ("", None),
        "one row is no room, so nothing is drawn"
    );
    let rows = rows_of(&screen(200, 5, |frame| pdf.draw(frame, frame.area())));
    assert!(rows[0].trim().starts_with("Can't draw this: "), "{rows:#?}");
    assert_eq!(
        pdf.drawn,
        Some((0, (2000, 80))),
        "drawn for this page and room"
    );
    assert!(pdf.shown.is_err());
}

#[test]
fn winding_a_video_stays_between_its_start_and_just_before_its_end() {
    let mut viewer = Viewer::Video(video_of(Path::new("unused.mp4"), 20.0));
    let mut places = Vec::new();
    for code in [
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::Left,
        KeyCode::Left,
        KeyCode::End,
        KeyCode::Right,
        KeyCode::Home,
    ] {
        assert!(viewer.key(code, None), "{code:?}");
        let Viewer::Video(video) = &viewer else {
            unreachable!()
        };
        assert!(!video.playing(), "a paused video stays paused");
        places.push(video.at);
    }
    assert_eq!(places, [5.0, 10.0, 5.0, 0.0, 0.0, 19.5, 19.5, 0.0]);
    assert!(
        !viewer.key(KeyCode::Char('x'), None),
        "other keys are the editor's"
    );
}

#[test]
fn a_video_of_unknown_length_winds_on_without_an_end() {
    let mut video = video_of(Path::new("unused.mp4"), 0.0);
    video.seek(100.0, None);
    assert_eq!((video.at, video.position()), (100.0, 100.0));
    video.seek(-3.0, None);
    assert_eq!(video.at, 0.0, "but not before its start");
    let mut video = video_of(Path::new("unused.mp4"), 20.0);
    video.at = 25.0;
    assert_eq!(video.position(), 20.0, "a known length caps where it is");
}

#[test]
fn video_frames_fit_the_room_but_are_never_wider_than_960_pixels() {
    let mut video = video_of(Path::new("unused.mp4"), 1.0);
    for (room, size) in [
        ((4000, 4000), (960, 540)),
        ((480, 1000), (480, 270)),
        ((4000, 108), (192, 108)),
    ] {
        video.room = room;
        assert_eq!(video.frame_size(), size, "{room:?}");
    }
}

#[test]
fn a_video_with_no_frame_to_show_says_why() {
    let dir = crate::test_support::dir("media-video-gone");
    let mut video = video_of(&dir.join("gone.mp4"), 20.0);
    let rows = rows_of(&screen(200, 6, |frame| video.draw(frame, frame.area())));
    assert!(rows[0].trim().starts_with("Can't draw this: "), "{rows:#?}");
    assert!(video.error.is_some() && video.shown.is_none());
    assert_eq!(
        video.still,
        Some(((2000, 100), 0)),
        "grabbed for this room, at its start"
    );
}

#[test]
fn a_paused_video_shows_where_it_is_its_size_and_codec_under_the_frame() {
    if !installed("ffmpeg") || !installed("ffprobe") {
        return;
    }
    let path = crate::test_support::dir("media-video-caption").join("clip.mp4");
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=duration=1:size=64x48:rate=10")
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success());
    let mut video = Video::open(&path).unwrap();
    assert!(!video.probe.sound, "made with no sound");
    let rows = rows_of(&screen(60, 8, |frame| video.draw(frame, frame.area())));
    let expected = format!(
        "‖ 0:00 / {} · 64 × 48 · {} · {}",
        clock(video.probe.seconds),
        video.probe.codec,
        human_size(video.bytes)
    );
    assert_eq!(rows[7].trim(), expected);
    assert_eq!(video.room, (600, 140));
    assert!(video.shown.is_some() && video.error.is_none());

    // At its end, Space plays it again from the start, and a pause stops it.
    video.at = video.probe.seconds;
    let mut viewer = Viewer::Video(video);
    assert!(viewer.key(KeyCode::Char(' '), None));
    let Viewer::Video(video) = &viewer else {
        unreachable!()
    };
    assert!(video.playing());
    assert_eq!(video.at, 0.0);
    viewer.pause();
    let Viewer::Video(video) = &viewer else {
        unreachable!()
    };
    assert!(!video.playing() && video.children.is_empty());
}
